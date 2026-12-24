"""Passkey 注册与登录（真实 WebAuthn 签名校验，非 mock）。

使用 ``fastapi_passkeys.testing.SoftwareAuthenticator`` 生成真实的 ES256
attestation / assertion，因此这些用例覆盖的是完整密码学校验链路。
"""

from __future__ import annotations

from pathlib import Path

import pytest
from fastapi.testclient import TestClient
from fastapi_passkeys.testing import SoftwareAuthenticator

from app.core.config import settings
from app.modules.auth.passkey_store import build_passkey_config
from tests import auth_helpers
from tests.auth_helpers import (
    ORIGIN,
    TEST_PASSWORD,
    login_with_passkey,
    register_passkey,
    setup_account,
)


def test_register_passkey_appears_in_credentials(client: TestClient) -> None:
    setup_account(client)

    register_passkey(client, device_name="我的笔记本")

    body = client.get("/api/auth/passkey/credentials").json()
    assert body["code"] == 0
    assert len(body["data"]) == 1
    assert body["data"][0]["name"] == "我的笔记本"
    assert body["data"][0]["created_at"].endswith("Z")
    # 注册后 last_used_at 为空
    assert body["data"][0]["last_used_at"] is None


def test_register_finish_with_unknown_state_is_rejected(client: TestClient) -> None:
    setup_account(client)
    begin = client.post("/api/auth/passkey/register/begin").json()
    authenticator = SoftwareAuthenticator()
    credential = authenticator.create(begin["data"]["publicKey"], origin=ORIGIN)

    response = client.post(
        "/api/auth/passkey/register/finish",
        json={"credential": credential, "state": "tampered-handle", "device_name": ""},
    )

    assert response.status_code == 401
    assert response.json()["code"] == 20001


def test_register_rejects_wrong_origin(client: TestClient) -> None:
    setup_account(client)
    begin = client.post("/api/auth/passkey/register/begin").json()
    authenticator = SoftwareAuthenticator()
    credential = authenticator.create(begin["data"]["publicKey"], origin="https://evil.example.com")

    response = client.post(
        "/api/auth/passkey/register/finish",
        json={
            "credential": credential,
            "state": begin["data"]["state"],
            "device_name": "",
        },
    )

    assert response.status_code == 401
    assert response.json()["code"] == 20001


def test_register_begin_requires_authentication(client: TestClient) -> None:
    response = client.post("/api/auth/passkey/register/begin")

    assert response.status_code == 401
    assert response.json()["code"] == 20000


def test_login_without_totp_issues_session(client: TestClient) -> None:
    setup_account(client)
    authenticator = register_passkey(client)
    client.post("/api/auth/logout")

    body = login_with_passkey(client, authenticator)

    assert body["code"] == 0
    assert body["data"]["status"] == "authenticated"
    assert body["data"]["username"] == "qingci"
    assert client.get("/api/auth/me").json()["code"] == 0


def test_login_records_last_used_at(client: TestClient) -> None:
    setup_account(client)
    authenticator = register_passkey(client)
    client.post("/api/auth/logout")

    login_with_passkey(client, authenticator)

    credentials = client.get("/api/auth/passkey/credentials").json()["data"]
    assert credentials[0]["last_used_at"] is not None
    assert credentials[0]["last_used_at"].endswith("Z")


def test_login_rejects_wrong_origin(client: TestClient) -> None:
    setup_account(client)
    authenticator = register_passkey(client)
    client.post("/api/auth/logout")

    begin = client.post("/api/auth/passkey/login/begin").json()
    credential = authenticator.get(begin["data"]["publicKey"], origin="https://evil.example.com")

    response = client.post(
        "/api/auth/passkey/login/finish",
        json={"credential": credential, "state": begin["data"]["state"]},
    )

    assert response.status_code == 401
    assert response.json()["code"] == 20001


def test_replayed_assertion_is_rejected_by_sign_count(client: TestClient) -> None:
    """重放同一次断言：计数器未推进，应被克隆检测拦下。"""
    setup_account(client)
    authenticator = register_passkey(client)
    client.post("/api/auth/logout")

    begin = client.post("/api/auth/passkey/login/begin").json()
    options = begin["data"]["publicKey"]
    state = begin["data"]["state"]
    credential = authenticator.get(options, origin=ORIGIN)

    first = client.post(
        "/api/auth/passkey/login/finish", json={"credential": credential, "state": state}
    ).json()
    assert first["code"] == 0

    second = client.post(
        "/api/auth/passkey/login/finish", json={"credential": credential, "state": state}
    )

    assert second.status_code == 401
    assert second.json()["code"] == 20001


def test_clone_detected_when_counter_does_not_advance(client: TestClient) -> None:
    """认证器回退计数器：应判定为疑似克隆并拒绝。"""
    setup_account(client)
    authenticator = register_passkey(client)
    client.post("/api/auth/logout")

    # 先正常登录一次，把库内计数器推到 1
    assert login_with_passkey(client, authenticator)["code"] == 0
    client.post("/api/auth/logout")

    body = login_with_passkey(client, authenticator, sign_count=0)

    assert body["code"] == 20001
    assert "计数器" in body["message"]


