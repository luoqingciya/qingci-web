"""pytest 公共夹具。

测试使用**独立数据库** ``qingci_web_test``：在导入应用之前把 ``DATABASE_URL``
指向该库，因此应用自身的引擎就落在测试库上，无需覆盖依赖注入——测的是真实装配。

安全约束：本文件**无条件覆盖** ``DATABASE_URL``，确保测试永远不会写到开发库。
如需指向别的库，设置环境变量 ``TEST_DATABASE_URL``。
"""

from __future__ import annotations

import os
import tempfile
from collections.abc import AsyncIterator, Generator
from functools import cache
from pathlib import Path

import pytest
import pytest_asyncio
from sqlalchemy import event
from sqlalchemy.engine import Engine, make_url

BACKEND_DIR = Path(__file__).resolve().parents[1]
TEST_DB_NAME = "qingci_web_test"
FALLBACK_URL = f"mysql+asyncmy://test:test@127.0.0.1:3306/{TEST_DB_NAME}"

# 必填环境变量兜底，保证没有 .env 的环境（CI）也能导入应用
os.environ.setdefault("APP_ENV", "development")
os.environ.setdefault("SECRET_KEY", "test-secret-key-0123456789abcdef")
os.environ.setdefault("RP_ID", "localhost")
os.environ.setdefault("RP_ORIGIN", "http://localhost:5173")
os.environ.setdefault("FERNET_KEY", "OwWohHO7AW8hfA0TK6RM8Z_SmJuXkTTjaT14RLqUzB4=")
os.environ.setdefault("MEILI_MASTER_KEY", "test-meili-master-key")
os.environ.setdefault("SITE_DOMAIN", "localhost:5173")
# 站点名：`config.py` 的默认值是中文「清辞」，而 `.env.example` / `.env.dev` 里是
# `qingci-web`。没有 .env 的环境（CI、本机首次跑测试）会拿到默认值，导致
# 「root 返回 site info」「TOTP issuer」两个用例莫名其妙地失败。
# 这里对齐**部署模板**的口径，而不是改断言——断言断的确实是线上实际值。
os.environ.setdefault("APP_NAME", "qingci-web")
# 验证器 App 里显示的发行方名称，同理（字段默认「清辞」，模板是 qingci-web）
os.environ.setdefault("TOTP_ISSUER", "qingci-web")


def _resolve_test_url() -> str:
    """复用 .env 里的连接串，只把库名换成测试库，避免凭据两处维护。"""
    if os.environ.get("TEST_DATABASE_URL"):
        return os.environ["TEST_DATABASE_URL"]

    from dotenv import dotenv_values

    env_file = BACKEND_DIR / ".env"
    raw = dotenv_values(env_file) if env_file.exists() else {}
    base = os.environ.get("DATABASE_URL") or raw.get("DATABASE_URL")
    if not base:
        return FALLBACK_URL
    # render_as_string 会重新做百分号转义，密码中的 @ 不会破坏 DSN
    return make_url(base).set(database=TEST_DB_NAME).render_as_string(hide_password=False)


def _worker_url(url: str, worker: str | None) -> str:
    if not worker:
        return url
    base = make_url(url)
    if not base.database or not worker.startswith("gw") or not worker[2:].isdigit():
        raise pytest.UsageError("并行测试需要独立的测试库和有效的 xdist worker ID")
    return base.set(database=f"{base.database}_{worker}").render_as_string(hide_password=False)


WORKER = os.environ.get("PYTEST_XDIST_WORKER")
TEST_URL = _worker_url(_resolve_test_url(), WORKER)
os.environ["DATABASE_URL"] = TEST_URL

# 在导入 settings 前隔离每个进程的文件及日志。上传目录的父目录也必须独立。
_workdir = tempfile.TemporaryDirectory(prefix=f"qingci-pytest-{WORKER or 'local'}-")
for key, name in (("UPLOAD_DIR", "uploads"), ("CERT_DIR", "certs"), ("LOG_DIR", "logs")):
    path = Path(_workdir.name) / name
    path.mkdir()
    os.environ[key] = str(path)

from fastapi.testclient import TestClient  # noqa: E402
from sqlalchemy.ext.asyncio import (  # noqa: E402
    AsyncConnection,
    AsyncSession,
    async_sessionmaker,
    create_async_engine,
)
from sqlalchemy.pool import NullPool  # noqa: E402

