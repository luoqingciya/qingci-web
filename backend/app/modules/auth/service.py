"""认证业务逻辑。

流程依据规划书第六章，并按实际使用需要做了一处调整（记入附录 A D50）：

- **首次初始化**：``users`` 为空时创建账号（**用户名 + 密码**）→ 注册第一枚
  Passkey（**必需**）→ 绑定 TOTP（**可选**）→ 绑定了 TOTP 才生成恢复码；
- **日常登录**两条独立路径：
  1. **Passkey 断言** → 直接签发会话（不再要求 TOTP）；
  2. **密码** → 若已绑定 TOTP 则要求第二因子（TOTP 或恢复码）→ 签发会话；
     未绑定 TOTP 时密码直接通过。
- 第二因子前的中间态令牌入库记录摘要、尝试次数上限与单次消费标记，防爆破与重放。
- 密码连续失败会按指数退避锁定（计数存库，跨 worker 有效）。
"""

from __future__ import annotations

import asyncio
import base64
import binascii
import secrets
from datetime import UTC, datetime, timedelta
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
from sqlalchemy import func, select, update
from sqlalchemy.exc import IntegrityError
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
from app.core.utils import resolve_client_ip, to_iso8601, utc_now_naive
from app.modules.auth import repository as repo
from app.modules.auth.models import PasskeyCredential, PendingSecondFactor, Session, User
from app.modules.auth.passkey_store import (
    SqlCredentialRepository,
    build_passkey_services,
    mark_challenge_used,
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
# 第二因子中间态令牌有效期（秒）与单个令牌最大校验次数
PENDING_TOKEN_TTL = 300
MAX_PENDING_TOKEN_ATTEMPTS = 5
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
        raise BizError(
            ErrorCode.INTERNAL_ERROR,
            "TOTP 密钥无法解密。请改用 Passkey 或恢复码登录。"
            "如刚恢复过备份，请核对旧站的 FERNET_KEY。",
        ) from exc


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
    """``users`` 表是否已有账号，以及本次初始化是否需要引导口令。

    前端据此决定要不要显示口令输入框——没配 `SETUP_TOKEN` 时不显示，
    免得让人对着一个「不知道填什么」的必填框发呆。
    """
    initialized = await repo.count_users(db) > 0
    has_passkey = False
    if initialized:
        # 「账号建好了但还没绑 Passkey」= 初始化向导停在第二步。
        # 换一台设备重进 /setup 时，前端要靠这个字段把向导接上，
        # 而不是被路由守卫一脚踢去登录页（那时用户还没有可用的登录方式）。
        has_passkey = bool(await db.scalar(select(func.count()).select_from(PasskeyCredential)))
    return {
        "initialized": initialized,
        "has_passkey": has_passkey,
        "requires_token": bool(settings.SETUP_TOKEN.strip()),
    }


async def create_initial_user(
    db: AsyncSession,
    *,
    username: str,
    display_name: str,
    password: str,
    setup_token: str | None = None,
) -> User:
    """创建唯一账号。仅当 users 表为空时允许。

    并发下「先 count 再 insert」必然漏：两个请求同时读到 0，就各建一个账号。
    ``username`` 的唯一约束只挡同名，挡不住两个不同名。

    真正的互斥交给 ``users.singleton`` 上的唯一索引——所有行该列都是 1，
    第二行插不进来，撞约束即视为「已初始化」。

    曾经试过 ``SELECT ... FOR UPDATE`` 再读，但那会死锁：空表上的 gap lock
    彼此**兼容**，两个事务都能拿到，随后各自的 INSERT 插入意向锁互等，
    InnoDB 直接报 1213。
    """
    # 引导口令：配了就必须带对。用 compare_digest 而非 ==，避免时序侧信道
    # （虽然初始化只做一次，但没理由在这里破例）。
    expected = settings.SETUP_TOKEN.strip()
    if expected and not secrets.compare_digest(setup_token or "", expected):
        raise BizError(ErrorCode.FORBIDDEN, "引导口令不正确")

    reason = validate_password_strength(password, username=username)
    if reason is not None:
        raise BizError(ErrorCode.PASSWORD_TOO_WEAK, reason)

    # 快速失败（正常路径下 99.9% 走这里），但**不作为唯一防线**：
    # 真正的互斥由 users.singleton 上的唯一索引保证。
    if await repo.count_users(db) > 0:
        raise BizError(ErrorCode.SETUP_ALREADY_DONE)

    user = repo.build_user(username=username, display_name=display_name)
    try:
        await repo.add_user(db, user)
        # 走与「改密码」同一条写入路径：这样 password_changed_at 之类的一致性
        # 由一处保证，不会出现「初始化设的密码没有改动时间」这种半吊子状态。
        await repo.set_password_hash(db, user, await asyncio.to_thread(hash_password, password))
        await db.commit()
    except IntegrityError:
        # 并发初始化：另一个请求先插入成功。flush 时就可能撞约束，
        # 因此整段都要兜住，回滚后按「已初始化」返回。
        await db.rollback()
        raise BizError(ErrorCode.SETUP_ALREADY_DONE) from None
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

    统一走 :func:`app.core.utils.resolve_client_ip`（X-Real-IP 优先，
    XFF 取最后一段，理由见该函数 docstring）。此前本模块与 core 各有
    一套实现且口径不一致（core 取 XFF 第一段，可被考生伪造），已合并。

    取不到时退回 TCP 来源（本地直连场景）。这个值**只用于展示**，
    不参与任何鉴权判断。
    """
    if request is None:
        return None
    return resolve_client_ip(
        request.headers,
        request.client.host if request.client else None,
    )


async def create_session(db: AsyncSession, user: User, *, request: Request | None = None) -> str:
    """签发会话，返回明文 token（仅此一次，库内只存哈希）。

    `request` 用来记录设备信息（UA / IP），后台「已登录设备」列表靠它辨认。
    留成可选是为了让测试与内部调用不必构造请求对象。
    """
    token = generate_token(32)
    now = utc_now_naive()
    effective_days = min(settings.SESSION_EXPIRE_DAYS, settings.SESSION_MAX_AGE_DAYS)
    session = Session(
        user_id=user.id,
        token_hash=sha256_hex(token),
        expires_at=now + timedelta(days=effective_days),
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
    now = utc_now_naive()
    min_created_at = now - timedelta(days=settings.SESSION_MAX_AGE_DAYS)
    rows = await repo.list_active_sessions(db, user.id, now, min_created_at=min_created_at)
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


async def revoke_other_sessions(
    db: AsyncSession,
    user: User,
    *,
    current_token: str | None = None,
) -> int:
    """一键撤销除当前设备外的所有活跃登录会话。"""
    if not current_token:
        raise BizError(ErrorCode.UNAUTHENTICATED, "无法识别当前设备会话")
    revoked = await repo.delete_other_sessions(db, user.id, sha256_hex(current_token))
    await db.commit()
    return revoked


async def notify_if_new_device_login(
    db: AsyncSession,
    user: User,
    *,
    request: Request | None,
    method: str,
) -> None:
    """检测新设备/新 IP 登录并按运维告警开关推送提醒（永不阻断登录主流程）。"""
    try:
        from app.modules.ops import service as ops_service

        ip = extract_client_ip(request) or "unknown"
        ua = (extract_user_agent(request) or "")[:120]
        fp = sha256_hex(f"{ip}|{ua}")[:16]

        state = await ops_service.get_kv_state(db, "known_login_devices")
        known: list[str] = list((state or {}).get("fps") or [])
        if fp in known:
            return

        is_first_seed = len(known) == 0
        updated = [*known, fp][-30:]
        await ops_service.set_kv_state(db, "known_login_devices", {"fps": updated})

        # 首次记录设备时静默建档，避免升级后首次登录误报
        if is_first_seed:
            return

        cfg = await ops_service.get_or_create_alert_config(db)
        if not cfg.enabled or not cfg.alert_login_new_device:
            return

        await ops_service.send_alert(
            alert_key=f"auth:new_device:{fp}",
            subject=f"新设备登录提醒（{method}）",
            body=(
                f"- 账号：{user.username}\n"
                f"- 登录方式：{method}\n"
                f"- 来源 IP：{ip}\n"
                f"- 浏览器/设备：{ua or '未知'}\n"
                "如非本人操作，请立即前往后台「安全」页下线异常设备并修改密码。"
            ),
            level="warning",
        )
    except Exception:
        return


async def resolve_session_with_renewal(
    db: AsyncSession, token: str
) -> tuple[User | None, int | None]:
    """校验会话并按需滑动续期，返回 ``(账号, 需要刷新的 Cookie max_age 秒数)``。"""
    if not token:
        return None, None
    session = await repo.get_session_by_hash(db, sha256_hex(token))
    if session is None:
        return None, None

    now = utc_now_naive()
    absolute_limit = session.created_at + timedelta(days=settings.SESSION_MAX_AGE_DAYS)
    if session.expires_at <= now or now >= absolute_limit:
        await repo.delete_session(db, session)
        await db.commit()
        return None, None

    # 两处更新都节流，避免每个请求都写一次库：
    # - 滑动续期：剩余有效期不足一半时才续，但不超过会话创建起的绝对上限；
    # - last_seen_at：距上次记录超过 5 分钟才更新（后台展示「最后活跃」，不必精确）。
    window = timedelta(days=settings.SESSION_EXPIRE_DAYS)
    touched = False
    renew_max_age: int | None = None
    if session.expires_at - now < window / 2:
        next_expiry = min(now + window, absolute_limit)
        if next_expiry > session.expires_at:
            await repo.extend_session(db, session, next_expiry)
            touched = True
            renew_max_age = max(1, int((next_expiry - now).total_seconds()))
    if session.last_seen_at is None or now - session.last_seen_at > _LAST_SEEN_INTERVAL:
        await repo.touch_session(db, session, now)
        touched = True
    if touched:
        await db.commit()

    return await repo.get_user(db, session.user_id), renew_max_age


async def resolve_session(db: AsyncSession, token: str) -> User | None:
    """校验会话并按需滑动续期，返回账号；无效、过期或超绝对上限返回 ``None``。"""
    user, _ = await resolve_session_with_renewal(db, token)
    return user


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


async def begin_passkey_registration(
    db: AsyncSession,
    user: User,
    *,
    password: str | None = None,
    totp_code: str | None = None,
) -> tuple[dict[str, Any], str]:
    # 首次注册（初始化向导第 2 步）不要求复核：密码刚刚设完，同一会话里再问一次
    # 纯属添堵。**补注册第二枚**时必须复核——被劫持的会话给自己加一把钥匙，
    # 是这类攻击里最难清理的一种。
    if await SqlCredentialRepository(db).list_by_user(str(user.id)):
        await require_step_up(db, user, password=password, totp_code=totp_code)

    registration, _ = build_passkey_services(db)
    try:
        data = await registration.begin(passkey_user(user))
    except PasskeyError as exc:
        raise _translate_passkey_error(exc) from exc
    # 挑战行必须**先落库**：finish 是下一个请求、另一个会话，
    # 不提交的话那次 consume 找不到记录，注册会随机失败。
    await db.commit()
    return data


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
        await mark_challenge_used(db, state)
        await db.commit()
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
        data = await authentication.begin(user_id=str(user.id))
    except PasskeyError as exc:
        raise _translate_passkey_error(exc) from exc
    # 同 begin_passkey_registration：挑战必须先提交，finish 才能消费到
    await db.commit()
    return data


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
        await mark_challenge_used(db, state)
        await db.commit()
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
    """记一次失败并按指数退避决定是否锁定。

    计数必须走**数据库原子自增**：早期是 ``user.failed_login_count += 1``，
    属于读-改-写，并发爆破时多个请求各自 +1 后互相覆盖，
    攻击者可以用远超阈值的次数绕过锁定。
    """
    await db.execute(
        update(User)
        .where(User.id == user.id)
        .values(failed_login_count=User.failed_login_count + 1)
    )
    await db.commit()
    # 拿回自增后的真实值再决定锁定档位
    await db.refresh(user)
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

    if not await asyncio.to_thread(verify_password, password, user.password_hash):
        await _register_login_failure(db, user)
        raise BizError(ErrorCode.PASSWORD_INVALID)

    totp = await repo.get_totp(db, user.id)
    totp_required = bool(totp is not None and totp.confirmed)
    # 若需第二因子，此时**绝不能**清零失败计数——否则密码泄露后攻击者每试 4 次 TOTP
    # 就重调一次密码登录接口即可把失败计数归零，彻底绕过 5 次锁定。
    if not totp_required:
        await repo.reset_login_failures(db, user)
        await db.commit()

    return user, totp_required


async def change_password(
    db: AsyncSession,
    user: User,
    *,
    new_password: str,
    current_password: str | None = None,
    totp_code: str | None = None,
    keep_session_token: str | None = None,
) -> tuple[int, str | None]:
    """修改密码，返回 ``(被作废的其它会话数, 轮换后的当前会话新 token)``。

    已设密码的账号必须证明身份（旧密码或 TOTP 动态码）；未设密码的历史账号
    可直接设置——会话本身已经证明了身份，再要一个不存在的旧密码是死循环。
    """
    reason = validate_password_strength(new_password, username=user.username)
    if reason is not None:
        raise BizError(ErrorCode.PASSWORD_TOO_WEAK, reason)

    if user.password_hash:
        proven = False
        if current_password:
            left = _locked_seconds_left(user, utc_now_naive())
            if left > 0:
                raise BizError(ErrorCode.LOGIN_LOCKED, f"验证尝试过于频繁，请在 {left} 秒后重试")
            if await asyncio.to_thread(verify_password, current_password, user.password_hash):
                await repo.reset_login_failures(db, user)
                proven = True
            else:
                await _register_login_failure(db, user)
        if not proven and totp_code:
            await verify_totp_login(db, user, totp_code)
            proven = True
        if not proven:
            raise BizError(ErrorCode.PASSWORD_INVALID, "请填写当前密码，或使用验证器动态码")

    await repo.set_password_hash(db, user, await asyncio.to_thread(hash_password, new_password))
    # 密码可能已经泄露给别人，其它会话必须失效；当前会话保留但轮换 token，
    # 避免旧 Cookie 曾被截获后继续有效。
    revoked = 0
    new_token: str | None = None
    if keep_session_token:
        current_hash = sha256_hex(keep_session_token)
        revoked = await repo.delete_other_sessions(db, user.id, current_hash)
        current_session = await repo.get_session_by_hash(db, current_hash)
        if current_session is not None:
            new_token = generate_token(32)
            await repo.rotate_session_token(
                db, current_session, sha256_hex(new_token), utc_now_naive()
            )
    await db.commit()
    return revoked, new_token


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

    **已绑定账号必须显式解绑后才能重绑**：早期实现会直接 upsert 覆盖，
    结果是一个被盗用的会话调一次 ``/totp/setup`` 就能把 2FA 静默关掉。
    """
    existing = await repo.get_totp(db, user.id)
    if existing is not None and existing.confirmed:
        raise BizError(ErrorCode.TOTP_VERIFY_FAILED, "TOTP 已绑定，如需重绑请先解绑")

    secret = pyotp.random_base32()
    await repo.upsert_totp(
        db, user_id=user.id, secret_encrypted=_encrypt_secret(secret), confirmed=False
    )
    await db.commit()
    uri = pyotp.TOTP(secret).provisioning_uri(name=user.username, issuer_name=settings.TOTP_ISSUER)
    return {"secret": secret, "otpauth_uri": uri, "issuer": settings.TOTP_ISSUER}


# TOTP 时间片长度（RFC 6238 默认 30 秒）
_TOTP_INTERVAL = 30


def _totp_timestep(now: datetime) -> int:
    """UTC 时间 → TOTP 时间片编号。"""
    return int(now.replace(tzinfo=UTC).timestamp()) // _TOTP_INTERVAL


def _match_totp_timestep(secret: str, code: str, now: datetime) -> int | None:
    """返回命中的时间片编号，未命中返回 ``None``。

    ``valid_window=1`` 允许当前片与前后各一片，这里逐片比对是因为重放防护
    需要知道**具体命中的是哪一片**，而 ``pyotp.verify`` 只返回布尔值。
    """
    totp = pyotp.TOTP(secret, interval=_TOTP_INTERVAL)
    current = _totp_timestep(now)
    for offset in (-1, 0, 1):
        step = current + offset
        if secrets.compare_digest(totp.generate_otp(step), code):
            return step
    return None


async def _verify_totp_code(db: AsyncSession, user: User, code: str) -> int:
    """校验动态码并消费该时间片，返回命中的时间片编号。

    三重防护：
    1. 锁定中直接拒绝（失败计数与密码登录共用一套指数退避锁定）；
    2. 时间片单调递增——同一验证码在 90 秒有效窗内不能二次使用；
    3. 校验失败计入登录失败次数，6 位码无法被高速爆破。
    """
    now = utc_now_naive()
    left = _locked_seconds_left(user, now)
    if left > 0:
        raise BizError(ErrorCode.LOGIN_LOCKED, f"验证尝试过于频繁，请在 {left} 秒后重试")

    record = await repo.get_totp(db, user.id)
    if record is None or not record.confirmed:
        raise BizError(ErrorCode.TOTP_VERIFY_FAILED, "账号未绑定 TOTP")

    secret = _decrypt_secret(record.secret_encrypted)
    step = _match_totp_timestep(secret, code.strip(), now)

    if step is None:
        await _register_login_failure(db, user)
        raise BizError(ErrorCode.TOTP_VERIFY_FAILED)

    if not await repo.claim_totp_timestep(db, record.id, step):
        await _register_login_failure(db, user)
        raise BizError(ErrorCode.TOTP_VERIFY_FAILED, "该动态码已被使用，请等待下一个")

    if user.failed_login_count or user.locked_until is not None:
        await repo.reset_login_failures(db, user)
    await db.commit()
    return step


async def confirm_totp(db: AsyncSession, user: User, code: str) -> list[str]:
    """校验并确认绑定，同时生成首批恢复码（明文仅返回一次）。"""
    record = await repo.get_totp(db, user.id)
    if record is None:
        raise BizError(ErrorCode.TOTP_VERIFY_FAILED, "尚未开始绑定 TOTP")
    if record.confirmed:
        raise BizError(ErrorCode.TOTP_VERIFY_FAILED, "TOTP 已绑定，如需重绑请先解绑")

    secret = _decrypt_secret(record.secret_encrypted)
    if _match_totp_timestep(secret, code.strip(), utc_now_naive()) is None:
        raise BizError(ErrorCode.TOTP_VERIFY_FAILED)

    record.confirmed = True
    # 刻意**不**记录 last_used_timestep：绑定确认与随后的登录往往发生在同一个
    # 30 秒时间片里（确认完就退出重登），若在这里消费时间片，用户会莫名其妙
    # 被「该动态码已被使用」挡在门外。重放防护只作用于登录校验。
    codes = await _issue_recovery_codes(db, user.id)
    await db.commit()
    return codes


async def verify_totp_login(db: AsyncSession, user: User, code: str) -> None:
    """登录 / 二次验证时的动态码校验（含防重放与失败计数）。"""
    await _verify_totp_code(db, user, code)


async def require_step_up(
    db: AsyncSession,
    user: User,
    *,
    password: str | None = None,
    totp_code: str | None = None,
) -> None:
    """敏感操作前的二次身份复核（Step-Up）。

    会话不足以证明「是本人」：被劫持的会话可以关闭 2FA、重发恢复码、补一枚攻击者
    自己的 Passkey —— 最后一种即使日后改了密码也依然进得来。

    两种凭据二选一：
    - 密码：校验通过后**清零**失败计数（这是合法用户，不是爆破）；
      校验失败则计入失败次数并走指数退避锁定，避免这个对话框变成新的爆破入口。
    - 动态码：复用登录时的 `_verify_totp_code`（含锁定检查、防重放、失败计数）。

    都不给 → 明确告知需要复核，而不是静默放行。
    """
    if password:
        left = _locked_seconds_left(user, utc_now_naive())
        if left > 0:
            raise BizError(ErrorCode.LOGIN_LOCKED, f"验证尝试过于频繁，请在 {left} 秒后重试")
        if not user.password_hash:
            raise BizError(ErrorCode.PASSWORD_NOT_SET, "该账号未设置密码，请改用动态码验证")
        if not await asyncio.to_thread(verify_password, password, user.password_hash):
            await _register_login_failure(db, user)
            raise BizError(ErrorCode.PASSWORD_INVALID)
        await repo.reset_login_failures(db, user)
        await db.commit()
        return

    if totp_code:
        await _verify_totp_code(db, user, totp_code)
        return

    raise BizError(ErrorCode.TOTP_VERIFY_FAILED, "该操作需要再次验证身份：请输入密码或动态码")


async def disable_totp(
    db: AsyncSession,
    user: User,
    *,
    password: str | None = None,
    totp_code: str | None = None,
) -> None:
    """解绑 TOTP 并作废全部恢复码（需 Step-Up）。"""
    await require_step_up(db, user, password=password, totp_code=totp_code)
    await repo.delete_totp(db, user.id)
    await repo.delete_recovery_codes(db, user.id)
    await db.commit()


# ---------------- 恢复码 ----------------


def _new_recovery_code() -> str:
    groups = ["".join(secrets.choice(_RECOVERY_ALPHABET) for _ in range(4)) for _ in range(2)]
    return "-".join(groups)


def _hash_recovery_codes(plain: list[str]) -> list[str]:
    """同步批量哈希。单独成函数是为了整段丢进线程池。"""
    return [bcrypt.hashpw(code.encode("utf-8"), bcrypt.gensalt()).decode("utf-8") for code in plain]


def _match_recovered_code(normalized: str, rows: list[tuple[int, str]]) -> int | None:
    """在未使用的恢复码里找一个匹配项，返回其 id。

    同样是同步重活：最多 8 次 bcrypt 比对（每次 ~250ms），不能占着事件循环。
    """
    raw = normalized.encode("utf-8")
    if len(raw) > 72:
        return None
    for row_id, code_hash in rows:
        if bcrypt.checkpw(raw, code_hash.encode("utf-8")):
            return row_id
    return None


async def _issue_recovery_codes(db: AsyncSession, user_id: int) -> list[str]:
    """作废旧码并生成新码，返回明文列表（调用方负责 commit）。"""
    plain = [_new_recovery_code() for _ in range(RECOVERY_CODE_COUNT)]
    hashes = await asyncio.to_thread(_hash_recovery_codes, plain)
    await repo.delete_recovery_codes(db, user_id)
    await repo.add_recovery_codes(db, user_id=user_id, code_hashes=hashes)
    return plain


async def regenerate_recovery_codes(
    db: AsyncSession,
    user: User,
    *,
    password: str | None = None,
    totp_code: str | None = None,
) -> list[str]:
    """后台重新生成一批恢复码，旧码立即作废（需 Step-Up）。

    重发恢复码等于「把这把备用钥匙换成新的」：拿到会话的人重发一批，
    屏幕上就会显示 8 组新码，账号就归他了。
    """
    await require_step_up(db, user, password=password, totp_code=totp_code)
    record = await repo.get_totp(db, user.id)
    if record is None or not record.confirmed:
        raise BizError(ErrorCode.TOTP_VERIFY_FAILED, "请先绑定 TOTP 再生成恢复码")
    codes = await _issue_recovery_codes(db, user.id)
    await db.commit()
    return codes


async def consume_recovery_code(db: AsyncSession, user: User, code: str) -> None:
    """校验并消费一个恢复码。已使用的码不再参与匹配，失败计入锁定。"""
    now = utc_now_naive()
    left = _locked_seconds_left(user, now)
    if left > 0:
        raise BizError(ErrorCode.LOGIN_LOCKED, f"验证尝试过于频繁，请在 {left} 秒后重试")

    normalized = code.strip().upper()
    if not normalized:
        await _register_login_failure(db, user)
        raise BizError(ErrorCode.RECOVERY_CODE_INVALID)
    rows = [row for row in await repo.list_recovery_codes(db, user.id) if not row.used]
    matched_id = await asyncio.to_thread(
        _match_recovered_code, normalized, [(row.id, row.code_hash) for row in rows]
    )
    if matched_id is not None and await repo.claim_recovery_code(db, matched_id, now):
        if user.failed_login_count or user.locked_until is not None:
            await repo.reset_login_failures(db, user)
        await db.commit()
        return
    await _register_login_failure(db, user)
    raise BizError(ErrorCode.RECOVERY_CODE_INVALID)


# ---------------- 第二因子中间态令牌 ----------------


def sign_pending_token(user_id: int) -> str:
    """生成带随机 jti 的签名挂起令牌（纯函数，落库由 :func:`issue_pending_token` 负责）。"""
    return sign_payload(
        {"uid": user_id, "scope": "totp", "jti": generate_token(12)},
        _pending_secret(),
        ttl_seconds=PENDING_TOKEN_TTL,
    )


async def issue_pending_token(db: AsyncSession, user_id: int) -> str:
    """签发第二因子挂起令牌并落库记录（支持单次消费与尝试上限）。"""
    token = sign_pending_token(user_id)
    now = utc_now_naive()
    await repo.purge_expired_pending_tokens(db, now)
    await repo.add_pending_token(
        db,
        PendingSecondFactor(
            user_id=user_id,
            token_hash=sha256_hex(token),
            attempts=0,
            used=False,
            expires_at=now + timedelta(seconds=PENDING_TOKEN_TTL),
            created_at=now,
        ),
    )
    await db.commit()
    return token


def parse_pending_token(token: str) -> int | None:
    payload = verify_payload(token, _pending_secret())
    if payload is None or payload.get("scope") != "totp":
        return None
    uid = payload.get("uid")
    if not isinstance(uid, int):
        return None
    return uid


async def _claim_pending_token_attempt(
    db: AsyncSession, token: str
) -> tuple[PendingSecondFactor, User]:
    """校验挂起令牌并原子占用 1 次尝试额度。"""
    user_id = parse_pending_token(token)
    if user_id is None:
        raise BizError(ErrorCode.UNAUTHENTICATED, "第二因子令牌无效或已过期")

    row = await repo.get_pending_token_by_hash(db, sha256_hex(token))
    now = utc_now_naive()
    if (
        row is None
        or row.user_id != user_id
        or row.used
        or row.expires_at <= now
        or row.attempts >= MAX_PENDING_TOKEN_ATTEMPTS
    ):
        raise BizError(ErrorCode.UNAUTHENTICATED, "第二因子令牌无效或已过期")

    claimed = await repo.increment_pending_attempts(
        db, row.id, max_attempts=MAX_PENDING_TOKEN_ATTEMPTS, now=now
    )
    await db.commit()
    if not claimed:
        raise BizError(ErrorCode.UNAUTHENTICATED, "第二因子令牌无效或已过期")

    user = await repo.get_user(db, user_id)
    if user is None:
        raise BizError(ErrorCode.UNAUTHENTICATED)
    return row, user


async def verify_pending_totp(db: AsyncSession, token: str, code: str) -> User:
    """用挂起令牌完成 TOTP 登录，成功后原子标记该令牌已消费。"""
    row, user = await _claim_pending_token_attempt(db, token)
    await verify_totp_login(db, user, code)
    if not await repo.mark_pending_token_used(db, row.id):
        raise BizError(ErrorCode.UNAUTHENTICATED, "第二因子令牌无效或已过期")
    await db.commit()
    return user


async def verify_pending_recovery(db: AsyncSession, token: str, code: str) -> User:
    """用挂起令牌完成恢复码登录，成功后原子标记该令牌已消费。"""
    row, user = await _claim_pending_token_attempt(db, token)
    await consume_recovery_code(db, user, code)
    if not await repo.mark_pending_token_used(db, row.id):
        raise BizError(ErrorCode.UNAUTHENTICATED, "第二因子令牌无效或已过期")
    await db.commit()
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


async def delete_passkey(
    db: AsyncSession,
    user: User,
    credential_id: str,
    *,
    password: str | None = None,
    totp_code: str | None = None,
) -> None:
    """删除一枚 Passkey（需 Step-Up）。

    仅剩一枚时拒绝：Passkey 是**必需**的登录方式（见附录 A D50），
    删光就只剩密码一条腿，与初始化时的硬要求矛盾。
    """
    await require_step_up(db, user, password=password, totp_code=totp_code)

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
