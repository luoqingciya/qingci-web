"""密码登录、失败锁定、改密码与服务器端重置（附录 A D50）。

这些用例覆盖的是「密码作为登录一条腿」引入后的完整行为面，
包括**刻意的取舍**（未绑 TOTP 时密码直接放行）与**防爆破**（指数退避锁定）。
"""

from __future__ import annotations

import pyotp
from fastapi.testclient import TestClient
from sqlalchemy import func, select, text
from sqlalchemy.ext.asyncio import AsyncSession

from app.modules.auth.models import Session as SessionModel
from app.modules.auth.models import User
from tests.auth_helpers import (
    TEST_PASSWORD,
    bind_totp,
    login_with_passkey,
    login_with_password,
    prepare_account,
    register_passkey,
    setup_account,
)

NEW_PASSWORD = "qingci-renamed-2026"


async def _fresh_read(db: AsyncSession) -> None:
    """结束当前事务，让下一次查询看到其它会话已提交的数据。

    MySQL InnoDB 默认 REPEATABLE READ：同一事务里的第二次查询仍读第一次的快照，
    会看到**过期的行**。这里断言的都是「HTTP 请求那边刚提交的变更」，
    因此每次跨会话读取前必须先结束事务，否则测试会莫名其妙地读到旧值
    （踩过：密码失败计数、会话条数两处都因此误判成功能有 bug）。
    """
    await db.rollback()


async def _only_user(db: AsyncSession) -> User:
    await _fresh_read(db)
    return (await db.execute(select(User).order_by(User.id).limit(1))).scalar_one()


async def _session_count(db: AsyncSession) -> int:
    await _fresh_read(db)
    result = await db.execute(select(func.count()).select_from(SessionModel))
    return int(result.scalar_one())


# ---------------- 基本登录 ----------------


def test_correct_password_signs_in(client: TestClient) -> None:
    setup_account(client)
    client.post("/api/auth/logout")

    body = login_with_password(client)

    assert body["code"] == 0
    assert body["data"]["status"] == "authenticated"
    assert body["data"]["username"] == "qingci"
    assert client.get("/api/auth/me").status_code == 200


def test_wrong_password_is_rejected(client: TestClient) -> None:
    setup_account(client)
    client.post("/api/auth/logout")

    response = client.post("/api/auth/password/login", json={"password": "wrong-password-x"})

    assert response.status_code == 401
    assert response.json()["code"] == 20007
    assert client.get("/api/auth/me").status_code == 401


async def test_wrong_password_increments_failure_counter(
    client: TestClient, db: AsyncSession
) -> None:
    setup_account(client)
    client.post("/api/auth/logout")

    client.post("/api/auth/password/login", json={"password": "wrong-password-x"})

    assert (await _only_user(db)).failed_login_count == 1


async def test_login_without_password_set_tells_user_to_use_passkey(
    client: TestClient, db: AsyncSession
) -> None:
    """历史账号（未设密码）走密码登录时，要给出可执行的引导而不是「密码错误」。"""
    setup_account(client)
    client.post("/api/auth/logout")
    await db.execute(text("UPDATE users SET password_hash = NULL"))
    await db.commit()

    response = client.post("/api/auth/password/login", json={"password": TEST_PASSWORD})

    assert response.status_code == 400
    assert response.json()["code"] == 20010
    assert "Passkey" in response.json()["message"]


# ---------------- 失败锁定 ----------------


def test_lockout_after_repeated_failures(client: TestClient) -> None:
    setup_account(client)
    client.post("/api/auth/logout")

    for _ in range(5):
        client.post("/api/auth/password/login", json={"password": "wrong-password-x"})

    response = client.post("/api/auth/password/login", json={"password": "wrong-password-x"})

    assert response.status_code == 429
    assert response.json()["code"] == 20009
    assert "秒后重试" in response.json()["message"]


def test_lockout_blocks_even_the_correct_password(client: TestClient) -> None:
    """锁定期间正确密码也要挡住——否则爆破只要「猜中前先等」就绕过了。"""
    setup_account(client)
    client.post("/api/auth/logout")
    for _ in range(5):
        client.post("/api/auth/password/login", json={"password": "wrong-password-x"})

    response = client.post("/api/auth/password/login", json={"password": TEST_PASSWORD})

    assert response.status_code == 429


async def test_successful_login_clears_failure_counter(
    client: TestClient, db: AsyncSession
) -> None:
    setup_account(client)
    client.post("/api/auth/logout")
    for _ in range(3):
        client.post("/api/auth/password/login", json={"password": "wrong-password-x"})

    login_with_password(client)

    user = await _only_user(db)
    assert user.failed_login_count == 0
    assert user.locked_until is None


async def test_passkey_login_also_clears_lock(client: TestClient, db: AsyncSession) -> None:
    """能用 Passkey 进来的人不该还被密码的锁挡着——否则连改密码都做不到。"""
    setup_account(client)
    authenticator = register_passkey(client)
    client.post("/api/auth/logout")
    for _ in range(5):
        client.post("/api/auth/password/login", json={"password": "wrong-password-x"})
    assert (await _only_user(db)).locked_until is not None

    login_with_passkey(client, authenticator)

    user = await _only_user(db)
    assert user.failed_login_count == 0
    assert user.locked_until is None


# ---------------- 修改密码 ----------------


