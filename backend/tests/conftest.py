"""pytest 公共夹具。

测试使用**独立数据库** ``qingci_web_test``：在导入应用之前把 ``DATABASE_URL``
指向该库，因此应用自身的引擎就落在测试库上，无需覆盖依赖注入——测的是真实装配。

安全约束：本文件**无条件覆盖** ``DATABASE_URL``，确保测试永远不会写到开发库。
如需指向别的库，设置环境变量 ``TEST_DATABASE_URL``。
"""

from __future__ import annotations

import asyncio
import os
import shutil
from collections.abc import Generator
from pathlib import Path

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
    from sqlalchemy.engine import make_url

    env_file = BACKEND_DIR / ".env"
    raw = dotenv_values(env_file) if env_file.exists() else {}
    base = os.environ.get("DATABASE_URL") or raw.get("DATABASE_URL")
    if not base:
        return FALLBACK_URL
    # render_as_string 会重新做百分号转义，密码中的 @ 不会破坏 DSN
    return make_url(base).set(database=TEST_DB_NAME).render_as_string(hide_password=False)


os.environ["DATABASE_URL"] = _resolve_test_url()

# 上传目录也指向测试专用目录，避免把测试图片写进真实的 backend/uploads。
# 与 DATABASE_URL 同理：os.environ 优先级高于 .env，因此这里必须显式覆盖。
TEST_UPLOAD_DIR = BACKEND_DIR / ".pytest_uploads"
os.environ["UPLOAD_DIR"] = str(TEST_UPLOAD_DIR)
TEST_CERT_DIR = BACKEND_DIR / ".pytest_certs"
os.environ["CERT_DIR"] = str(TEST_CERT_DIR)

import pytest  # noqa: E402
import pytest_asyncio  # noqa: E402
from fastapi.testclient import TestClient  # noqa: E402
from sqlalchemy import text  # noqa: E402
from sqlalchemy.ext.asyncio import (  # noqa: E402
    AsyncSession,
    async_sessionmaker,
    create_async_engine,
)
from sqlalchemy.pool import NullPool  # noqa: E402

from app.core.cache import clear_all_caches  # noqa: E402
from app.core.database import Base  # noqa: E402
from app.main import create_app  # noqa: E402
from app.modules.search.provider import set_provider_override  # noqa: E402
from tests.search_helpers import FakeSearchProvider  # noqa: E402

TEST_URL = os.environ["DATABASE_URL"]


def new_test_engine():
    """测试专用的独立引擎。

    一律 ``NullPool``：避免连接在 pytest-asyncio 的测试事件循环与 TestClient
    内部的事件循环之间被复用。
    """
    return create_async_engine(TEST_URL, poolclass=NullPool)


def _create_schema_sync() -> None:
    async def _job() -> None:
        engine = new_test_engine()
        async with engine.begin() as conn:
            await conn.run_sync(Base.metadata.drop_all)
            await conn.run_sync(Base.metadata.create_all)
        await engine.dispose()

    asyncio.run(_job())


@pytest.fixture(scope="session", autouse=True)
def _schema() -> None:
    """会话开始时重建测试库表结构与测试上传目录。

    用 ``create_all`` 而非 alembic：迁移链路由 ``alembic upgrade/downgrade``
    单独验证，这里只关心模型与业务行为。
    """
    _create_schema_sync()
    if TEST_UPLOAD_DIR.exists():
        shutil.rmtree(TEST_UPLOAD_DIR)
    TEST_UPLOAD_DIR.mkdir(parents=True, exist_ok=True)
    if TEST_CERT_DIR.exists():
        shutil.rmtree(TEST_CERT_DIR)
    TEST_CERT_DIR.mkdir(parents=True, exist_ok=True)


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


@pytest_asyncio.fixture(autouse=True)
async def _clean_tables() -> None:
    """每个测试前清空全部表与进程内缓存，保证用例相互独立。"""
    engine = new_test_engine()
    async with engine.begin() as conn:
        await conn.execute(text("SET FOREIGN_KEY_CHECKS = 0"))
        for table in reversed(Base.metadata.sorted_tables):
            await conn.execute(text(f"TRUNCATE TABLE `{table.name}`"))
        await conn.execute(text("SET FOREIGN_KEY_CHECKS = 1"))
    await engine.dispose()
    clear_all_caches()


@pytest.fixture(scope="session")
def client() -> TestClient:
    """真实应用的测试客户端（触发 lifespan）。

    会话级复用：TestClient 只有一个事件循环，应用引擎的连接池不会跨循环漂移。
    """
    with TestClient(create_app()) as test_client:
        yield test_client


@pytest_asyncio.fixture
async def db() -> AsyncSession:
    """独立异步会话，供直接调用 service / repository 的测试使用。"""
    engine = new_test_engine()
    factory = async_sessionmaker(engine, class_=AsyncSession, expire_on_commit=False)
    async with factory() as session:
        yield session
    await engine.dispose()
