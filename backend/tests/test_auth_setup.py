"""初始化流程与基础鉴权（规划书 6.1 / 6.4）。"""

from __future__ import annotations

import pytest
from fastapi.testclient import TestClient
from sqlalchemy import select
from sqlalchemy.ext.asyncio import AsyncSession

from app.modules.auth.models import User
from tests.auth_helpers import SETUP_PAYLOAD, TEST_PASSWORD, setup_account


def test_setup_status_initially_false(client: TestClient) -> None:
    body = client.get("/api/auth/setup/status").json()

    assert body["code"] == 0
    assert body["data"]["initialized"] is False


def test_setup_creates_account_and_signs_in(client: TestClient) -> None:
    response = client.post("/api/auth/setup", json=SETUP_PAYLOAD)

    assert response.status_code == 201
    body = response.json()
    assert body["code"] == 0
    assert body["data"]["username"] == "qingci"
    assert body["data"]["next_step"] == "register_passkey"

    me = client.get("/api/auth/me").json()
    assert me["code"] == 0
    assert me["data"]["username"] == "qingci"
    assert me["data"]["passkey_count"] == 0
    assert me["data"]["totp_enabled"] is False


def test_setup_status_true_after_setup(client: TestClient) -> None:
    setup_account(client)

    assert client.get("/api/auth/setup/status").json()["data"]["initialized"] is True


def test_second_setup_is_rejected(client: TestClient) -> None:
    setup_account(client)

    response = client.post(
        "/api/auth/setup",
        json={
            "username": "another",
            "display_name": "另一个",
            "password": "another-test-2026",
        },
    )

    assert response.status_code == 409
    assert response.json()["code"] == 20004


def test_setup_requires_password(client: TestClient) -> None:
    """密码是首次初始化的必填项。"""
    response = client.post("/api/auth/setup", json={"username": "qingci", "display_name": "青瓷"})

    assert response.status_code == 400
    assert response.json()["code"] == 10001


def test_setup_rejects_weak_password(client: TestClient) -> None:
    """弱密码给 400 与「为什么不行」，而不是笼统的参数错误。

    用 400（而不是 401）是有意的：前端要能区分「提示怎么改密码」与
    「账号密码不对」这两种完全不同的处置方式。
    """
    response = client.post(
        "/api/auth/setup",
        json={"username": "qingci", "display_name": "青瓷", "password": "password123"},
    )

    assert response.status_code == 400
    assert response.json()["code"] == 20008
    assert "弱口令" in response.json()["message"]


async def test_setup_password_is_hashed_not_stored_plaintext(
    client: TestClient, db: AsyncSession
) -> None:
    """库里必须是 bcrypt 哈希，且不能等于明文。"""
    setup_account(client)

    user = (await db.execute(select(User).order_by(User.id).limit(1))).scalar_one()
    assert user.password_hash is not None
    assert user.password_hash.startswith("$2b$")
    assert TEST_PASSWORD not in user.password_hash
    assert user.failed_login_count == 0
    assert user.password_changed_at is not None


def test_setup_rejects_too_short_username(client: TestClient) -> None:
    response = client.post("/api/auth/setup", json={"username": "a", "display_name": "x"})

    assert response.status_code == 400
    assert response.json()["code"] == 10001


def test_setup_rejects_illegal_username_characters(client: TestClient) -> None:
    response = client.post("/api/auth/setup", json={"username": "qing ci!", "display_name": "x"})

    assert response.status_code == 400
    assert response.json()["code"] == 10001


def test_me_requires_authentication(client: TestClient) -> None:
    response = client.get("/api/auth/me")

    assert response.status_code == 401
    assert response.json()["code"] == 20000


def test_session_cookie_flags(client: TestClient) -> None:
    response = client.post("/api/auth/setup", json=SETUP_PAYLOAD)

    raw = response.headers["set-cookie"].lower()
    assert "httponly" in raw
    assert "samesite=lax" in raw
    # 本地开发（APP_ENV=development）不应带 Secure，否则 localhost 收不到 Cookie
    assert "secure" not in raw


def test_logout_clears_session(client: TestClient) -> None:
    setup_account(client)
    assert client.get("/api/auth/me").json()["code"] == 0

    assert client.post("/api/auth/logout").json()["code"] == 0

    assert client.get("/api/auth/me").status_code == 401


def test_logout_is_idempotent_when_not_logged_in(client: TestClient) -> None:
    response = client.post("/api/auth/logout")

    assert response.status_code == 200
    assert response.json()["code"] == 0


async def test_concurrent_setup_creates_only_one_account(db: AsyncSession) -> None:
    """两个并发请求同时初始化，只能有一个成功。

    单账号站的前提是 users 表最多一行；只靠「先 count 后 insert」，
    两个请求会各建一个账号（username 唯一约束挡不住不同名）。
    """
    import asyncio

    from sqlalchemy.ext.asyncio import async_sessionmaker

    from app.core.errors import BizError, ErrorCode
    from app.modules.auth import service
    from tests.conftest import new_test_engine

    engine = new_test_engine()
    factory = async_sessionmaker(engine, class_=AsyncSession, expire_on_commit=False)

    async def attempt(username: str) -> str:
        async with factory() as session:
            try:
                await service.create_initial_user(
                    session,
                    username=username,
                    display_name=username,
                    password=TEST_PASSWORD,
                )
            except BizError as exc:
                return str(exc.code.value if hasattr(exc.code, "value") else exc.code)
            return "created"

    results = await asyncio.gather(attempt("first"), attempt("second"))
    await engine.dispose()

    assert results.count("created") == 1
    assert str(ErrorCode.SETUP_ALREADY_DONE.value) in results

    rows = (await db.execute(select(User))).scalars().all()
    assert len(rows) == 1


def test_setup_token_is_enforced_when_configured(
    client: TestClient, monkeypatch: pytest.MonkeyPatch
) -> None:
    """配了 SETUP_TOKEN 就必须带对，否则刚部署的实例谁先到谁拿走。"""
    from app.core.config import settings

    monkeypatch.setattr(settings, "SETUP_TOKEN", "guide-me-please")

    missing = client.post("/api/auth/setup", json=SETUP_PAYLOAD)
    assert missing.status_code == 403
    assert missing.json()["code"] == 20005

    wrong = client.post("/api/auth/setup", json={**SETUP_PAYLOAD, "setup_token": "nope"})
    assert wrong.status_code == 403

    ok = client.post("/api/auth/setup", json={**SETUP_PAYLOAD, "setup_token": "guide-me-please"})
    assert ok.status_code == 201
    assert ok.json()["code"] == 0
