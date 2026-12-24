"""TOTP 绑定、第二因子校验与恢复码（规划书 6.1 / 6.2）。"""

from __future__ import annotations

import re

import pyotp
import pytest
from cryptography.fernet import Fernet
from fastapi.testclient import TestClient
from sqlalchemy.ext.asyncio import AsyncSession

from app.modules.auth.password import LOCK_AFTER_FAILURES
from tests.auth_helpers import (
    TEST_PASSWORD,
    bind_totp,
    login_with_passkey,
    login_with_password,
    pending_token_via_password,
    prepare_account,
    register_passkey,
    setup_account,
)

RECOVERY_CODE_PATTERN = re.compile(r"^[A-Z2-9]{4}-[A-Z2-9]{4}$")


def test_totp_setup_returns_otpauth_uri(client: TestClient) -> None:
    setup_account(client)

    body = client.post("/api/auth/totp/setup").json()

    assert body["code"] == 0
    data = body["data"]
    assert data["issuer"] == "qingci-web"
    assert data["otpauth_uri"].startswith("otpauth://totp/")
    assert f"secret={data['secret']}" in data["otpauth_uri"]


def test_totp_setup_does_not_require_second_factor_until_confirmed(
    client: TestClient,
) -> None:
    """仅生成未确认的 secret，不应影响登录。"""
    setup_account(client)
    authenticator = register_passkey(client)
    assert client.post("/api/auth/totp/setup").json()["code"] == 0
    client.post("/api/auth/logout")

    body = login_with_passkey(client, authenticator)

    assert body["data"]["status"] == "authenticated"


def test_totp_confirm_rejects_wrong_code(client: TestClient) -> None:
    setup_account(client)
    client.post("/api/auth/totp/setup")

    response = client.post("/api/auth/totp/confirm", json={"code": "000000"})

    assert response.status_code == 401
    assert response.json()["code"] == 20002


def test_totp_confirm_returns_eight_recovery_codes(client: TestClient) -> None:
    setup_account(client)

    _secret, codes = bind_totp(client)

    assert len(codes) == 8
    assert len(set(codes)) == 8
    assert all(RECOVERY_CODE_PATTERN.match(code) for code in codes)
    # 恢复码不应包含易混淆字符
    assert not any(ch in "IO01" for code in codes for ch in code.replace("-", ""))


def test_passkey_login_skips_totp_even_when_bound(client: TestClient) -> None:
    """Passkey 是完整的一条登录路径，不再追加 TOTP（附录 A D50）。

    这条**刻意固化**了「Passkey 免二次因子」这个取舍：Passkey 本身已经包含
    「设备持有 + 生物识别/PIN」两道，再叠一层动态码只是让每次登录多一步。
    如果哪天要改回强制二次因子，这里会失败，提醒去更新 D50 的说明。
    """
    authenticator, _secret, _codes = prepare_account(client)
    client.post("/api/auth/logout")

    body = login_with_passkey(client, authenticator)

    assert body["code"] == 0
    assert body["data"]["status"] == "authenticated"
    assert "pending_token" not in body["data"]
    # 会话已签发，可以直接访问后台
    assert client.get("/api/auth/me").status_code == 200


def test_password_login_requires_totp_when_bound(client: TestClient) -> None:
    """TOTP 的强制点从「Passkey 之后」搬到了「密码之后」。"""
    prepare_account(client)
    client.post("/api/auth/logout")

    body = login_with_password(client)

    assert body["code"] == 0
    assert body["data"]["status"] == "totp_required"
    assert body["data"]["methods"] == ["totp", "recovery_code"]
    assert body["data"]["pending_token"]
    # 关键：此时不应签发会话
    assert client.get("/api/auth/me").status_code == 401


def test_password_login_without_totp_issues_session_directly(client: TestClient) -> None:
    """TOTP 是可选步骤——没绑的账号只用密码就能登录。

    否则「初始化时跳过了 TOTP」的用户将永远无法用密码登录。
    """
    setup_account(client)
    register_passkey(client)
    client.post("/api/auth/logout")

    body = login_with_password(client)

    assert body["code"] == 0
    assert body["data"]["status"] == "authenticated"
    assert client.get("/api/auth/me").status_code == 200


