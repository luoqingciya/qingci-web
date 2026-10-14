"""认证业务逻辑。

流程依据规划书第六章，并按实际使用需要做了一处调整（记入附录 A D50）：

- **首次初始化**：``users`` 为空时创建账号（**用户名 + 密码**）→ 注册第一枚
  Passkey（**必需**）→ 绑定 TOTP（**可选**）→ 绑定了 TOTP 才生成恢复码；
- **日常登录**两条独立路径：
  1. **Passkey 断言** → 直接签发会话（不再要求 TOTP）；
  2. **密码** → 若已绑定 TOTP 则要求第二因子（TOTP 或恢复码）→ 签发会话；
     未绑定 TOTP 时密码直接通过。
- 第二因子前的中间态用无状态签名令牌承载（不落库，多 worker 可用）。
- 密码连续失败会按指数退避锁定（计数存库，跨 worker 有效）。
"""

from __future__ import annotations

import base64
import binascii
import secrets
from datetime import datetime, timedelta
from typing import Any

import bcrypt
import pyotp
from cryptography.fernet import Fernet, InvalidToken
from fastapi import Request
from fastapi_passkeys.exceptions import (
    ChallengeExpired,
    ChallengeNotFound,
    CloneDetectedError,
    ConfigurationError,
    CredentialAlreadyExists,
    PasskeyError,
)
from sqlalchemy.ext.asyncio import AsyncSession

from app.core.config import settings
from app.core.errors import BizError, ErrorCode
from app.core.security import (
    derive_subkey,
    generate_token,
    sha256_hex,
    sign_payload,
    verify_payload,
)
from app.core.utils import to_iso8601, utc_now_naive
from app.modules.auth import repository as repo
from app.modules.auth.models import Session, User
from app.modules.auth.passkey_store import (
    SqlCredentialRepository,
    build_passkey_services,
    passkey_user,
)
from app.modules.auth.password import (
    hash_password,
    lock_seconds_for,
    validate_password_strength,
    verify_password,
)

# 恢复码数量（规划书 6.1：8 组）
RECOVERY_CODE_COUNT = 8
# 第二因子中间态令牌有效期（秒）
PENDING_TOKEN_TTL = 300
# 恢复码字符集：去掉易混淆的 I O 0 1
_RECOVERY_ALPHABET = "ABCDEFGHJKLMNPQRSTUVWXYZ23456789"


# ---------------- 内部工具 ----------------


def _fernet() -> Fernet:
    return Fernet(settings.FERNET_KEY.encode("utf-8"))


def _encrypt_secret(secret: str) -> bytes:
    return _fernet().encrypt(secret.encode("utf-8"))


def _decrypt_secret(payload: bytes) -> str:
    try:
        return _fernet().decrypt(bytes(payload)).decode("utf-8")
    except InvalidToken as exc:
        # FERNET_KEY 变更或密文损坏，属于部署问题
        raise BizError(ErrorCode.INTERNAL_ERROR, "TOTP 密钥无法解密，请检查 FERNET_KEY") from exc


def _translate_passkey_error(exc: PasskeyError) -> BizError:
    if isinstance(exc, ChallengeNotFound | ChallengeExpired):
        return BizError(ErrorCode.PASSKEY_VERIFY_FAILED, "挑战已失效，请重新开始")
    if isinstance(exc, CredentialAlreadyExists):
        return BizError(ErrorCode.PASSKEY_VERIFY_FAILED, "该 Passkey 已注册")
    if isinstance(exc, CloneDetectedError):
        return BizError(
            ErrorCode.PASSKEY_VERIFY_FAILED,
            "检测到签名计数器异常，已拒绝本次登录（可使用恢复码登录）",
        )
    if isinstance(exc, ConfigurationError):
        return BizError(ErrorCode.INTERNAL_ERROR, "Passkey 配置错误，请检查 RP_ID / RP_ORIGIN")
    return BizError(ErrorCode.PASSKEY_VERIFY_FAILED)


def _pending_secret() -> str:
    return derive_subkey(settings.SECRET_KEY, "pending-2fa")


# ---------------- 初始化 ----------------


