"""服务器端运维命令（app.cli）。

这条路径是「忘记密码 + Passkey 全丢」时的最后一道门，必须真的跑一遍——
不能只验证「函数存在」。这里直接调用 ``app.cli.run``。

注入 NullPool 会话工厂的原因：应用默认的全局引擎带连接池，而每次调用
``asyncio.run`` 都会新建事件循环，池里的连接属于上一个循环，复用会抛
``got Future attached to a different loop``。生产环境是独立进程，不存在这个问题。
"""

from __future__ import annotations

import io
import os
from collections.abc import AsyncIterator

import pyotp
import pytest
import pytest_asyncio
from fastapi.testclient import TestClient
from sqlalchemy import func, select
from sqlalchemy.ext.asyncio import AsyncConnection, AsyncSession, async_sessionmaker
from sqlalchemy.pool import NullPool

from app.cli import run
from app.modules.auth.models import Session as SessionModel
from app.modules.auth.models import User
from tests.auth_helpers import (
    TEST_PASSWORD,
    bind_totp,
    login_with_password,
    register_passkey,
    setup_account,
)

RESET_PASSWORD = "qingci-reset-2026"

# conftest 在导入应用之前就把 DATABASE_URL 指到了测试库
TEST_URL = os.environ["DATABASE_URL"]


@pytest_asyncio.fixture
async def cli_session_factory(
    _schema: AsyncConnection,
) -> AsyncIterator[async_sessionmaker[AsyncSession]]:
    from sqlalchemy.ext.asyncio import create_async_engine

    engine = create_async_engine(TEST_URL, poolclass=NullPool)
    factory = async_sessionmaker(engine, class_=AsyncSession, expire_on_commit=False)
    yield factory
    await engine.dispose()


async def _only_user(db: AsyncSession) -> User:
    # 结束事务以看到 CLI 那边已提交的变更（InnoDB REPEATABLE READ 会读到旧快照）
    await db.rollback()
    return (await db.execute(select(User).order_by(User.id).limit(1))).scalar_one()


async def _session_count(db: AsyncSession) -> int:
    await db.rollback()
    return int((await db.execute(select(func.count()).select_from(SessionModel))).scalar_one())


def _feed_stdin(monkeypatch: pytest.MonkeyPatch, value: str) -> None:
    monkeypatch.setattr("sys.stdin", io.StringIO(value + "\n"))


async def test_reset_password_changes_it(
    client: TestClient,
    monkeypatch: pytest.MonkeyPatch,
    cli_session_factory: async_sessionmaker[AsyncSession],
) -> None:
    setup_account(client)
    client.post("/api/auth/logout")
    _feed_stdin(monkeypatch, RESET_PASSWORD)

    assert await run(["reset-password", "--stdin"], session_factory=cli_session_factory) == 0

    assert login_with_password(client, RESET_PASSWORD)["data"]["status"] == "authenticated"


async def test_reset_password_rejects_weak_password(
    client: TestClient,
    monkeypatch: pytest.MonkeyPatch,
    cli_session_factory: async_sessionmaker[AsyncSession],
) -> None:
    setup_account(client)
    _feed_stdin(monkeypatch, "password123")

    with pytest.raises(SystemExit, match="弱口令"):
        await run(["reset-password", "--stdin"], session_factory=cli_session_factory)


async def test_reset_password_revokes_sessions(
    client: TestClient,
    db: AsyncSession,
    monkeypatch: pytest.MonkeyPatch,
    cli_session_factory: async_sessionmaker[AsyncSession],
) -> None:
    """密码重置后所有会话必须失效——否则旧密码的持有者还能继续用。"""
    setup_account(client)
    assert await _session_count(db) == 1

    _feed_stdin(monkeypatch, RESET_PASSWORD)
    await run(["reset-password", "--stdin"], session_factory=cli_session_factory)

    assert await _session_count(db) == 0
    assert client.get("/api/auth/me").status_code == 401


async def test_reset_password_clears_lock(
    client: TestClient,
    db: AsyncSession,
    monkeypatch: pytest.MonkeyPatch,
    cli_session_factory: async_sessionmaker[AsyncSession],
) -> None:
    """改完密码却仍被锁着会让人以为没生效，所以必须一并解锁。"""
    setup_account(client)
    client.post("/api/auth/logout")
    for _ in range(5):
        client.post("/api/auth/password/login", json={"password": "wrong-password-x"})
    assert (await _only_user(db)).locked_until is not None

    _feed_stdin(monkeypatch, RESET_PASSWORD)
    await run(["reset-password", "--stdin"], session_factory=cli_session_factory)

    user = await _only_user(db)
    assert user.locked_until is None
    assert user.failed_login_count == 0
    assert login_with_password(client, RESET_PASSWORD)["data"]["status"] == "authenticated"


async def test_reset_password_keeps_passkey_and_totp(
    client: TestClient,
    monkeypatch: pytest.MonkeyPatch,
    cli_session_factory: async_sessionmaker[AsyncSession],
) -> None:
    """重置密码不该影响另外两条腿：Passkey 仍在、TOTP 仍要求。

    会话会被重置动作全部作废（预期行为），所以这里用新密码 + TOTP
    重新登录一次，顺带把「密码路径仍强制第二因子」也验了。
    """
    setup_account(client)
    register_passkey(client)
    _secret, _codes = bind_totp(client)

    _feed_stdin(monkeypatch, RESET_PASSWORD)
    await run(["reset-password", "--stdin"], session_factory=cli_session_factory)

    client.post("/api/auth/logout")
    body = login_with_password(client, RESET_PASSWORD)
    assert body["data"]["status"] == "totp_required"

    client.post(
        "/api/auth/totp/verify",
        json={"pending_token": body["data"]["pending_token"], "code": pyotp.TOTP(_secret).now()},
    )
    state = client.get("/api/auth/me").json()["data"]
    assert state["passkey_count"] == 1
    assert state["totp_enabled"] is True


async def test_unlock_clears_lock(
    client: TestClient,
    db: AsyncSession,
    cli_session_factory: async_sessionmaker[AsyncSession],
) -> None:
    setup_account(client)
    client.post("/api/auth/logout")
    for _ in range(5):
        client.post("/api/auth/password/login", json={"password": "wrong-password-x"})
    assert (await _only_user(db)).locked_until is not None

    assert await run(["unlock"], session_factory=cli_session_factory) == 0

    assert (await _only_user(db)).locked_until is None
    # 密码没变，仍能用原密码登录
    assert login_with_password(client, TEST_PASSWORD)["data"]["status"] == "authenticated"


async def test_status_reports_account_state(
    client: TestClient,
    capsys: pytest.CaptureFixture[str],
    cli_session_factory: async_sessionmaker[AsyncSession],
) -> None:
    setup_account(client)

    assert await run(["status"], session_factory=cli_session_factory) == 0

    output = capsys.readouterr().out
    assert "qingci" in output
    assert "密码            已设置" in output
    assert "Passkey         0 枚" in output


async def test_status_on_empty_database_exits_with_message(
    cli_session_factory: async_sessionmaker[AsyncSession],
) -> None:
    with pytest.raises(SystemExit, match="users 表为空"):
        await run(["status"], session_factory=cli_session_factory)
