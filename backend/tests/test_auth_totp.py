"""TOTP 绑定、第二因子校验与恢复码（规划书 6.1 / 6.2）。"""

from __future__ import annotations

import re

import pyotp
from fastapi.testclient import TestClient

from tests.auth_helpers import (
    bind_totp,
    login_with_passkey,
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


def test_passkey_login_requires_totp_when_bound(client: TestClient) -> None:
    authenticator, _secret, _codes = prepare_account(client)
    client.post("/api/auth/logout")

    body = login_with_passkey(client, authenticator)

    assert body["code"] == 0
    assert body["data"]["status"] == "totp_required"
    assert body["data"]["methods"] == ["totp", "recovery_code"]
    assert body["data"]["pending_token"]
    # 关键：此时不应签发会话
    assert client.get("/api/auth/me").status_code == 401


def test_totp_verify_completes_login(client: TestClient) -> None:
    authenticator, secret, _codes = prepare_account(client)
    client.post("/api/auth/logout")
    pending = login_with_passkey(client, authenticator)["data"]["pending_token"]

    body = client.post(
        "/api/auth/totp/verify",
        json={"pending_token": pending, "code": pyotp.TOTP(secret).now()},
    ).json()

    assert body["code"] == 0
    assert body["data"]["status"] == "authenticated"
    assert client.get("/api/auth/me").json()["data"]["totp_enabled"] is True


def test_totp_verify_rejects_wrong_code(client: TestClient) -> None:
    authenticator, _secret, _codes = prepare_account(client)
    client.post("/api/auth/logout")
    pending = login_with_passkey(client, authenticator)["data"]["pending_token"]

    response = client.post(
        "/api/auth/totp/verify", json={"pending_token": pending, "code": "000000"}
    )

    assert response.status_code == 401
    assert response.json()["code"] == 20002


def test_totp_verify_rejects_tampered_pending_token(client: TestClient) -> None:
    authenticator, secret, _codes = prepare_account(client)
    client.post("/api/auth/logout")
    pending = login_with_passkey(client, authenticator)["data"]["pending_token"]

    response = client.post(
        "/api/auth/totp/verify",
        json={"pending_token": pending[:-2] + "xx", "code": pyotp.TOTP(secret).now()},
    )

    assert response.status_code == 401
    assert response.json()["code"] == 20000


def test_recovery_code_completes_login_and_is_consumed(client: TestClient) -> None:
    authenticator, _secret, codes = prepare_account(client)
    client.post("/api/auth/logout")
    pending = login_with_passkey(client, authenticator)["data"]["pending_token"]

    body = client.post(
        "/api/auth/recovery/verify", json={"pending_token": pending, "code": codes[0]}
    ).json()

    assert body["code"] == 0
    assert body["data"]["status"] == "authenticated"
    assert body["data"]["recovery_codes_remaining"] == 7


def test_recovery_code_cannot_be_reused(client: TestClient) -> None:
    authenticator, _secret, codes = prepare_account(client)
    client.post("/api/auth/logout")
    pending = login_with_passkey(client, authenticator)["data"]["pending_token"]
    client.post("/api/auth/recovery/verify", json={"pending_token": pending, "code": codes[0]})
    client.post("/api/auth/logout")

    pending2 = login_with_passkey(client, authenticator)["data"]["pending_token"]
    response = client.post(
        "/api/auth/recovery/verify", json={"pending_token": pending2, "code": codes[0]}
    )

    assert response.status_code == 401
    assert response.json()["code"] == 20003


def test_recovery_code_accepts_lowercase_input(client: TestClient) -> None:
    authenticator, _secret, codes = prepare_account(client)
    client.post("/api/auth/logout")
    pending = login_with_passkey(client, authenticator)["data"]["pending_token"]

    body = client.post(
        "/api/auth/recovery/verify",
        json={"pending_token": pending, "code": codes[1].lower()},
    ).json()

    assert body["code"] == 0


def test_regenerate_invalidates_old_codes(client: TestClient) -> None:
    authenticator, _secret, old_codes = prepare_account(client)

    regenerated = client.post("/api/auth/recovery/regenerate").json()["data"]["recovery_codes"]
    assert len(regenerated) == 8
    assert set(regenerated).isdisjoint(old_codes)

    client.post("/api/auth/logout")
    pending = login_with_passkey(client, authenticator)["data"]["pending_token"]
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