async def get_setup_status(db: AsyncSession) -> dict[str, Any]:
    """``users`` 表是否已有账号。"""
    return {"initialized": await repo.count_users(db) > 0}


async def create_initial_user(
    db: AsyncSession, *, username: str, display_name: str, password: str
) -> User:
    """创建唯一账号。仅当 users 表为空时允许。

    并发说明：检查与插入之间存在极小的竞态窗口（两个请求同时通过检查）。
    单账号个人站可接受；``username`` 的唯一约束会兜住同名重复插入。
    """
    if await repo.count_users(db) > 0:
        raise BizError(ErrorCode.SETUP_ALREADY_DONE)
    reason = validate_password_strength(password, username=username)
    if reason is not None:
        raise BizError(ErrorCode.PASSWORD_TOO_WEAK, reason)
    user = repo.build_user(username=username, display_name=display_name)
    await repo.add_user(db, user)
    # 走与「改密码」同一条写入路径：这样 password_changed_at 之类的一致性
    # 由一处保证，不会出现「初始化设的密码没有改动时间」这种半吊子状态。
    await repo.set_password_hash(db, user, hash_password(password))
    await db.commit()
    await db.refresh(user)
    return user


# ---------------- 会话 ----------------

# 「最后活跃」的写入间隔：后台只是展示给人看，没必要每个请求都 UPDATE 一次
_LAST_SEEN_INTERVAL = timedelta(minutes=5)


def extract_user_agent(request: Request | None) -> str | None:
    """取原始 UA 串（截断到列宽）。辨认设备用，不做解析——解析交给前端。"""
    if request is None:
        return None
    ua = request.headers.get("user-agent")
    return ua[:400] if ua else None


def extract_client_ip(request: Request | None) -> str | None:
    """取客户端 IP。

    后端跑在容器里、前面是 OpenResty，`request.client.host` 只会是反代自己的地址，
    所以优先读反代写入的头。`X-Real-IP` 是单值、由 nginx 覆写，比可被追加的
    `X-Forwarded-For` 更可信，故优先。取不到时退回 TCP 来源（本地直连场景）。

    注意：这个值**只用于展示**，不参与任何鉴权判断。
    """
    if request is None:
        return None
    real = request.headers.get("x-real-ip")
    if real:
        return real.strip()[:64]
    forwarded = request.headers.get("x-forwarded-for")
    if forwarded:
        return forwarded.split(",")[0].strip()[:64]
    return request.client.host if request.client else None


async def create_session(
    db: AsyncSession, user: User, *, request: Request | None = None
) -> str:
    """签发会话，返回明文 token（仅此一次，库内只存哈希）。

    `request` 用来记录设备信息（UA / IP），后台「已登录设备」列表靠它辨认。
    留成可选是为了让测试与内部调用不必构造请求对象。
    """
    token = generate_token(32)
    now = utc_now_naive()
    session = Session(
        user_id=user.id,
        token_hash=sha256_hex(token),
        expires_at=now + timedelta(days=settings.SESSION_EXPIRE_DAYS),
        created_at=now,
        user_agent=extract_user_agent(request),
        ip_address=extract_client_ip(request),
        last_seen_at=now,
    )
    await repo.add_session(db, session)
    await db.commit()
    return token


async def list_sessions(
    db: AsyncSession, user: User, *, current_token: str | None = None
) -> list[dict[str, Any]]:
    """列出该账号所有未过期的登录会话，标出哪条是当前这条。

    只回设备信息，**不回 token**（库内也只存哈希，本来就拿不到）。
    """
    rows = await repo.list_active_sessions(db, user.id, utc_now_naive())
    current_hash = sha256_hex(current_token) if current_token else None
    return [
        {
            "id": s.id,
            "user_agent": s.user_agent,
            "ip_address": s.ip_address,
            "created_at": to_iso8601(s.created_at),
            "last_seen_at": to_iso8601(s.last_seen_at) if s.last_seen_at else None,
            "expires_at": to_iso8601(s.expires_at),
            "current": current_hash is not None and s.token_hash == current_hash,
        }
        for s in rows
    ]


