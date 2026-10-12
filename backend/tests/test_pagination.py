"""分页、排序、过滤参数测试（规划书 3.2）。"""

from __future__ import annotations

import pytest
from fastapi import FastAPI
from fastapi.testclient import TestClient

from app.core.dependencies import PageDep
from app.core.exceptions import register_exception_handlers
from app.core.pagination import MAX_PAGE_SIZE, PageParams, page_response
from app.core.response import ok


@pytest.fixture
def page_client() -> TestClient:
    app = FastAPI()
    register_exception_handlers(app)

    @app.get("/page")
    async def echo_page(params: PageDep) -> dict:
        return ok(
            {
                "page": params.page,
                "page_size": params.page_size,
                "order": params.order,
                "offset": params.offset,
                "limit": params.limit,
                "keyword": params.keyword,
            }
        )

    return TestClient(app)


def test_defaults(page_client: TestClient) -> None:
    data = page_client.get("/page").json()["data"]

    assert data["page"] == 1
    assert data["page_size"] == 20
    assert data["order"] == "desc"
    assert data["offset"] == 0
    assert data["limit"] == 20
    assert data["keyword"] is None


def test_page_size_is_clamped_to_max(page_client: TestClient) -> None:
    data = page_client.get("/page", params={"page_size": 500}).json()["data"]

    assert data["page_size"] == MAX_PAGE_SIZE


def test_offset_follows_page(page_client: TestClient) -> None:
    data = page_client.get("/page", params={"page": 3, "page_size": 15}).json()["data"]

    assert data["offset"] == 30


def test_page_must_be_positive(page_client: TestClient) -> None:
    response = page_client.get("/page", params={"page": 0})

    assert response.status_code == 400
    assert response.json()["code"] == 10001


def test_invalid_order_is_rejected(page_client: TestClient) -> None:
    response = page_client.get("/page", params={"order": "sideways"})

    assert response.status_code == 400
    assert response.json()["code"] == 10001


def test_keyword_is_trimmed(page_client: TestClient) -> None:
    data = page_client.get("/page", params={"keyword": "  FastAPI  "}).json()["data"]

    assert data["keyword"] == "FastAPI"


def test_blank_keyword_becomes_none(page_client: TestClient) -> None:
    data = page_client.get("/page", params={"keyword": "   "}).json()["data"]

    assert data["keyword"] is None


def test_sort_by_falls_back_when_not_whitelisted() -> None:
    params = PageParams(sort_by="evil_column", order="asc")

    assert params.resolve_sort({"created_at", "title"}, "created_at") == ("created_at", "asc")


def test_sort_by_respected_when_whitelisted() -> None:
    params = PageParams(sort_by="title", order="asc")

    assert params.resolve_sort(["created_at", "title"], "created_at") == ("title", "asc")


def test_page_response_shape() -> None:
    body = page_response(["a", "b"], 128, PageParams(page=1, page_size=20))

    assert body == {
        "code": 0,
        "message": "ok",
        "data": {"items": ["a", "b"], "total": 128, "page": 1, "page_size": 20},
    }
