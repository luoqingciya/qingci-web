"""认证测试的公共流程封装。"""

from __future__ import annotations

import pyotp
from fastapi.testclient import TestClient
from fastapi_passkeys.testing import SoftwareAuthenticator

from app.core.config import settings

ORIGIN = settings.RP_ORIGIN
# 测试用密码：满足强度规则（≥10 位、不是常见弱口令、与用户名不同）
TEST_PASSWORD = "qingci-test-2026"
SETUP_PAYLOAD = {
    "username": "qingci",
    "display_name": "青瓷",
    "password": TEST_PASSWORD,
}


def setup_account(client: TestClient) -> None:
    """创建单账号（顺带签发会话，Cookie 留在 client 上）。"""
    resp = client.post("/api/auth/setup", json=SETUP_PAYLOAD)
    assert resp.status_code == 201, resp.text


def register_passkey(
    client: TestClient,
    device_name: str = "测试设备",
    *,
    password: str | None = TEST_PASSWORD,
) -> SoftwareAuthenticator:
    """走完整的 Passkey 注册流程，返回持有私钥的软件认证器。

    ``password`` 是 **Step-Up 复核**用的：注册**第一枚**时不需要（初始化向导
    刚设完密码），补注册第二枚起必须复核身份。默认带上测试密码，
    首次注册时后端会忽略它。
    """
    payload = {"password": password} if password else None
    begin = client.post("/api/auth/passkey/register/begin", json=payload).json()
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


def login_with_password(client: TestClient, password: str = TEST_PASSWORD) -> dict:
    """走密码登录，返回 ``/password/login`` 的响应体。

    未绑 TOTP 时直接 ``authenticated``；已绑则 ``totp_required``，
    由调用方接着走 ``totp_verify`` 或 ``recovery_verify``。
    """
    return client.post("/api/auth/password/login", json={"password": password}).json()


def pending_token_via_password(client: TestClient, password: str = TEST_PASSWORD) -> str:
    """用密码登录拿到第二因子令牌。

    Passkey 登录不再要求 TOTP（附录 A D50），所以第二因子相关的用例
    必须从**密码**这条路径进入。
    """
    body = login_with_password(client, password)
    assert body["code"] == 0, body
    assert body["data"]["status"] == "totp_required", body
    return str(body["data"]["pending_token"])


def prepare_account(client: TestClient) -> tuple[SoftwareAuthenticator, str, list[str]]:
    """完成初始化 → 注册 Passkey → 绑定 TOTP，返回认证器与 TOTP 材料。"""
    setup_account(client)
    authenticator = register_passkey(client)
    secret, codes = bind_totp(client)
    return authenticator, secret, codes