async def revoke_session_by_id(
    db: AsyncSession,
    user: User,
    session_id: int,
    *,
    current_token: str | None = None,
) -> None:
    """撤销指定设备的登录（按会话主键）。

    与下面的 `revoke_session`（按 token 撤销，登出用）区分开：
    那个是自己退出，这个是踢掉别的设备。
    """
    session = await repo.get_session(db, session_id)
    if session is None or session.user_id != user.id:
        raise BizError(ErrorCode.SESSION_NOT_FOUND)
    if current_token and session.token_hash == sha256_hex(current_token):
        raise BizError(ErrorCode.CANNOT_REVOKE_CURRENT_SESSION)
    await repo.delete_session(db, session)
    await db.commit()


async def resolve_session(db: AsyncSession, token: str) -> User | None:
    """校验会话并按需滑动续期，返回账号；无效或过期返回 ``None``。"""
    if not token:
        return None
    session = await repo.get_session_by_hash(db, sha256_hex(token))
    if session is None:
        return None

    now = utc_now_naive()
    if session.expires_at <= now:
        await repo.delete_session(db, session)
        await db.commit()
        return None

    # 两处更新都节流，避免每个请求都写一次库：
    # - 滑动续期：剩余有效期不足一半时才续；
    # - last_seen_at：距上次记录超过 5 分钟才更新（后台展示「最后活跃」，不必精确）。
    window = timedelta(days=settings.SESSION_EXPIRE_DAYS)
    touched = False
    if session.expires_at - now < window / 2:
        await repo.extend_session(db, session, now + window)
        touched = True
    if session.last_seen_at is None or now - session.last_seen_at > _LAST_SEEN_INTERVAL:
        await repo.touch_session(db, session, now)
        touched = True
    if touched:
        await db.commit()

    return await repo.get_user(db, session.user_id)


async def revoke_session(db: AsyncSession, token: str) -> None:
    """登出：删除该会话。"""
    if not token:
        return
    session = await repo.get_session_by_hash(db, sha256_hex(token))
    if session is not None:
        await repo.delete_session(db, session)
        await db.commit()


async def revoke_all_sessions(db: AsyncSession, user_id: int) -> int:
    count = await repo.delete_sessions_for_user(db, user_id)
    await db.commit()
    return count


# ---------------- Passkey 注册 ----------------


async def begin_passkey_registration(db: AsyncSession, user: User) -> tuple[dict[str, Any], str]:
    registration, _ = build_passkey_services(db)
    try:
        return await registration.begin(passkey_user(user))
    except PasskeyError as exc:
        raise _translate_passkey_error(exc) from exc


async def finish_passkey_registration(
    db: AsyncSession,
    *,
    credential: dict[str, Any] | str,
    state: str,
    device_name: str = "",
) -> dict[str, Any]:
    registration, _ = build_passkey_services(db)
    try:
        stored = await registration.finish(
            response=credential, handle=state, device_name=device_name
        )
    except PasskeyError as exc:
        await db.rollback()
        raise _translate_passkey_error(exc) from exc
    await db.commit()
    return {
        "credential_id": _b64url(stored.credential_id),
        "device_name": stored.device_name,
        "transports": [str(t.value) for t in stored.transports],
    }


# ---------------- Passkey 登录 ----------------


async def begin_passkey_login(db: AsyncSession) -> tuple[dict[str, Any], str]:
    """发起登录断言。单账号体系下先按账号限定 allowCredentials。

    若 ``users`` 尚未初始化或没有可用 Passkey，返回统一错误。
    """
    if await repo.count_users(db) == 0:
        raise BizError(ErrorCode.UNAUTHENTICATED, "尚未初始化，请先完成初始化")
    user = await _single_user(db)
    _, authentication = build_passkey_services(db)
    try:
        return await authentication.begin(user_id=str(user.id))
    except PasskeyError as exc:
        raise _translate_passkey_error(exc) from exc


