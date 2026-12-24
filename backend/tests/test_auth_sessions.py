"""已登录设备的管理（安全设置里的「会话」区块）。

单账号站也有多设备登录的场景（电脑 + 手机），需要能列出并单独踢掉其中一台。
"""

from __future__ import annotations

from fastapi.testclient import TestClient
from sqlalchemy.ext.asyncio import AsyncSession

from app.modules.auth import repository as repo
from app.modules.auth import service
from tests.auth_helpers import TEST_PASSWORD, login_with_password, setup_account

SESSIONS = "/api/auth/sessions"
USERNAME = "qingci"


def test_listing_marks_current_session(client: TestClient) -> None:
    # 初始化本身就会签发一个会话，再登录一次就是「两台设备」
    setup_account(client)
    login_with_password(client)

    response = client.get(SESSIONS)
    assert response.status_code == 200, response.text
    items = response.json()["data"]["items"]

    assert len(items) == 2, "初始化与登录各签发一个会话"
    assert sum(1 for x in items if x["current"]) == 1, "只有最近这次登录算当前会话"
    # 不该把 token 或哈希暴露出去
    assert "token_hash" not in items[0]
    assert "token" not in items[0]


def test_login_records_device_info(client: TestClient) -> None:
    """登录时要把 UA 与 IP 记下来，否则列表里认不出是哪台设备。"""
    setup_account(client)
    client.post(
        "/api/auth/password/login",
        json={"password": TEST_PASSWORD},
        headers={"User-Agent": "Mozilla/5.0 (iPhone) TestAgent/1.0"},
    )

    item = client.get(SESSIONS).json()["data"]["items"][0]
    assert "TestAgent" in (item["user_agent"] or "")
    assert item["ip_address"], "应该记下来源 IP"


def test_cannot_revoke_current_session(client: TestClient) -> None:
    """当前设备要退出得走「退出登录」，不是在这里踢自己。"""
    setup_account(client)
    login_with_password(client)

    current_id = client.get(SESSIONS).json()["data"]["items"][0]["id"]
    response = client.delete(f"{SESSIONS}/{current_id}")

    assert response.status_code == 400
    assert response.json()["code"] == 20013  # CANNOT_REVOKE_CURRENT_SESSION
    # 当前会话仍然可用
    assert client.get("/api/auth/me").status_code == 200


def test_revoking_unknown_session(client: TestClient) -> None:
    setup_account(client)
    login_with_password(client)

    response = client.delete(f"{SESSIONS}/999999")
    assert response.status_code == 404
    assert response.json()["code"] == 20012  # SESSION_NOT_FOUND


def test_sessions_require_login(client: TestClient) -> None:
    setup_account(client)
    # 不登录（setup 会签发会话，先清掉 Cookie）
    client.cookies.clear()

    assert client.get(SESSIONS).status_code == 401


async def test_revoking_another_device(client: TestClient, db: AsyncSession) -> None:
    """踢掉另一台设备后，它就从列表里消失了。"""
    setup_account(client)  # 会话 1
    login_with_password(client)  # 会话 2（当前）

    # 再造一个「另一台设备」的会话
    user = await repo.get_user_by_username(db, USERNAME)
    assert user is not None
    await service.create_session(db, user)  # 会话 3

    listed = client.get(SESSIONS).json()["data"]["items"]
    assert len(listed) == 3, listed
    assert sum(1 for x in listed if x["current"]) == 1

    other_id = next(x["id"] for x in listed if not x["current"])
    assert client.delete(f"{SESSIONS}/{other_id}").status_code == 200

    remaining = client.get(SESSIONS).json()["data"]["items"]
    assert len(remaining) == 2
    assert all(x["id"] != other_id for x in remaining)
    assert sum(1 for x in remaining if x["current"]) == 1


def test_raw_ip_headers_are_not_trusted(client: TestClient) -> None:
    setup_account(client)
    headers = {"X-Real-IP": "198.51.100.13", "X-Forwarded-For": "198.51.100.13"}
    item = client.get(SESSIONS, headers=headers).json()["data"]["items"][0]
    assert item["current_ip_address"] == item["ip_address"] != "198.51.100.13"


async def test_ip_guard_shared_window_and_expiry(db: AsyncSession) -> None:
    import pytest
    from starlette.requests import Request

    from app.core.errors import BizError, ErrorCode
    from app.core.utils import utc_now_naive
    from app.modules.auth import ip_guard
    from app.modules.auth.models import LoginIpWindow

    def source(host: str) -> Request:
        return Request({"type": "http", "client": (host, 12345)})

    ip = "192.0.2.18"
    for code in [ErrorCode.PASSWORD_INVALID] * 3 + [
        ErrorCode.TOTP_VERIFY_FAILED,
        ErrorCode.RECOVERY_CODE_INVALID,
    ]:
        with pytest.raises(BizError) as rejected:
            async with ip_guard.guard(db, source(ip)):
                raise BizError(code)
        assert rejected.value.code == code
    with pytest.raises(BizError) as locked:
        async with ip_guard.guard(db, source("::ffff:" + ip)):
            pytest.fail("blocked request reached verifier")
    assert locked.value.http_status == 429
    async with ip_guard.guard(db, source("2001:db8::1")):
        pass
    row = await db.get(LoginIpWindow, ip)
    row.expires_at = utc_now_naive()
    await db.commit()
    async with ip_guard.guard(db, source(ip)):
        pass
    await ip_guard.reset(db, ip)
    assert await db.get(LoginIpWindow, ip) is None


def test_banned_password_source_can_recover_with_passkey(client: TestClient, monkeypatch) -> None:
    from app.modules.auth import ip_guard
    from tests.auth_helpers import login_with_passkey, register_passkey

    monkeypatch.setattr(ip_guard, "client_address", lambda _: "2001:db8::7")
    setup_account(client)
    device = register_passkey(client)
    client.post("/api/auth/logout")
    for _ in range(ip_guard.LIMIT):
        assert login_with_password(client, "not-the-password")["code"] != 0
    locked = login_with_password(client)
    assert locked["code"] == 20009 and "IP" in locked["message"]
    assert login_with_passkey(client, device)["code"] == 0
    client.post("/api/auth/logout")
    assert login_with_password(client)["code"] == 0
