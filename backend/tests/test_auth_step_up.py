"""敏感操作的二次身份复核（Step-Up）。

只凭会话不足以关闭 2FA、重发恢复码、增删 Passkey：会话一旦被劫持
（XSS / 共享设备 / Cookie 泄漏），攻击者第一件事就是补一枚自己的 Passkey，
之后即使改了密码也依然进得来。这里把「必须再证明一次身份」钉死。
"""

from __future__ import annotations

import pyotp
from fastapi.testclient import TestClient

from tests.auth_helpers import (
    TEST_PASSWORD,
    bind_totp,
    login_with_password,
    prepare_account,
    register_passkey,
    setup_account,
)

CREDENTIALS = "/api/auth/passkey/credentials"


def test_disable_totp_requires_step_up(client: TestClient) -> None:
    """不带复核凭据 → 拒绝，且 2FA 仍然生效。"""
    prepare_account(client)

    response = client.post("/api/auth/totp/disable")

    assert response.status_code == 401
    assert response.json()["code"] == 20002
    assert client.get("/api/auth/me").json()["data"]["totp_enabled"] is True


def test_disable_totp_rejects_wrong_password(client: TestClient) -> None:
    """复核失败按密码错误处理，并计入失败次数（不能靠它爆破密码）。"""
    prepare_account(client)

    response = client.post("/api/auth/totp/disable", json={"password": "definitely-wrong"})

    assert response.status_code == 401
    assert response.json()["code"] == 20007
    assert client.get("/api/auth/me").json()["data"]["totp_enabled"] is True


def test_disable_totp_accepts_totp_code(client: TestClient) -> None:
    """绑了 TOTP 的人可以只用动态码复核（不必回忆密码）。"""
    _authenticator, secret, _codes = prepare_account(client)

    body = client.post(
        "/api/auth/totp/disable", json={"totp_code": pyotp.TOTP(secret).now()}
    ).json()

    assert body["code"] == 0
    assert client.get("/api/auth/me").json()["data"]["totp_enabled"] is False


def test_regenerate_recovery_codes_requires_step_up(client: TestClient) -> None:
    """重发恢复码等于把备用钥匙换一把——不复核就等于把账号交出去。"""
    _authenticator, _secret, codes = prepare_account(client)

    response = client.post("/api/auth/recovery/regenerate")

    assert response.status_code == 401
    assert response.json()["code"] == 20002

    # 旧码仍然有效：这次操作没有产生任何副作用
    client.post("/api/auth/logout")
    body = client.post(
        "/api/auth/recovery/verify",
        json={"pending_token": _pending(client), "code": codes[0]},
    ).json()
    assert body["code"] == 0


def _pending(client: TestClient) -> str:
    body = login_with_password(client, TEST_PASSWORD)
    assert body["data"]["status"] == "totp_required", body
    return str(body["data"]["pending_token"])


def test_second_passkey_registration_requires_step_up(client: TestClient) -> None:
    """补注册第二枚 Passkey 必须复核：这是攻击者最喜欢的一步。"""
    setup_account(client)
    register_passkey(client, device_name="第一枚")

    response = client.post("/api/auth/passkey/register/begin")

    assert response.status_code == 401
    assert response.json()["code"] == 20002
    assert len(client.get(CREDENTIALS).json()["data"]) == 1


def test_first_passkey_registration_needs_no_step_up(client: TestClient) -> None:
    """初始化向导第 2 步：密码刚设完，同一会话里再问一次纯属添堵。"""
    setup_account(client)

    body = client.post("/api/auth/passkey/register/begin").json()

    assert body["code"] == 0
    assert body["data"]["publicKey"]["rp"]["id"]


def test_delete_passkey_requires_step_up(client: TestClient) -> None:
    setup_account(client)
    register_passkey(client, device_name="设备一")
    register_passkey(client, device_name="设备二")
    credentials = client.get(CREDENTIALS).json()["data"]
    assert len(credentials) == 2

    response = client.delete(f"{CREDENTIALS}/{credentials[0]['credential_id']}")

    assert response.status_code == 401
    assert response.json()["code"] == 20002
    assert len(client.get(CREDENTIALS).json()["data"]) == 2


def test_step_up_accepts_totp_without_password(client: TestClient) -> None:
    """只绑了 TOTP、想不起密码的路径也要能走通（删第二枚 Passkey）。"""
    setup_account(client)
    register_passkey(client, device_name="设备一")
    register_passkey(client, device_name="设备二")
    _secret, _codes = bind_totp(client)
    credentials = client.get(CREDENTIALS).json()["data"]

    body = client.request(
        "DELETE",
        f"{CREDENTIALS}/{credentials[0]['credential_id']}",
        json={"totp_code": pyotp.TOTP(_secret).now()},
    ).json()

    assert body["code"] == 0
    assert len(client.get(CREDENTIALS).json()["data"]) == 1


def test_step_up_password_respects_account_lockout(client: TestClient) -> None:
    """Step-Up 密码分支同样受登录失败锁定约束，锁定后正确密码也应拒绝。"""
    from app.modules.auth.password import LOCK_AFTER_FAILURES

    prepare_account(client)

    for _ in range(LOCK_AFTER_FAILURES):
        resp = client.post("/api/auth/totp/disable", json={"password": "wrong-password"})
        assert resp.status_code == 401

    locked = client.post("/api/auth/totp/disable", json={"password": TEST_PASSWORD})
    assert locked.status_code == 429
    assert locked.json()["code"] == 20009