from app.core.cache import clear_all_caches  # noqa: E402
from app.core.database import Base  # noqa: E402
from app.main import create_app  # noqa: E402
from app.modules.search.provider import set_provider_override  # noqa: E402
from tests.bcrypt_helpers import fast_bcrypt as fast_bcrypt  # noqa: E402
from tests.search_helpers import FakeSearchProvider  # noqa: E402


def new_test_engine():
    """测试专用的独立引擎。

    一律 ``NullPool``：避免连接在 pytest-asyncio 的测试事件循环与 TestClient
    内部的事件循环之间被复用。
    """
    return create_async_engine(TEST_URL, poolclass=NullPool)


@pytest.hookimpl(tryfirst=True)
def pytest_collection_modifyitems(items: list[pytest.Item]) -> None:
    """基于完整夹具依赖树分类，支持 pytest -m no_db 和间接使用 client 的夹具。"""
    for item in items:
        if "_schema" not in getattr(item, "fixturenames", ()):
            item.add_marker(pytest.mark.no_db)


@pytest_asyncio.fixture(scope="session", loop_scope="session")
async def _schema() -> AsyncIterator[AsyncConnection]:
    """仅 MySQL 用例初始化表结构。每个 worker 的清理连接只在自己的会话循环内使用。"""
    engine = new_test_engine()
    try:
        async with engine.connect() as conn:
            async with conn.begin():
                await conn.run_sync(Base.metadata.drop_all)
                await conn.run_sync(Base.metadata.create_all)
            yield conn
    finally:
        await engine.dispose()


@cache
def _cleanup_plan() -> tuple[list[str], str]:
    tables = [table.name for table in reversed(Base.metadata.sorted_tables)]
    probe = "SELECT " + ", ".join(f"EXISTS (SELECT 1 FROM `{name}`)" for name in tables)
    return tables, probe


@pytest_asyncio.fixture(loop_scope="session")
async def _clean_tables(_schema: AsyncConnection) -> None:
    """测试会通过多个连接自行 commit。一次查询检查所有表，按外键反序只清有数据的表。"""
    tables, probe = _cleanup_plan()
    async with _schema.begin():
        occupied = (await _schema.exec_driver_sql(probe)).one()
        for name, has_rows in zip(tables, occupied, strict=True):
            if has_rows:
                await _schema.exec_driver_sql(f"DELETE FROM `{name}`")


def _reject_sql(*_args: object) -> None:
    pytest.fail("此测试缺少 MySQL 夹具，请显式依赖 db、client 或 _schema")


@pytest.fixture(autouse=True)
def _isolate_test(request: pytest.FixtureRequest) -> Generator[None]:
    clear_all_caches()
    if request.node.get_closest_marker("no_db") is not None:
        event.listen(Engine, "before_cursor_execute", _reject_sql)
        try:
            yield
        finally:
            event.remove(Engine, "before_cursor_execute", _reject_sql)
        return
    request.getfixturevalue("_clean_tables")
    if "client" in request.fixturenames:
        request.getfixturevalue("client").cookies.clear()
    yield


@pytest.fixture(autouse=True)
def search() -> Generator[FakeSearchProvider, None, None]:
    """默认注入内存假搜索引擎。

    两个理由：

    1. 测试不该依赖一个真实运行的 Meilisearch；
    2. 若不注入，博客/题目的写接口会真的去连 ``127.0.0.1:7700`` 并等超时，
       每个用例白等几秒，整个测试套件会慢到不可用。

    需要真实引擎的用例见 ``tests/test_search_meili.py``（默认跳过）。
    """
    provider = FakeSearchProvider()
    set_provider_override(provider)
    yield provider
    set_provider_override(None)


@pytest.fixture(scope="session")
def client(_schema: AsyncConnection) -> Generator[TestClient]:
    """真实应用的测试客户端（触发 lifespan）。

    会话级复用：TestClient 只有一个事件循环，应用引擎的连接池不会跨循环漂移。
    """
    with TestClient(create_app()) as test_client:
        yield test_client


@pytest_asyncio.fixture
async def db(_schema: AsyncConnection) -> AsyncIterator[AsyncSession]:
    """独立异步会话，供直接调用 service / repository 的测试使用。"""
    engine = new_test_engine()
    factory = async_sessionmaker(engine, class_=AsyncSession, expire_on_commit=False)
    async with factory() as session:
        yield session
    await engine.dispose()