async def finish_passkey_login(
    db: AsyncSession,
    *,
    credential: dict[str, Any] | str,
    state: str,
) -> User:
    """校验断言并返回账号。

    **不再要求 TOTP**：Passkey 本身已包含「设备持有 + 生物识别/PIN」两道，
    再叠一层动态码只是让每次登录多一步。密码那条路仍然强制第二因子，
    两条路的安全性由各自的因子保证（见附录 A D50）。
    """
    _, authentication = build_passkey_services(db)
    try:
        result = await authentication.finish(response=credential, handle=state)
    except PasskeyError as exc:
        await db.rollback()
        raise _translate_passkey_error(exc) from exc
    await db.commit()

    user = await repo.get_user(db, int(result.user_id))
    if user is None:
        raise BizError(ErrorCode.UNAUTHENTICATED)
    # Passkey 登录成功也算一次「证明身份」，顺手解除密码失败锁定，
    # 否则用户明明能用 Passkey 进来，却还被密码的锁挡着改不了密码。
    if user.failed_login_count or user.locked_until is not None:
        await repo.reset_login_failures(db, user)
        await db.commit()
    return user


# ---------------- 密码登录 ----------------


async def _register_login_failure(db: AsyncSession, user: User) -> None:
    """记一次失败并按指数退避决定是否锁定。"""
    user.failed_login_count += 1
    seconds = lock_seconds_for(user.failed_login_count)
    if seconds:
        user.locked_until = utc_now_naive() + timedelta(seconds=seconds)
    await db.commit()


def _locked_seconds_left(user: User, now: datetime) -> int:
    if user.locked_until is None:
        return 0
    remaining = (user.locked_until - now).total_seconds()
    return max(0, int(remaining))


async def login_with_password(db: AsyncSession, *, password: str) -> tuple[User, bool]:
    """密码登录，返回 ``(账号, 是否需要第二因子)``。

    第二因子只在**已绑定 TOTP** 时要求；TOTP 是可选步骤，
    没绑的账号只用密码即可登录（否则跳过 TOTP 的用户将无法用密码登录）。

    错误处理上刻意区分三种情况，前端要给出完全不同的引导：
    - 锁定中 → 告诉还要等多久；
    - 账号未设密码 → 引导改用 Passkey；
    - 密码错误 → 不透露账号是否存在（单账号场景下意义有限，但保持一致）。
    """
    user = await _single_user(db)
    now = utc_now_naive()

    left = _locked_seconds_left(user, now)
    if left > 0:
        raise BizError(ErrorCode.LOGIN_LOCKED, f"登录尝试过于频繁，请在 {left} 秒后重试")

    if not user.password_hash:
        raise BizError(ErrorCode.PASSWORD_NOT_SET)

    if not verify_password(password, user.password_hash):
        await _register_login_failure(db, user)
        raise BizError(ErrorCode.PASSWORD_INVALID)

    await repo.reset_login_failures(db, user)
    await db.commit()

    totp = await repo.get_totp(db, user.id)
    return user, bool(totp is not None and totp.confirmed)


async def change_password(
    db: AsyncSession,
    user: User,
    *,
    new_password: str,
    current_password: str | None = None,
    totp_code: str | None = None,
    keep_session_token: str | None = None,
) -> int:
    """修改密码，返回被作废的其它会话数。

    已设密码的账号必须证明身份（旧密码或 TOTP 动态码）；未设密码的历史账号
    可直接设置——会话本身已经证明了身份，再要一个不存在的旧密码是死循环。
    """
    reason = validate_password_strength(new_password, username=user.username)
    if reason is not None:
        raise BizError(ErrorCode.PASSWORD_TOO_WEAK, reason)

    if user.password_hash:
        proven = bool(current_password) and verify_password(
            current_password or "", user.password_hash
        )
        if not proven and totp_code:
            await verify_totp_login(db, user, totp_code)
            proven = True
        if not proven:
            raise BizError(ErrorCode.PASSWORD_INVALID, "请填写当前密码，或使用验证器动态码")

    await repo.set_password_hash(db, user, hash_password(new_password))
    # 密码可能已经泄露给别人，其它会话必须失效；改密码的这台设备保留。
    revoked = 0
    if keep_session_token:
        revoked = await repo.delete_other_sessions(db, user.id, sha256_hex(keep_session_token))
    await db.commit()
    return revoked


