"""认证模块数据访问层。

约定（与 docs/dev-guide.md 一致）：本层只做数据访问，不做业务判断，
也不提交事务；提交由 service 层显式执行。
"""

from __future__ import annotations

from datetime import datetime

from sqlalchemy import delete, func, select
from sqlalchemy.ext.asyncio import AsyncSession

from app.core.database import affected_rows
from app.core.utils import utc_now_naive
from app.modules.auth.models import RecoveryCode, Session, TotpSecret, User

# ---------------- users ----------------


async def count_users(db: AsyncSession) -> int:
    result = await db.execute(select(func.count()).select_from(User))
    return int(result.scalar_one())


async def get_user(db: AsyncSession, user_id: int) -> User | None:
    result = await db.execute(select(User).where(User.id == user_id))
    return result.scalar_one_or_none()


async def get_user_by_username(db: AsyncSession, username: str) -> User | None:
    result = await db.execute(select(User).where(User.username == username))
    return result.scalar_one_or_none()


async def get_first_user(db: AsyncSession) -> User | None:
    """取唯一账号（单账号体系）。"""
    result = await db.execute(select(User).order_by(User.id).limit(1))
    return result.scalar_one_or_none()


def build_user(*, username: str, display_name: str, password_hash: str | None = None) -> User:
    return User(
        username=username,
        display_name=display_name,
        password_hash=password_hash,
        failed_login_count=0,
        created_at=utc_now_naive(),
    )


async def add_user(db: AsyncSession, user: User) -> User:
    db.add(user)
    await db.flush()
    return user


async def set_password_hash(db: AsyncSession, user: User, password_hash: str) -> None:
    """写入新密码哈希，并记录改动时间。

    改密码**不在这里**清空失败计数——清空与否是业务判断（登录成功才清），
    由 service 决定。
    """
    user.password_hash = password_hash
    user.password_changed_at = utc_now_naive()
    await db.flush()


async def reset_login_failures(db: AsyncSession, user: User) -> None:
    """清零失败计数并解除锁定。登录成功时调用。"""
    user.failed_login_count = 0
    user.locked_until = None
    await db.flush()


# ---------------- sessions ----------------


async def add_session(db: AsyncSession, session: Session) -> Session:
    db.add(session)
    await db.flush()
    return session


async def get_session_by_hash(db: AsyncSession, token_hash: str) -> Session | None:
    result = await db.execute(select(Session).where(Session.token_hash == token_hash))
    return result.scalar_one_or_none()


async def get_session(db: AsyncSession, session_id: int) -> Session | None:
    """按主键取会话，用于「撤销指定设备」。"""
    return await db.get(Session, session_id)


async def list_active_sessions(
    db: AsyncSession, user_id: int, now: datetime
) -> list[Session]:
    """列出该账号所有未过期的会话，最近登录的在前。"""
    result = await db.execute(
        select(Session)
        .where(Session.user_id == user_id, Session.expires_at > now)
        .order_by(Session.created_at.desc(), Session.id.desc())
    )
    return list(result.scalars().all())


async def extend_session(db: AsyncSession, session: Session, expires_at: datetime) -> None:
    session.expires_at = expires_at
    await db.flush()


async def touch_session(db: AsyncSession, session: Session, seen_at: datetime) -> None:
    """记录会话的最后活跃时间（调用方负责节流）。"""
    session.last_seen_at = seen_at
    await db.flush()


async def delete_session(db: AsyncSession, session: Session) -> None:
    await db.delete(session)
    await db.flush()


async def delete_sessions_for_user(db: AsyncSession, user_id: int) -> int:
    result = await db.execute(delete(Session).where(Session.user_id == user_id))
    return affected_rows(result)


async def delete_other_sessions(db: AsyncSession, user_id: int, keep_token_hash: str) -> int:
    """作废该用户除当前会话外的全部会话。

    改密码后调用：密码可能已经泄露给别人，对方手里的会话必须失效，
    但改密码的这台设备不该被踢下线。
    """
    result = await db.execute(
        delete(Session).where(Session.user_id == user_id, Session.token_hash != keep_token_hash)
    )
    return affected_rows(result)


async def purge_expired_sessions(db: AsyncSession, now: datetime) -> int:
    result = await db.execute(delete(Session).where(Session.expires_at <= now))
    return affected_rows(result)


# ---------------- totp ----------------


async def get_totp(db: AsyncSession, user_id: int) -> TotpSecret | None:
    result = await db.execute(select(TotpSecret).where(TotpSecret.user_id == user_id))
    return result.scalar_one_or_none()


async def upsert_totp(
    db: AsyncSession,
    *,
    user_id: int,
    secret_encrypted: bytes,
    confirmed: bool,
) -> TotpSecret:
    """写入或覆盖绑定信息。重新绑定时旧 secret 直接作废。"""
    existing = await get_totp(db, user_id)
    if existing is None:
        existing = TotpSecret(
            user_id=user_id,
            secret_encrypted=secret_encrypted,
            confirmed=confirmed,
            created_at=utc_now_naive(),
        )
        db.add(existing)
    else:
        existing.secret_encrypted = secret_encrypted
        existing.confirmed = confirmed
        existing.created_at = utc_now_naive()
    await db.flush()
    return existing


async def delete_totp(db: AsyncSession, user_id: int) -> int:
    result = await db.execute(delete(TotpSecret).where(TotpSecret.user_id == user_id))
    return affected_rows(result)


# ---------------- recovery codes ----------------


async def list_recovery_codes(db: AsyncSession, user_id: int) -> list[RecoveryCode]:
    result = await db.execute(
        select(RecoveryCode).where(RecoveryCode.user_id == user_id).order_by(RecoveryCode.id)
    )
    return list(result.scalars().all())


async def count_unused_recovery_codes(db: AsyncSession, user_id: int) -> int:
    result = await db.execute(
        select(func.count())
        .select_from(RecoveryCode)
        .where(RecoveryCode.user_id == user_id, RecoveryCode.used.is_(False))
    )
    return int(result.scalar_one())


async def delete_recovery_codes(db: AsyncSession, user_id: int) -> int:
    """作废该用户全部恢复码。"""
    result = await db.execute(delete(RecoveryCode).where(RecoveryCode.user_id == user_id))
    return affected_rows(result)


async def add_recovery_codes(
    db: AsyncSession, *, user_id: int, code_hashes: list[str]
) -> list[RecoveryCode]:
    now = utc_now_naive()
    rows = [
        RecoveryCode(user_id=user_id, code_hash=code_hash, used=False, created_at=now)
        for code_hash in code_hashes
    ]
    db.add_all(rows)
    await db.flush()
    return rows
