"""Passkey 基础设施装配。

把 ``fastapi-passkeys`` 的两处扩展点接到本项目自己的实现上：

1. ``CredentialRepository`` 协议 → :class:`SqlCredentialRepository`，落到
   ``passkey_credentials`` 表（不使用该库自带的 SQLAlchemy 适配器，因为我们的
   表结构由规划书 5.1 定义，且需要额外保存 WebAuthn 元数据）；
2. ``ChallengeStore`` → ``StatelessChallengeStore``（HMAC 签名，无服务端状态）。

为什么必须用无状态挑战存储：``manager.sh`` 以 ``--workers 2`` 启动，默认的
``InMemoryChallengeStore`` 是进程内的，worker A 签发的挑战在 worker B 上会
``ChallengeNotFound``，表现为登录随机失败。
"""

from __future__ import annotations

from datetime import timedelta
from typing import Any

from fastapi_passkeys import (
    AuthenticationService,
    NullAuditSink,
    PasskeyConfig,
    PasskeyUser,
    PyWebAuthnEngine,
    RegistrationService,
    SystemClock,
)
from fastapi_passkeys.contrib.stateless import StatelessChallengeStore
from fastapi_passkeys.domain.enums import SignCountPolicy, Transport, UserVerification
from fastapi_passkeys.domain.models import Credential
from sqlalchemy import select
from sqlalchemy.ext.asyncio import AsyncSession

from app.core.config import settings
from app.core.security import derive_subkey
from app.core.utils import to_db_utc, utc_now_naive
from app.modules.auth.models import PasskeyCredential, User

# 挑战有效期：规划书未规定，取 5 分钟（库默认值）。无状态存储下挑战在过期前
# 理论上可重放，故保持较短；重放会被 sign_count 单调性检查或凭据去重检查拦下。
CHALLENGE_TTL_SECONDS = 300

# 签名计数器策略：严格拒绝未推进的计数器（0/0 视为认证器不实现计数器，放行）。
# 这是该库的安全默认值。若将来遇到同步型 Passkey（多设备共享凭据）导致计数器
# 回退而被误判为克隆，可改为 SignCountPolicy.FLAG_DISABLE 或放宽此处。
SIGN_COUNT_POLICY = SignCountPolicy.STRICT_REJECT


def _as_user_id(value: str | int) -> int | None:
    """把协议里的字符串 user_id 转成本项目的 BIGINT 主键。

    转换失败返回 ``None``（例如跨用户越权调用传入了非法 id），
    由调用方按「无操作」处理，而不是抛异常。
    """
    try:
        return int(value)
    except (TypeError, ValueError):
        return None


def _encode_transports(transports: tuple[Transport, ...]) -> str | None:
    if not transports:
        return None
    return ",".join(str(t.value if isinstance(t, Transport) else t) for t in transports)


def _decode_transports(raw: str | None) -> tuple[Transport, ...]:
    if not raw:
        return ()
    decoded: list[Transport] = []
    for part in raw.split(","):
        part = part.strip()
        if not part:
            continue
        try:
            decoded.append(Transport(part))
        except ValueError:
            # 未知 transport 不影响校验，忽略即可
            continue
    return tuple(decoded)


def _to_domain(row: PasskeyCredential) -> Credential:
    return Credential(
        credential_id=row.credential_id,
        user_id=str(row.user_id),
        public_key=row.public_key,
        sign_count=row.sign_count,
        transports=_decode_transports(row.transports),
        aaguid=row.aaguid,
        backup_eligible=row.backup_eligible,
        backup_state=row.backup_state,
        device_name=row.name or "",
        is_discoverable=row.is_discoverable,
        attestation_fmt=row.attestation_fmt,
        created_at=row.created_at,
        last_used_at=row.last_used_at,
    )