def test_replayed_registration_is_rejected_as_duplicate(client: TestClient) -> None:
    """无状态挑战句柄可重放，但重复凭据检查会拦下第二次注册。"""
    setup_account(client)
    begin = client.post("/api/auth/passkey/register/begin").json()
    options = begin["data"]["publicKey"]
    state = begin["data"]["state"]
    authenticator = SoftwareAuthenticator()
    credential = authenticator.create(options, origin=ORIGIN)

    payload = {"credential": credential, "state": state, "device_name": "重复"}
    assert client.post("/api/auth/passkey/register/finish", json=payload).json()["code"] == 0

    second = client.post("/api/auth/passkey/register/finish", json=payload)

    assert second.status_code == 401
    assert second.json()["code"] == 20001


def test_cannot_delete_the_only_passkey(client: TestClient) -> None:
    """Passkey 是必需的登录方式，不能删到一枚不剩（附录 A D50）。

    返回 409 而不是 400：这不是「参数写错了」，而是「当前状态不允许」。
    """
    setup_account(client)
    register_passkey(client)
    credential_id = client.get("/api/auth/passkey/credentials").json()["data"][0]["credential_id"]

    response = client.request(
        "DELETE",
        f"/api/auth/passkey/credentials/{credential_id}",
        json={"password": TEST_PASSWORD},
    )

    assert response.status_code == 409
    assert response.json()["code"] == 20011
    assert "至少需要保留一枚" in response.json()["message"]


def test_can_delete_passkey_when_another_remains(client: TestClient) -> None:
    setup_account(client)
    register_passkey(client, device_name="设备一")
    register_passkey(client, device_name="设备二")
    credentials = client.get("/api/auth/passkey/credentials").json()["data"]
    assert len(credentials) == 2

    target = credentials[0]["credential_id"]
    assert (
        client.request(
            "DELETE",
            f"/api/auth/passkey/credentials/{target}",
            json={"password": TEST_PASSWORD},
        ).json()["code"]
        == 0
    )

    remaining = client.get("/api/auth/passkey/credentials").json()["data"]
    assert len(remaining) == 1
    assert remaining[0]["name"] == "设备二"


def test_rename_passkey(client: TestClient) -> None:
    setup_account(client)
    register_passkey(client, device_name="旧名字")
    credential_id = client.get("/api/auth/passkey/credentials").json()["data"][0]["credential_id"]

    response = client.patch(
        f"/api/auth/passkey/credentials/{credential_id}", json={"name": "新名字"}
    )

    assert response.json()["code"] == 0
    assert client.get("/api/auth/passkey/credentials").json()["data"][0]["name"] == "新名字"


def test_login_begin_before_setup_is_rejected(client: TestClient) -> None:
    """未初始化时发起登录 → 401。

    原先返回的是 409/SETUP_ALREADY_DONE，语义正好说反了
    （那个码的意思是「初始化已完成」），顺手改正。
    """
    response = client.post("/api/auth/passkey/login/begin")

    assert response.status_code == 401
    assert response.json()["code"] == 20000
    assert "尚未初始化" in response.json()["message"]


def test_failed_passkey_login_consumes_challenge_permanently(client: TestClient) -> None:
    """验签失败回滚后，已消费的挑战仍不得复活重放。"""
    setup_account(client)
    authenticator = register_passkey(client)
    client.post("/api/auth/logout")

    begin = client.post("/api/auth/passkey/login/begin").json()["data"]
    state = begin["state"]
    valid_assertion = authenticator.get(begin["publicKey"], origin=ORIGIN)

    bad_assertion = {
        **valid_assertion,
        "response": {**valid_assertion["response"], "signature": "AAAA"},
    }
    failed = client.post(
        "/api/auth/passkey/login/finish",
        json={"credential": bad_assertion, "state": state},
    )
    assert failed.status_code == 401

    replay = client.post(
        "/api/auth/passkey/login/finish",
        json={"credential": valid_assertion, "state": state},
    )
    assert replay.status_code == 401
    assert "挑战已失效" in replay.json()["message"]


def test_passkey_after_nginx_settings_change(
    client: TestClient, tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    origin = "https://admin.example.org"
    monkeypatch.setattr(settings, "RP_ID", "admin.example.org")
    monkeypatch.setattr(settings, "RP_ORIGIN", origin)
    monkeypatch.setattr(settings, "CERT_DIR", str(tmp_path))
    monkeypatch.setattr(auth_helpers, "ORIGIN", origin)
    setup_account(client)
    first = register_passkey(client)
    runtime = tmp_path / ".runtime.env"
    runtime.write_text("SITE_DOMAIN=example.org\nFORCE_HTTPS=true\n")
    assert build_passkey_config().expected_origins == [origin]
    client.post("/api/auth/logout")
    assert login_with_passkey(client, first)["code"] == 0
    second = register_passkey(client, "新设备")
    runtime.write_text("SITE_DOMAIN=other.example.org\nFORCE_HTTPS=false\n")
    assert build_passkey_config().expected_origins == [origin]
    client.post("/api/auth/logout")
    assert login_with_passkey(client, second)["code"] == 0


@pytest.mark.parametrize("port,expected", [(":80", ""), (":8443", ":8443")])
def test_passkey_https_upgrade_keeps_admin_host(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, port: str, expected: str
) -> None:
    monkeypatch.setattr(settings, "RP_ID", "admin.example.org")
    monkeypatch.setattr(settings, "RP_ORIGIN", "http://admin.example.org" + port)
    monkeypatch.setattr(settings, "CERT_DIR", str(tmp_path))
    (tmp_path / ".runtime.env").write_text("SITE_DOMAIN=example.org\nFORCE_HTTPS=true\n")
    config = build_passkey_config()
    assert config.rp_id == "admin.example.org"
    assert config.expected_origins == [
        "http://admin.example.org" + expected,
        "https://admin.example.org" + expected,
    ]
