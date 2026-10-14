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