class SqlCredentialRepository:
    """``CredentialRepository`` 协议的 MySQL 实现。"""

    def __init__(self, db: AsyncSession) -> None:
        self._db = db

    async def _fetch(self, credential_id: bytes) -> PasskeyCredential | None:
        result = await self._db.execute(
            select(PasskeyCredential).where(PasskeyCredential.credential_id == credential_id)
        )
        return result.scalar_one_or_none()

    async def add(self, credential: Credential) -> None:
        user_id = _as_user_id(credential.user_id)
        if user_id is None:
            raise ValueError(f"非法的 user_id: {credential.user_id!r}")
        row = PasskeyCredential(
            user_id=user_id,
            credential_id=credential.credential_id,
            public_key=credential.public_key,
            sign_count=credential.sign_count,
            transports=_encode_transports(credential.transports),
            name=credential.device_name or "",
            aaguid=credential.aaguid,
            backup_eligible=credential.backup_eligible,
            backup_state=credential.backup_state,
            is_discoverable=credential.is_discoverable,
            attestation_fmt=credential.attestation_fmt,
            created_at=(
                to_db_utc(credential.created_at) if credential.created_at else utc_now_naive()
            ),
            last_used_at=to_db_utc(credential.last_used_at) if credential.last_used_at else None,
        )
        self._db.add(row)
        await self._db.flush()

    async def get_by_credential_id(self, credential_id: bytes) -> Credential | None:
        row = await self._fetch(credential_id)
        return _to_domain(row) if row is not None else None

    async def list_by_user(self, user_id: str) -> list[Credential]:
        uid = _as_user_id(user_id)
        if uid is None:
            return []
        result = await self._db.execute(
            select(PasskeyCredential)
            .where(PasskeyCredential.user_id == uid)
            .order_by(PasskeyCredential.id)
        )
        return [_to_domain(row) for row in result.scalars().all()]

    async def update_usage(
        self, credential_id: bytes, *, sign_count: int, last_used_at: Any
    ) -> None:
        row = await self._fetch(credential_id)
        if row is None:
            return
        row.sign_count = sign_count
        row.last_used_at = to_db_utc(last_used_at)
        await self._db.flush()

    async def rename(self, credential_id: bytes, user_id: str, name: str) -> None:
        row = await self._fetch(credential_id)
        uid = _as_user_id(user_id)
        # 跨用户操作必须是空操作，不能误改他人凭据
        if row is None or uid is None or row.user_id != uid:
            return
        row.name = name
        await self._db.flush()

    async def delete(self, credential_id: bytes, user_id: str) -> None:
        row = await self._fetch(credential_id)
        uid = _as_user_id(user_id)
        if row is None or uid is None or row.user_id != uid:
            return
        await self._db.delete(row)
        await self._db.flush()


def build_passkey_config() -> PasskeyConfig:
    """由项目配置构造依赖方策略，避免再引入一套 PASSKEYS_* 环境变量。"""
    return PasskeyConfig(
        rp_id=settings.RP_ID,
        rp_name=settings.RP_NAME,
        expected_origins=[settings.RP_ORIGIN],
        user_verification=UserVerification.PREFERRED,
        sign_count_policy=SIGN_COUNT_POLICY,
        challenge_ttl=timedelta(seconds=CHALLENGE_TTL_SECONDS),
    )


def build_challenge_store() -> StatelessChallengeStore:
    return StatelessChallengeStore(derive_subkey(settings.SECRET_KEY, "passkey-challenge"))


def build_passkey_services(
    db: AsyncSession,
) -> tuple[RegistrationService, AuthenticationService]:
    """构造注册与认证服务（Layer B）。

    不使用 ``Passkeys`` 门面：它自带的 router 返回自己的响应模型，
    与规划书 3.1 的统一响应格式冲突。
    """
    config = build_passkey_config()
    credentials = SqlCredentialRepository(db)
    challenges = build_challenge_store()
    engine = PyWebAuthnEngine()
    clock = SystemClock()
    audit = NullAuditSink()
    registration = RegistrationService(
        config=config,
        credentials=credentials,
        challenges=challenges,
        engine=engine,
        clock=clock,
        audit=audit,
    )
    authentication = AuthenticationService(
        config=config,
        credentials=credentials,
        challenges=challenges,
        engine=engine,
        clock=clock,
        audit=audit,
    )
    return registration, authentication


def passkey_user(user: User) -> PasskeyUser:
    """把账号映射为 WebAuthn 主体。``id`` 会成为 user handle。"""
    return PasskeyUser(id=str(user.id), name=user.username, display_name=user.display_name)
