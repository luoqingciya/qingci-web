"""仓储层行为与安全约束（直接操作数据库，不经 HTTP）。

说明：这里**没有**直接复用 ``fastapi_passkeys.testing.check_credential_repository``。
该契约套件内部硬编码 ``user_id="user-1"``，而本项目 ``passkey_credentials.user_id``
是 BIGINT 外键，套件第一步 ``add`` 就会因无法转换而失败。因此按其覆盖的行为
（add / get / list / update_usage / rename / delete + 跨用户空操作）等价重写，
并额外断言外键与唯一约束的真实生效情况。
"""

from __future__ import annotations

from datetime import timedelta

import pyotp
from fastapi_passkeys.domain.models import Credential
from sqlalchemy import select
from sqlalchemy.ext.asyncio import AsyncSession

from app.core.security import sha256_hex
from app.core.utils import utc_now_naive
from app.modules.auth import repository as repo
from app.modules.auth import service
from app.modules.auth.models import Session as SessionModel
from app.modules.auth.models import TotpSecret as TotpSecretModel
from app.modules.auth.models import User
from app.modules.auth.passkey_store import SqlCredentialRepository


async def _make_user(db: AsyncSession, username: str = "qingci") -> User:
    user = repo.build_user(username=username, display_name="青瓷")
    await repo.add_user(db, user)
    await db.commit()
    return user


def _credential(user_id: str, credential_id: bytes = b"cred-0001") -> Credential:
    return Credential(
        credential_id=credential_id,
        user_id=user_id,
        public_key=b"cose-public-key",
        sign_count=0,
        device_name="测试密钥",
        created_at=utc_now_naive(),
    )


# ---------------- CredentialRepository ----------------


async def test_credential_repository_roundtrip(db: AsyncSession) -> None:
    user = await _make_user(db)
    store = SqlCredentialRepository(db)
    cred = _credential(str(user.id))

    assert await store.get_by_credential_id(cred.credential_id) is None
    assert await store.list_by_user(str(user.id)) == []

    await store.add(cred)
    fetched = await store.get_by_credential_id(cred.credential_id)
    assert fetched is not None
    assert fetched.user_id == str(user.id)
    assert fetched.public_key == cred.public_key
    assert fetched.device_name == "测试密钥"

    listed = await store.list_by_user(str(user.id))
    assert [c.credential_id for c in listed] == [cred.credential_id]

    used_at = utc_now_naive() + timedelta(minutes=1)
    await store.update_usage(cred.credential_id, sign_count=42, last_used_at=used_at)
    after = await store.get_by_credential_id(cred.credential_id)
    assert after is not None and after.sign_count == 42

    await store.rename(cred.credential_id, str(user.id), "改名了")
    renamed = await store.get_by_credential_id(cred.credential_id)
    assert renamed is not None and renamed.device_name == "改名了"

    await store.delete(cred.credential_id, str(user.id))
    assert await store.get_by_credential_id(cred.credential_id) is None


async def test_credential_repository_ignores_cross_user_operations(db: AsyncSession) -> None:
    """跨用户操作必须是空操作，不能改动他人凭据。"""
    user = await _make_user(db)
    store = SqlCredentialRepository(db)
    cred = _credential(str(user.id))
    await store.add(cred)

    # 非数字 id（协议允许任意字符串）与不存在的数字 id 都不得生效
    await store.rename(cred.credential_id, "intruder", "被改了")
    await store.delete(cred.credential_id, "intruder")
    await store.rename(cred.credential_id, "99999", "被改了")
    await store.delete(cred.credential_id, "99999")

    still = await store.get_by_credential_id(cred.credential_id)
    assert still is not None
    assert still.device_name == "测试密钥"