def test_totp_verify_completes_login(client: TestClient) -> None:
    _authenticator, secret, _codes = prepare_account(client)
    client.post("/api/auth/logout")
    pending = pending_token_via_password(client)

    body = client.post(
        "/api/auth/totp/verify",
        json={"pending_token": pending, "code": pyotp.TOTP(secret).now()},
    ).json()

    assert body["code"] == 0
    assert body["data"]["status"] == "authenticated"
    assert client.get("/api/auth/me").json()["data"]["totp_enabled"] is True


def test_rebind_after_restore_with_different_key(
    client: TestClient, monkeypatch: pytest.MonkeyPatch
) -> None:
    from app.core.config import settings

    _, secret, codes = prepare_account(client)
    client.post("/api/auth/logout")
    monkeypatch.setattr(settings, "FERNET_KEY", Fernet.generate_key().decode())
    pending = pending_token_via_password(client)
    failed = client.post(
        "/api/auth/totp/verify",
        json={"pending_token": pending, "code": pyotp.TOTP(secret).now()},
    ).json()
    assert failed["code"] != 0 and "恢复码" in failed["message"]
    assert client.get("/api/auth/me").status_code == 401
    recovered = client.post(
        "/api/auth/recovery/verify", json={"pending_token": pending, "code": codes[0]}
    ).json()
    assert recovered["code"] == 0
    assert (
        client.post("/api/auth/totp/disable", json={"password": TEST_PASSWORD}).json()["code"] == 0
    )
    new_secret, new_codes = bind_totp(client)
    assert set(codes).isdisjoint(new_codes)
    client.post("/api/auth/logout")
    pending = pending_token_via_password(client)
    assert (
        client.post(
            "/api/auth/totp/verify",
            json={"pending_token": pending, "code": pyotp.TOTP(new_secret).now()},
        ).json()["code"]
        == 0
    )


def test_totp_verify_rejects_wrong_code(client: TestClient) -> None:
    _authenticator, _secret, _codes = prepare_account(client)
    client.post("/api/auth/logout")
    pending = pending_token_via_password(client)

    response = client.post(
        "/api/auth/totp/verify", json={"pending_token": pending, "code": "000000"}
    )

    assert response.status_code == 401
    assert response.json()["code"] == 20002


def test_totp_verify_rejects_tampered_pending_token(client: TestClient) -> None:
    _authenticator, secret, _codes = prepare_account(client)
    client.post("/api/auth/logout")
    pending = pending_token_via_password(client)

    response = client.post(
        "/api/auth/totp/verify",
        json={"pending_token": pending[:-2] + "xx", "code": pyotp.TOTP(secret).now()},
    )

    assert response.status_code == 401
    assert response.json()["code"] == 20000


def test_recovery_code_completes_login_and_is_consumed(client: TestClient) -> None:
    _authenticator, _secret, codes = prepare_account(client)
    client.post("/api/auth/logout")
    pending = pending_token_via_password(client)

    body = client.post(
        "/api/auth/recovery/verify", json={"pending_token": pending, "code": codes[0]}
    ).json()

    assert body["code"] == 0
    assert body["data"]["status"] == "authenticated"
    assert body["data"]["recovery_codes_remaining"] == 7


def test_recovery_code_cannot_be_reused(client: TestClient) -> None:
    _authenticator, _secret, codes = prepare_account(client)
    client.post("/api/auth/logout")
    pending = pending_token_via_password(client)
    client.post("/api/auth/recovery/verify", json={"pending_token": pending, "code": codes[0]})
    client.post("/api/auth/logout")

    pending2 = pending_token_via_password(client)
    response = client.post(
        "/api/auth/recovery/verify", json={"pending_token": pending2, "code": codes[0]}
    )

    assert response.status_code == 401
    assert response.json()["code"] == 20003


