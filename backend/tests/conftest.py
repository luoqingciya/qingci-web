"""pytest 公共夹具。

在导入应用前补齐必填环境变量，保证没有 ``.env`` 的环境（如 CI）也能运行测试。
``os.environ`` 的优先级高于 ``.env``，本地存在 ``.env`` 时仍以文件为准。
"""

from __future__ import annotations

import os

os.environ.setdefault("APP_ENV", "development")
os.environ.setdefault("SECRET_KEY", "test-secret-key-0123456789abcdef")
os.environ.setdefault("DATABASE_URL", "mysql+asyncmy://test:test@127.0.0.1:3306/qingci_web_test")
os.environ.setdefault("RP_ID", "localhost")
os.environ.setdefault("RP_ORIGIN", "http://localhost:5173")
os.environ.setdefault("FERNET_KEY", "OwWohHO7AW8hfA0TK6RM8Z_SmJuXkTTjaT14RLqUzB4=")
os.environ.setdefault("MEILI_MASTER_KEY", "test-meili-master-key")
os.environ.setdefault("SITE_DOMAIN", "localhost:5173")

import pytest
from fastapi.testclient import TestClient

from app.main import create_app


@pytest.fixture(scope="session")
def client() -> TestClient:
    """真实应用的测试客户端（触发 lifespan）。"""
    with TestClient(create_app()) as test_client:
        yield test_client
