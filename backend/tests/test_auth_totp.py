"""TOTP 绑定、第二因子校验与恢复码（规划书 6.1 / 6.2）。"""

from __future__ import annotations

import re

import pyotp
from fastapi.testclient import TestClient

from tests.auth_helpers import (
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

    regenerated = client.post("/api/auth/recovery/regenerate").json()["data"]["recovery_codes"]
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
    setup_account(client)

    response = client.post("/api/auth/recovery/regenerate")

    assert response.status_code == 401
    assert response.json()["code"] == 20002


def test_disable_totp_removes_second_factor(client: TestClient) -> None:
    authenticator, _secret, _codes = prepare_account(client)

    assert client.post("/api/auth/totp/disable").json()["code"] == 0
    assert client.get("/api/auth/me").json()["data"]["totp_enabled"] is False
    assert client.get("/api/auth/me").json()["data"]["recovery_codes_remaining"] == 0

    client.post("/api/auth/logout")
    body = login_with_passkey(client, authenticator)

    assert body["data"]["status"] == "authenticated"