def test_recovery_code_accepts_lowercase_input(client: TestClient) -> None:
    _authenticator, _secret, codes = prepare_account(client)
    client.post("/api/auth/logout")
    pending = pending_token_via_password(client)

    body = client.post(
        "/api/auth/recovery/verify",
        json={"pending_token": pending, "code": codes[1].lower()},
    ).json()

    assert body["code"] == 0


def test_regenerate_invalidates_old_codes(client: TestClient) -> None:
    _authenticator, _secret, old_codes = prepare_account(client)

    regenerated = client.post(
        "/api/auth/recovery/regenerate", json={"password": TEST_PASSWORD}
    ).json()["data"]["recovery_codes"]
    assert len(regenerated) == 8
    assert set(regenerated).isdisjoint(old_codes)

    client.post("/api/auth/logout")
    pending = pending_token_via_password(client)
    response = client.post(
        "/api/auth/recovery/verify", json={"pending_token": pending, "code": old_codes[0]}
    )

    assert response.status_code == 401
    assert response.json()["code"] == 20003


def test_regenerate_requires_totp_bound(client: TestClient) -> None:
    """过了 Step-Up 之后才轮到「没绑 TOTP 就别要恢复码」。"""
    setup_account(client)

    response = client.post("/api/auth/recovery/regenerate", json={"password": TEST_PASSWORD})

    assert response.status_code == 401
    assert response.json()["code"] == 20002


def test_disable_totp_removes_second_factor(client: TestClient) -> None:
    authenticator, _secret, _codes = prepare_account(client)

    assert (
        client.post("/api/auth/totp/disable", json={"password": TEST_PASSWORD}).json()["code"] == 0
    )
    assert client.get("/api/auth/me").json()["data"]["totp_enabled"] is False
    assert client.get("/api/auth/me").json()["data"]["recovery_codes_remaining"] == 0

    client.post("/api/auth/logout")
    body = login_with_passkey(client, authenticator)

    assert body["data"]["status"] == "authenticated"


# ---------------- 加固：覆盖绑定 / 重放 / 爆破计数 ----------------


def test_totp_setup_rejects_when_already_bound(client: TestClient) -> None:
    """已生效的 2FA 不能被一次 ``/totp/setup`` 静默关掉。

    早期实现会直接 upsert 覆盖并把 ``confirmed`` 置回 False——被盗用的会话
    只要调一次这个接口就能把 2FA 关掉，等于第二因子形同虚设。
    """
    prepare_account(client)

    response = client.post("/api/auth/totp/setup")

    assert response.status_code == 401
    assert response.json()["code"] == 20002
    # 2FA 仍然生效
    assert client.get("/api/auth/me").json()["data"]["totp_enabled"] is True


def test_totp_verify_rejects_replayed_code(client: TestClient) -> None:
    """同一时间片的验证码只能用一次（``valid_window=1`` 有 90 秒有效窗）。"""
    _authenticator, secret, _codes = prepare_account(client)
    client.post("/api/auth/logout")
    code = pyotp.TOTP(secret).now()

    first = client.post(
        "/api/auth/totp/verify",
        json={"pending_token": pending_token_via_password(client), "code": code},
    ).json()
    assert first["code"] == 0

    client.post("/api/auth/logout")
    second = client.post(
        "/api/auth/totp/verify",
        json={"pending_token": pending_token_via_password(client), "code": code},
    )

    assert second.status_code == 401
    assert second.json()["code"] == 20002
    assert "已被使用" in second.json()["message"]


def test_totp_failures_count_toward_lockout(client: TestClient) -> None:
    """6 位码可爆破，必须与密码共用同一套失败计数与锁定。"""
    _authenticator, _secret, _codes = prepare_account(client)
    client.post("/api/auth/logout")
    pending = pending_token_via_password(client)

    for _ in range(LOCK_AFTER_FAILURES):
        client.post("/api/auth/totp/verify", json={"pending_token": pending, "code": "000000"})

    # 达到阈值后，正确的密码登录也应被锁定挡下
    body = login_with_password(client)

    assert body["code"] == 20009  # LOGIN_LOCKED