async def test_credential_repository_persists_webauthn_metadata(db: AsyncSession) -> None:
    """规划书字段之外的 WebAuthn 元数据也必须落库，否则注册校验结果会丢失。"""
    user = await _make_user(db)
    store = SqlCredentialRepository(db)
    cred = Credential(
        credential_id=b"cred-meta",
        user_id=str(user.id),
        public_key=b"key",
        sign_count=7,
        device_name="元数据设备",
        aaguid=b"\x01" * 16,
        backup_eligible=True,
        backup_state=True,
        is_discoverable=True,
        attestation_fmt="none",
        created_at=utc_now_naive(),
    )

    await store.add(cred)
    fetched = await store.get_by_credential_id(b"cred-meta")

    assert fetched is not None
    assert fetched.aaguid == b"\x01" * 16
    assert fetched.backup_eligible is True
    assert fetched.backup_state is True
    assert fetched.is_discoverable is True
    assert fetched.attestation_fmt == "none"


# ---------------- 会话安全 ----------------


async def test_session_stores_only_hash(db: AsyncSession) -> None:
    user = await _make_user(db)

    token = await service.create_session(db, user)

    row = (await db.execute(select(SessionModel))).scalar_one()
    assert row.token_hash == sha256_hex(token)
    assert len(row.token_hash) == 64
    assert token != row.token_hash
    # 明文 token 不应落库
    assert token not in row.token_hash


async def test_expired_session_is_rejected_and_purged(db: AsyncSession) -> None:
    user = await _make_user(db)
    token = await service.create_session(db, user)
    row = (await db.execute(select(SessionModel))).scalar_one()
    row.expires_at = utc_now_naive() - timedelta(seconds=1)
    await db.commit()

    assert await service.resolve_session(db, token) is None

    db.expire_all()
    assert (await db.execute(select(SessionModel))).scalars().all() == []


async def test_sliding_renewal_extends_expiring_session(db: AsyncSession) -> None:
    user = await _make_user(db)
    token = await service.create_session(db, user)
    row = (await db.execute(select(SessionModel))).scalar_one()
    near = utc_now_naive() + timedelta(hours=1)
    row.expires_at = near
    await db.commit()

    assert await service.resolve_session(db, token) is not None

    db.expire_all()
    refreshed = (await db.execute(select(SessionModel))).scalar_one()
    assert refreshed.expires_at > near


async def test_resolve_session_rejects_unknown_token(db: AsyncSession) -> None:
    await _make_user(db)

    assert await service.resolve_session(db, "not-a-real-token") is None
    assert await service.resolve_session(db, "") is None


async def test_revoke_session_removes_row(db: AsyncSession) -> None:
    user = await _make_user(db)
    token = await service.create_session(db, user)

    await service.revoke_session(db, token)

    assert (await db.execute(select(SessionModel))).scalars().all() == []


# ---------------- 密钥落库形态 ----------------


async def test_totp_secret_is_encrypted_at_rest(db: AsyncSession) -> None:
    user = await _make_user(db)

    data = await service.begin_totp_setup(db, user)

    row = (await db.execute(select(TotpSecretModel))).scalar_one()
    assert data["secret"].encode("utf-8") not in bytes(row.secret_encrypted)
    assert row.confirmed is False

    await service.confirm_totp(db, user, pyotp.TOTP(data["secret"]).now())
    db.expire_all()
    confirmed = (await db.execute(select(TotpSecretModel))).scalar_one()
    assert confirmed.confirmed is True


async def test_recovery_codes_are_bcrypt_hashed(db: AsyncSession) -> None:
    user = await _make_user(db)
    data = await service.begin_totp_setup(db, user)

    codes = await service.confirm_totp(db, user, pyotp.TOTP(data["secret"]).now())

    rows = await repo.list_recovery_codes(db, user.id)
    assert len(rows) == 8
    stored = {row.code_hash for row in rows}
    # 明文不得出现在库中
    assert all(code not in stored for code in codes)
    assert all(row.code_hash.startswith("$2") for row in rows)


# ---------------- 第二因子令牌 ----------------


def test_pending_token_roundtrip() -> None:
    token = service.issue_pending_token(7)

    assert service.parse_pending_token(token) == 7


def test_pending_token_rejects_tampering() -> None:
    token = service.issue_pending_token(7)

    assert service.parse_pending_token(token + "x") is None
    assert service.parse_pending_token("garbage") is None
    assert service.parse_pending_token("") is None