def test_change_password_requires_current_password(client: TestClient) -> None:
    setup_account(client)

    response = client.post("/api/auth/password/change", json={"new_password": NEW_PASSWORD})

    assert response.status_code == 401
    assert response.json()["code"] == 20007


def test_change_password_rejects_wrong_current_password(client: TestClient) -> None:
    setup_account(client)

    response = client.post(
        "/api/auth/password/change",
        json={"new_password": NEW_PASSWORD, "current_password": "not-the-password"},
    )

    assert response.status_code == 401


def test_change_password_then_login_with_new_one(client: TestClient) -> None:
    setup_account(client)

    body = client.post(
        "/api/auth/password/change",
        json={"new_password": NEW_PASSWORD, "current_password": TEST_PASSWORD},
    ).json()
    assert body["code"] == 0

    client.post("/api/auth/logout")
    assert login_with_password(client, NEW_PASSWORD)["data"]["status"] == "authenticated"

    client.post("/api/auth/logout")
    assert login_with_password(client, TEST_PASSWORD)["code"] == 20007


def test_change_password_rejects_weak_new_password(client: TestClient) -> None:
    setup_account(client)

    response = client.post(
        "/api/auth/password/change",
        json={"new_password": "1234567890", "current_password": TEST_PASSWORD},
    )

    assert response.status_code == 400
    assert response.json()["code"] == 20008


def test_change_password_accepts_totp_instead_of_current_password(
    client: TestClient,
) -> None:
    """用 Passkey 登录的人可能想不起旧密码，给 TOTP 这条替代路径。"""
    _authenticator, secret, _codes = prepare_account(client)

    response = client.post(
        "/api/auth/password/change",
        json={"new_password": NEW_PASSWORD, "totp_code": pyotp.TOTP(secret).now()},
    )

    assert response.status_code == 200
    assert response.json()["code"] == 0


def test_change_password_rejects_wrong_totp(client: TestClient) -> None:
    """给了错的动态码不能当作「证明过身份」。"""
    prepare_account(client)

    response = client.post(
        "/api/auth/password/change",
        json={"new_password": NEW_PASSWORD, "totp_code": "000000"},
    )

    assert response.status_code == 401
    assert response.json()["code"] == 20002


async def test_change_password_keeps_current_session_and_drops_others(
    client: TestClient, db: AsyncSession
) -> None:
    """改密码后其它会话必须失效（密码可能已泄露），但当前设备不该被踢下线。"""
    setup_account(client)
    # 再登录一次，制造第二个会话；Cookie 里现在是第二个
    login_with_password(client)
    assert await _session_count(db) == 2

    body = client.post(
        "/api/auth/password/change",
        json={"new_password": NEW_PASSWORD, "current_password": TEST_PASSWORD},
    ).json()

    assert body["data"]["sessions_revoked"] == 1
    assert await _session_count(db) == 1
    assert client.get("/api/auth/me").status_code == 200


def test_me_reports_password_state(client: TestClient) -> None:
    setup_account(client)

    data = client.get("/api/auth/me").json()["data"]

    assert data["password_set"] is True
    assert data["password_changed_at"] is not None


def test_totp_still_works_after_password_change(client: TestClient) -> None:
    """改密码不应影响 TOTP——两条腿互不干扰。"""
    _authenticator, _secret, _codes = prepare_account(client)

    client.post(
        "/api/auth/password/change",
        json={"new_password": NEW_PASSWORD, "current_password": TEST_PASSWORD},
    )
    client.post("/api/auth/logout")

    body = login_with_password(client, NEW_PASSWORD)

    assert body["data"]["status"] == "totp_required"


def test_bind_totp_still_returns_recovery_codes(client: TestClient) -> None:
    setup_account(client)

    _secret, codes = bind_totp(client)

    assert len(codes) == 8


def test_change_password_rotates_current_session_token(client: TestClient) -> None:
    """改密码后当前会话仍保持登录，但旧 Cookie token 必须立即失效。"""
    setup_account(client)
    old_cookie = client.cookies.get("qingci_session")
    assert old_cookie

    resp = client.post(
        "/api/auth/password/change",
        json={"new_password": NEW_PASSWORD, "current_password": TEST_PASSWORD},
    )
    assert resp.status_code == 200
    new_cookie = client.cookies.get("qingci_session")
    assert new_cookie and new_cookie != old_cookie
    assert client.get("/api/auth/me").status_code == 200

    # 拿旧 Cookie 重放必须被拒（先清 jar，避免 httpx 保留带 domain 的新 Cookie）
    client.cookies.clear()
    client.cookies.set("qingci_session", old_cookie)
    assert client.get("/api/auth/me").status_code == 401


async def test_session_expires_after_absolute_max_age(client: TestClient, db: AsyncSession) -> None:
    """即使在有效期内，超过 SESSION_MAX_AGE_DAYS 绝对上限也必须强制失效。"""
    from datetime import timedelta

    from app.core.config import settings
    from app.core.utils import utc_now_naive

    setup_account(client)
    row = (await db.execute(select(SessionModel))).scalar_one()
    row.created_at = utc_now_naive() - timedelta(days=settings.SESSION_MAX_AGE_DAYS + 1)
    row.expires_at = utc_now_naive() + timedelta(days=settings.SESSION_EXPIRE_DAYS)
    await db.commit()

    assert client.get("/api/auth/me").status_code == 401