def test_pending_token_cannot_be_replayed_after_success(client: TestClient) -> None:
    """同一个 pending_token 消费一次后立即失效，不得再次签发会话。"""
    _authenticator, secret, _codes = prepare_account(client)
    client.post("/api/auth/logout")
    pending = pending_token_via_password(client)

    first = client.post(
        "/api/auth/totp/verify",
        json={"pending_token": pending, "code": pyotp.TOTP(secret).now()},
    )
    assert first.status_code == 200
    client.post("/api/auth/logout")

    replay = client.post(
        "/api/auth/totp/verify",
        json={"pending_token": pending, "code": pyotp.TOTP(secret).now()},
    )
    assert replay.status_code == 401
    assert replay.json()["code"] == 20000


async def test_pending_token_invalidated_after_five_failures(
    client: TestClient, db: AsyncSession
) -> None:
    """单个 pending_token 最多尝试 5 次，第 6 次起即使已解锁也不得再使用。"""
    from sqlalchemy import select

    from app.modules.auth import repository as repo
    from app.modules.auth.models import User

    _authenticator, secret, _codes = prepare_account(client)
    client.post("/api/auth/logout")
    pending = pending_token_via_password(client)

    for _ in range(5):
        client.post("/api/auth/totp/verify", json={"pending_token": pending, "code": "000000"})

    # 即使运维解锁账号，超限的 pending_token 仍必须作废
    user = (await db.execute(select(User).order_by(User.id).limit(1))).scalar_one()
    await repo.reset_login_failures(db, user)
    await db.commit()

    sixth = client.post(
        "/api/auth/totp/verify",
        json={"pending_token": pending, "code": pyotp.TOTP(secret).now()},
    )
    assert sixth.status_code == 401
    assert sixth.json()["code"] == 20000


def test_recovery_code_failures_trigger_lockout(client: TestClient) -> None:
    """恢复码接口同样计入失败计数与锁定。"""
    _authenticator, _secret, _codes = prepare_account(client)
    client.post("/api/auth/logout")
    pending = pending_token_via_password(client)

    for _ in range(LOCK_AFTER_FAILURES):
        resp = client.post(
            "/api/auth/recovery/verify", json={"pending_token": pending, "code": "AAAA-BBBB"}
        )
        assert resp.status_code == 401
        assert resp.json()["code"] == 20003

    # 已锁定：即使用新的密码登录或正确恢复码都会被 429 挡下
    locked_login = login_with_password(client)
    assert locked_login["code"] == 20009  # LOGIN_LOCKED


def test_password_login_does_not_reset_failures_when_totp_required(client: TestClient) -> None:
    """密码通过但需 TOTP 时，绝不能重置 failed_login_count，否则可无限 4 次试错爆破 2FA。"""
    _authenticator, _secret, _codes = prepare_account(client)
    client.post("/api/auth/logout")

    for _ in range(LOCK_AFTER_FAILURES - 1):
        pending = pending_token_via_password(client)
        resp = client.post(
            "/api/auth/totp/verify", json={"pending_token": pending, "code": "000000"}
        )
        assert resp.status_code == 401

    # 再拿一次 pending_token，若密码阶段清零了计数这里就不会触发锁定
    pending = pending_token_via_password(client)
    fifth = client.post("/api/auth/totp/verify", json={"pending_token": pending, "code": "000000"})
    assert fifth.status_code == 401
    assert login_with_password(client)["code"] == 20009


def test_recovery_code_over_72_utf8_bytes_returns_401_not_500(client: TestClient) -> None:
    """bcrypt 超过 72 UTF-8 字节会抛 ValueError，必须拦截为普通无效恢复码而非 500。"""
    _authenticator, _secret, _codes = prepare_account(client)
    client.post("/api/auth/logout")
    pending = pending_token_via_password(client)

    resp = client.post(
        "/api/auth/recovery/verify",
        json={"pending_token": pending, "code": "一" * 25},
    )
    assert resp.status_code == 401
    assert resp.json()["code"] == 20003
