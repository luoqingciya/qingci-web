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

from datetime import datetime, timedelta

from fastapi_passkeys import (
    AuthenticationService,
    CredentialAlreadyExists,
    NullAuditSink,
    PasskeyConfig,
    PasskeyUser,
    PyWebAuthnEngine,
    RegistrationService,
    SystemClock,
)
from fastapi_passkeys.contrib.stateless import StatelessChallengeStore
from fastapi_passkeys.domain.enums import SignCountPolicy, Transport, UserVerification
from fastapi_passkeys.domain.models import (
    AuthenticationChallenge,
    Credential,
    RegistrationChallenge,
)
from sqlalchemy import delete, select, update
from sqlalchemy.exc import IntegrityError
from sqlalchemy.ext.asyncio import AsyncSession

from app.core.config import settings
from app.core.database import affected_rows
from app.core.security import derive_subkey, sha256_hex
from app.core.utils import to_db_utc, utc_now_naive
from app.modules.auth.models import PasskeyChallenge, PasskeyCredential, User

# 挑战有效期：规划书未规定，取 5 分钟（库默认值）。
CHALLENGE_TTL_SECONDS = 300

# 签名计数器策略：严格拒绝未推进的计数器（0/0 视为认证器不实现计数器，放行）。
# 这是该库的安全默认值。若将来遇到同步型 Passkey（多设备共享凭据）导致计数器
# 回退而被误判为克隆，可改为 SignCountPolicy.FLAG_DISABLE 或放宽此处。
SIGN_COUNT_POLICY = SignCountPolicy.STRICT_REJECT

# 用户验证强度：**必须**验 PIN / 生物识别。
#
# 取 PREFERRED 时，认证器可以「不验证用户」就完成断言；而本项目让 Passkey
# 跳过 TOTP（附录 A D50）的前提正是「Passkey 本身包含设备持有 + 用户验证」
# 两道。降级成 PREFERRED 会让这个前提失效——只要拿到设备，无需解锁即可登录。
USER_VERIFICATION = UserVerification.REQUIRED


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
        try:
            await self._db.flush()
        except IntegrityError as exc:
            raise CredentialAlreadyExists() from exc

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
        self,
        credential_id: bytes,
        *,
        sign_count: int,
        last_used_at: datetime,
        backup_state: bool | None = None,
    ) -> None:
        row = await self._fetch(credential_id)
        if row is None:
            return
        row.sign_count = sign_count
        row.last_used_at = to_db_utc(last_used_at)
        if backup_state is not None:
            row.backup_state = backup_state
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


def _read_runtime_tls_overrides() -> dict[str, str]:
    """安全读取 CERT_DIR/.runtime.env（不存在或不可读时返回空字典）。"""
    path = settings.cert_path / ".runtime.env"
    if not path.is_file():
        return {}
    out: dict[str, str] = {}
    try:
        for raw in path.read_text(encoding="utf-8").splitlines():
            line = raw.strip()
            if not line or line.startswith("#") or "=" not in line:
                continue
            k, v = line.split("=", 1)
            key = k.strip()
            if key in {"SITE_DOMAIN", "FORCE_HTTPS"}:
                out[key] = v.strip().strip('"').strip("'")
    except OSError:
        return {}
    return out


def build_passkey_config() -> PasskeyConfig:
    """由项目配置构造依赖方策略，并兼容 All-in-One 热切 HTTPS（零重启适配）。"""
    overrides = _read_runtime_tls_overrides()
    origins: list[str] = [settings.RP_ORIGIN]
    rp_id = settings.RP_ID

    runtime_domain = overrides.get("SITE_DOMAIN", "").strip()
    if runtime_domain:
        https_origin = f"https://{runtime_domain}"
        if https_origin not in origins:
            origins.append(https_origin)
        if overrides.get("FORCE_HTTPS", "false").lower() != "true":
            http_origin = f"http://{runtime_domain}"
            if http_origin not in origins:
                origins.append(http_origin)
        host_only = runtime_domain.split(":", 1)[0]
        if rp_id == "localhost" and host_only and host_only != "localhost":
            rp_id = host_only

    return PasskeyConfig(
        rp_id=rp_id,
        rp_name=settings.RP_NAME,
        expected_origins=origins,
        user_verification=USER_VERIFICATION,
        sign_count_policy=SIGN_COUNT_POLICY,
        challenge_ttl=timedelta(seconds=CHALLENGE_TTL_SECONDS),
    )


def build_challenge_store() -> StatelessChallengeStore:
    return StatelessChallengeStore(derive_subkey(settings.SECRET_KEY, "passkey-challenge"))


class SqlChallengeStore:
    """签名令牌 + 数据库一次性消费。

    ``put`` 先让 ``StatelessChallengeStore`` 签发令牌（保证完整性与过期），
    再落一行摘要；``consume`` 在验签成功之后用**条件 UPDATE** 原子置 ``used``，
    ``affected_rows == 0`` 即视为重放。

    为什么不能只用无状态存储：那个去重集合在进程内存里，``--workers 2`` 时
    第二个进程根本没有记录，截获的断言可以在另一个 worker 上重放；
    容器重启后集合也会清空。
    """

    def __init__(self, db: AsyncSession, tokens: StatelessChallengeStore) -> None:
        self._db = db
        self._tokens = tokens

    async def put(self, challenge: RegistrationChallenge | AuthenticationChallenge) -> str:
        handle = await self._tokens.put(challenge)
        # 顺手清掉过期行：表里只保留「还在有效窗口内」的挑战，规模天然很小
        await self._db.execute(
            delete(PasskeyChallenge).where(PasskeyChallenge.expires_at < utc_now_naive())
        )
        self._db.add(
            PasskeyChallenge(
                challenge_hash=sha256_hex(handle),
                expires_at=to_db_utc(challenge.expires_at),
                used=False,
                created_at=utc_now_naive(),
            )
        )
        await self._db.flush()
        return handle

    async def consume(self, handle: str) -> RegistrationChallenge | AuthenticationChallenge | None:
        challenge = await self._tokens.consume(handle)
        if challenge is None:
            # 验签失败 / 已过期 / 本进程已消费——不必再查库
            return None
        result = await self._db.execute(
            update(PasskeyChallenge)
            .where(
                PasskeyChallenge.challenge_hash == sha256_hex(handle),
                PasskeyChallenge.used.is_(False),
                PasskeyChallenge.expires_at > utc_now_naive(),
            )
            .values(used=True)
        )
        if affected_rows(result) == 0:
            return None
        return challenge


async def mark_challenge_used(db: AsyncSession, handle: str) -> None:
    """在主事务回滚后仍把已消费的挑战句柄置为已用，防止失败重试重放。"""
    if not handle:
        return
    await db.execute(
        update(PasskeyChallenge)
        .where(PasskeyChallenge.challenge_hash == sha256_hex(handle))
        .values(used=True)
    )


def build_passkey_services(
    db: AsyncSession,
) -> tuple[RegistrationService, AuthenticationService]:
    """构造注册与认证服务（Layer B）。

    不使用 ``Passkeys`` 门面：它自带的 router 返回自己的响应模型，
    与规划书 3.1 的统一响应格式冲突。
    """
    config = build_passkey_config()
    credentials = SqlCredentialRepository(db)
    challenges = SqlChallengeStore(db, build_challenge_store())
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