async def _single_user(db: AsyncSession) -> User:
    """取唯一账号。"""
    user = await repo.get_first_user(db)
    if user is None:
        raise BizError(ErrorCode.UNAUTHENTICATED)
    return user


def _b64url(raw: bytes) -> str:
    return base64.urlsafe_b64encode(raw).rstrip(b"=").decode("ascii")


# ---------------- TOTP ----------------


async def begin_totp_setup(db: AsyncSession, user: User) -> dict[str, Any]:
    """生成并暂存 TOTP secret（未确认），返回 otpauth URI 供扫码。

    未确认的 secret 不会影响登录：只有 ``confirmed=True`` 才要求第二因子。
    """
    secret = pyotp.random_base32()
    await repo.upsert_totp(
        db, user_id=user.id, secret_encrypted=_encrypt_secret(secret), confirmed=False
    )
    await db.commit()
    uri = pyotp.TOTP(secret).provisioning_uri(name=user.username, issuer_name=settings.TOTP_ISSUER)
    return {"secret": secret, "otpauth_uri": uri, "issuer": settings.TOTP_ISSUER}


async def confirm_totp(db: AsyncSession, user: User, code: str) -> list[str]:
    """校验并确认绑定，同时生成首批恢复码（明文仅返回一次）。"""
    record = await repo.get_totp(db, user.id)
    if record is None:
        raise BizError(ErrorCode.TOTP_VERIFY_FAILED, "尚未开始绑定 TOTP")
    if record.confirmed:
        raise BizError(ErrorCode.TOTP_VERIFY_FAILED, "TOTP 已绑定，如需重绑请先解绑")

    secret = _decrypt_secret(record.secret_encrypted)
    if not pyotp.TOTP(secret).verify(code.strip(), valid_window=1):
        raise BizError(ErrorCode.TOTP_VERIFY_FAILED)

    record.confirmed = True
    codes = await _issue_recovery_codes(db, user.id)
    await db.commit()
    return codes


async def verify_totp_login(db: AsyncSession, user: User, code: str) -> None:
    """登录第二因子校验。"""
    record = await repo.get_totp(db, user.id)
    if record is None or not record.confirmed:
        raise BizError(ErrorCode.TOTP_VERIFY_FAILED, "账号未绑定 TOTP")
    secret = _decrypt_secret(record.secret_encrypted)
    if not pyotp.TOTP(secret).verify(code.strip(), valid_window=1):
        raise BizError(ErrorCode.TOTP_VERIFY_FAILED)


async def disable_totp(db: AsyncSession, user: User) -> None:
    """解绑 TOTP 并作废全部恢复码。"""
    await repo.delete_totp(db, user.id)
    await repo.delete_recovery_codes(db, user.id)
    await db.commit()


# ---------------- 恢复码 ----------------


def _new_recovery_code() -> str:
    groups = ["".join(secrets.choice(_RECOVERY_ALPHABET) for _ in range(4)) for _ in range(2)]
    return "-".join(groups)


async def _issue_recovery_codes(db: AsyncSession, user_id: int) -> list[str]:
    """作废旧码并生成新码，返回明文列表（调用方负责 commit）。"""
    plain = [_new_recovery_code() for _ in range(RECOVERY_CODE_COUNT)]
    hashes = [
        bcrypt.hashpw(code.encode("utf-8"), bcrypt.gensalt()).decode("utf-8") for code in plain
    ]
    await repo.delete_recovery_codes(db, user_id)
    await repo.add_recovery_codes(db, user_id=user_id, code_hashes=hashes)
    return plain


async def regenerate_recovery_codes(db: AsyncSession, user: User) -> list[str]:
    """后台重新生成一批恢复码，旧码立即作废。"""
    record = await repo.get_totp(db, user.id)
    if record is None or not record.confirmed:
        raise BizError(ErrorCode.TOTP_VERIFY_FAILED, "请先绑定 TOTP 再生成恢复码")
    codes = await _issue_recovery_codes(db, user.id)
    await db.commit()
    return codes


