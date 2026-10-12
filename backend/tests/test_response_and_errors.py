"""统一响应格式与全局异常处理器测试（规划书 3.1）。"""

from __future__ import annotations

import pytest
from fastapi import FastAPI
from fastapi.testclient import TestClient

from app.core.errors import BizError, ErrorCode, http_status_for
from app.core.exceptions import register_exception_handlers
from app.core.response import fail, ok


@pytest.fixture
def error_app() -> FastAPI:
    """一个挂载了异常处理器的最小应用，用于隔离测试错误结构。"""
    app = FastAPI()
    register_exception_handlers(app)

    @app.get("/biz")
    async def raise_biz() -> None:
        raise BizError(ErrorCode.POST_NOT_FOUND)

    @app.get("/biz-with-detail")
    async def raise_biz_with_detail() -> None:
        raise BizError(ErrorCode.PARAM_INVALID, "标题不能为空", detail={"title": "不能为空"})

    @app.get("/need-int")
    async def need_int(n: int) -> dict[str, int]:
        return {"n": n}

    @app.get("/boom")
    async def boom() -> None:
        raise RuntimeError("模拟未捕获异常")

    return app


@pytest.fixture
def error_client(error_app: FastAPI) -> TestClient:
    return TestClient(error_app)


@pytest.fixture
def lenient_client(error_app: FastAPI) -> TestClient:
    """不向上抛服务端异常的客户端，用于断言 500 响应体。"""
    return TestClient(error_app, raise_server_exceptions=False)


def test_ok_builder_shape() -> None:
    assert ok({"a": 1}) == {"code": 0, "message": "ok", "data": {"a": 1}}
    assert ok() == {"code": 0, "message": "ok", "data": None}


def test_fail_builder_includes_detail_in_development() -> None:
    body = fail(ErrorCode.PARAM_INVALID, "参数校验失败", detail={"field": "page"})

    assert body["code"] == 10001
    assert body["message"] == "参数校验失败"
    assert body["data"] is None
    assert body["detail"] == {"field": "page"}


def test_fail_builder_omits_detail_when_absent() -> None:
    assert "detail" not in fail(ErrorCode.POST_NOT_FOUND, "文章不存在")


def test_biz_error_uses_default_message_and_status() -> None:
    error = BizError(ErrorCode.EXAM_PARTICIPANT_NOT_FOUND)

    assert error.code == 33002
    assert error.message == "考生不在名单"
    assert error.http_status == 404


def test_http_status_mapping_by_segment() -> None:
    assert http_status_for(ErrorCode.OK) == 200
    assert http_status_for(ErrorCode.PARAM_INVALID) == 400
    assert http_status_for(ErrorCode.UNAUTHENTICATED) == 401
    assert http_status_for(ErrorCode.FORBIDDEN) == 403
    assert http_status_for(ErrorCode.RESOURCE_NOT_FOUND) == 404
    assert http_status_for(ErrorCode.EXAM_TOKEN_CONFLICT) == 409
    assert http_status_for(ErrorCode.SEARCH_UNAVAILABLE) == 503
    assert http_status_for(ErrorCode.INTERNAL_ERROR) == 500
    # 显式覆盖优先于段位回退
    assert http_status_for(ErrorCode.EXAM_NOT_FOUND) == 404
    assert http_status_for(ErrorCode.EXAM_NOT_STARTED) == 403
    assert http_status_for(ErrorCode.EXAM_IMPORT_INVALID) == 400


def test_http_status_falls_back_by_segment_for_undefined_codes() -> None:
    """未在覆盖表里的业务码按段位回退，保证新增错误码不会漏配。"""
    assert http_status_for(10500 + 1) == 400  # 通用段
    assert http_status_for(20600) == 401  # 认证段
    assert http_status_for(30500) == 400  # 博客段
    assert http_status_for(33999) == 400  # 考试段
    assert http_status_for(34999) == 400  # 搜索段
    assert http_status_for(99999) == 500  # 未定义段位


def test_biz_error_handler(error_client: TestClient) -> None:
    response = error_client.get("/biz")

    assert response.status_code == 404
    assert response.json() == {
        "code": 30001,
        "message": "文章不存在",
        "data": None,
    }


def test_biz_error_handler_keeps_detail(error_client: TestClient) -> None:
    body = error_client.get("/biz-with-detail").json()

    assert body["code"] == 10001
    assert body["detail"] == {"title": "不能为空"}


def test_validation_error_handler(error_client: TestClient) -> None:
    response = error_client.get("/need-int")

    assert response.status_code == 400
    body = response.json()
    assert body["code"] == 10001
    assert body["message"] == "参数校验失败"
    assert "n" in body["detail"]


def test_unknown_route_returns_not_found_code(client: TestClient) -> None:
    response = client.get("/api/definitely-not-exist")

    assert response.status_code == 404
    body = response.json()
    assert body["code"] == 10002
    # 不应泄漏 Starlette 的英文兜底文案
    assert body["message"] == "资源不存在"


def test_unhandled_exception_returns_500_envelope(lenient_client: TestClient) -> None:
    response = lenient_client.get("/boom")

    assert response.status_code == 500
    body = response.json()
    assert body["code"] == 10500
    assert body["message"] == "服务端错误"
