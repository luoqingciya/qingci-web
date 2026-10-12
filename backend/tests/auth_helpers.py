"""认证测试的公共流程封装。"""

from __future__ import annotations

import pyotp
from fastapi.testclient import TestClient
from fastapi_passkeys.testing import SoftwareAuthenticator

from app.core.config import settings

ORIGIN = settings.RP_ORIGIN
SETUP_PAYLOAD = {"username": "qingci", "display_name": "青瓷"}


def setup_account(client: TestClient) -> None:
    """创建单账号（顺带签发会话，Cookie 留在 client 上）。"""
    resp = client.post("/api/auth/setup", json=SETUP_PAYLOAD)
    assert resp.status_code == 201, resp.text


def register_passkey(client: TestClient, device_name: str = "测试设备") -> SoftwareAuthenticator:
    """走完整的 Passkey 注册流程，返回持有私钥的软件认证器。"""
    begin = client.post("/api/auth/passkey/register/begin").json()
    assert begin["code"] == 0, begin
    authenticator = SoftwareAuthenticator()
    credential = authenticator.create(begin["data"]["publicKey"], origin=ORIGIN)
    finish = client.post(
        "/api/auth/passkey/register/finish",
        json={
            "credential": credential,
            "state": begin["data"]["state"],
            "device_name": device_name,
        },
    ).json()
    assert finish["code"] == 0, finish
    return authenticator


def login_with_passkey(
    client: TestClient,
    authenticator: SoftwareAuthenticator,
    *,
    sign_count: int | None = None,
) -> dict:
    """走 Passkey 登录流程，返回 login/finish 的响应体。"""
    begin = client.post("/api/auth/passkey/login/begin").json()
    assert begin["code"] == 0, begin
    credential = authenticator.get(begin["data"]["publicKey"], origin=ORIGIN, sign_count=sign_count)
    return client.post(
        "/api/auth/passkey/login/finish",
        json={"credential": credential, "state": begin["data"]["state"]},
    ).json()


def bind_totp(client: TestClient) -> tuple[str, list[str]]:
    """绑定 TOTP，返回 ``(secret, 恢复码列表)``。"""
    setup = client.post("/api/auth/totp/setup").json()
    assert setup["code"] == 0, setup
    secret = setup["data"]["secret"]
    confirm = client.post("/api/auth/totp/confirm", json={"code": pyotp.TOTP(secret).now()}).json()
    assert confirm["code"] == 0, confirm
    return secret, confirm["data"]["recovery_codes"]


def prepare_account(client: TestClient) -> tuple[SoftwareAuthenticator, str, list[str]]:
    """完成初始化 → 注册 Passkey → 绑定 TOTP，返回认证器与 TOTP 材料。"""
    setup_account(client)
    authenticator = register_passkey(client)
    secret, codes = bind_totp(client)
    return authenticator, secret, codes