async def consume_recovery_code(db: AsyncSession, user: User, code: str) -> None:
    """校验并消费一个恢复码。已使用的码不再参与匹配。"""
    normalized = code.strip().upper()
    if not normalized:
        raise BizError(ErrorCode.RECOVERY_CODE_INVALID)
    rows = await repo.list_recovery_codes(db, user.id)
    for row in rows:
        if row.used:
            continue
        if bcrypt.checkpw(normalized.encode("utf-8"), row.code_hash.encode("utf-8")):
            row.used = True
            row.used_at = utc_now_naive()
            await db.commit()
            return
    raise BizError(ErrorCode.RECOVERY_CODE_INVALID)


# ---------------- 第二因子中间态令牌 ----------------


def issue_pending_token(user_id: int) -> str:
    return sign_payload(
        {"uid": user_id, "scope": "totp"},
        _pending_secret(),
        ttl_seconds=PENDING_TOKEN_TTL,
    )


def parse_pending_token(token: str) -> int | None:
    payload = verify_payload(token, _pending_secret())
    if payload is None or payload.get("scope") != "totp":
        return None
    uid = payload.get("uid")
    if not isinstance(uid, int):
        return None
    return uid


async def get_user_by_pending_token(db: AsyncSession, token: str) -> User:
    user_id = parse_pending_token(token)
    if user_id is None:
        raise BizError(ErrorCode.UNAUTHENTICATED, "第二因子令牌无效或已过期")
    user = await repo.get_user(db, user_id)
    if user is None:
        raise BizError(ErrorCode.UNAUTHENTICATED)
    return user


# ---------------- 账号状态 ----------------


async def get_account_state(db: AsyncSession, user: User) -> dict[str, Any]:
    credentials = await SqlCredentialRepository(db).list_by_user(str(user.id))
    totp = await repo.get_totp(db, user.id)
    return {
        "id": user.id,
        "username": user.username,
        "display_name": user.display_name,
        "created_at": to_iso8601(user.created_at),
        "passkey_count": len(credentials),
        "totp_enabled": bool(totp is not None and totp.confirmed),
        "recovery_codes_remaining": await repo.count_unused_recovery_codes(db, user.id),
        # 前端据此决定「密码登录」入口是否可用、以及安全页显示「设置密码」还是「修改密码」
        "password_set": bool(user.password_hash),
        "password_changed_at": to_iso8601(user.password_changed_at),
    }


async def list_passkeys(db: AsyncSession, user: User) -> list[dict[str, Any]]:
    credentials = await SqlCredentialRepository(db).list_by_user(str(user.id))
    return [
        {
            "credential_id": _b64url(item.credential_id),
            "name": item.device_name,
            "transports": [str(t.value) for t in item.transports],
            "created_at": to_iso8601(item.created_at),
            "last_used_at": to_iso8601(item.last_used_at),
            "backup_eligible": item.backup_eligible,
        }
        for item in credentials
    ]


async def rename_passkey(db: AsyncSession, user: User, credential_id: str, name: str) -> None:
    raw = _b64url_decode(credential_id)
    if raw is None:
        raise BizError(ErrorCode.PARAM_INVALID, "credential_id 不是合法的 base64url")
    await SqlCredentialRepository(db).rename(raw, str(user.id), name)
    await db.commit()


async def delete_passkey(db: AsyncSession, user: User, credential_id: str) -> None:
    """删除一枚 Passkey。

    仅剩一枚时拒绝：Passkey 是**必需**的登录方式（见附录 A D50），
    删光就只剩密码一条腿，与初始化时的硬要求矛盾。
    """
    credentials = await SqlCredentialRepository(db).list_by_user(str(user.id))
    if len(credentials) <= 1:
        raise BizError(
            ErrorCode.PASSKEY_REQUIRED,
            "至少需要保留一枚 Passkey，请先注册新设备再删除当前设备",
        )
    raw = _b64url_decode(credential_id)
    if raw is None:
        raise BizError(ErrorCode.PARAM_INVALID, "credential_id 不是合法的 base64url")
    await SqlCredentialRepository(db).delete(raw, str(user.id))
    await db.commit()


def _b64url_decode(value: str) -> bytes | None:
    try:
        padding = "=" * (-len(value) % 4)
        return base64.urlsafe_b64decode(value + padding)
    except (binascii.Error, ValueError):
        return None
