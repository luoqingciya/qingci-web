"""与 Rust 共用无效请求。逐个校验模型，只初始化一次账号验证兼容路由的错误映射。"""

from __future__ import annotations

import json
from pathlib import Path

import pytest
from fastapi.testclient import TestClient
from pydantic import ValidationError

from app.modules.home.schemas import SiteConfigUpdate
from app.modules.share.schemas import ShareCreate
from tests.auth_helpers import setup_account

FIXTURES = Path(__file__).resolve().parents[1] / "gateway/tests/fixtures"
CASES = json.loads((FIXTURES / "invalid_public_content.json").read_text(encoding="utf-8"))


@pytest.mark.parametrize("case", CASES["home"])
def test_invalid_site_config(case: str) -> None:
    with pytest.raises(ValidationError):
        SiteConfigUpdate.model_validate(CASES["home"][case])


@pytest.mark.parametrize("case", CASES["share"])
def test_invalid_share(case: str) -> None:
    with pytest.raises(ValidationError):
        ShareCreate.model_validate(CASES["share"][case])


def test_compatibility_routes_reject_invalid_content(client: TestClient) -> None:
    setup_account(client)
    for group, send, path in (
        ("home", client.put, "/api/home/config"),
        ("share", client.post, "/api/share/admin/shares"),
    ):
        for case, payload in CASES[group].items():
            response = send(path, json=payload)
            assert response.status_code == 400, case
            assert response.json()["code"] == 10001, case
