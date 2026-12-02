"""统一响应格式（规划书 3.1）。

成功::

    {"code": 0, "message": "ok", "data": {...}}

失败::

    {"code": 40001, "message": "参数校验失败", "data": null, "detail": {...}}

说明：``data`` 恒存在，失败时为 ``null``；``detail`` 仅在有值时输出，
生产环境（``APP_ENV=production``）默认不输出，避免泄漏内部结构。
"""

from __future__ import annotations

from typing import Any, Generic, TypeVar

from pydantic import BaseModel

from app.core.config import settings

T = TypeVar("T")

SUCCESS_CODE = 0
SUCCESS_MESSAGE = "ok"


def ok(data: Any = None, message: str = SUCCESS_MESSAGE) -> dict[str, Any]:
    """构造成功响应体。"""
    return {"code": SUCCESS_CODE, "message": message, "data": data}


def fail(code: int, message: str, detail: Any = None) -> dict[str, Any]:
    """构造失败响应体。

    ``detail`` 是否输出由 ``settings.expose_error_detail`` 决定——早期实现写成
    ``not settings.is_production``，导致 ``EXPOSE_ERROR_DETAIL`` 环境变量失效。
    """
    body: dict[str, Any] = {"code": int(code), "message": message, "data": None}
    if detail is not None and settings.expose_error_detail:
        body["detail"] = detail
    return body


class ApiResponse(BaseModel, Generic[T]):
    """统一响应体的类型化模型，供 OpenAPI 文档声明 ``response_model`` 使用。"""

    code: int = SUCCESS_CODE
    message: str = SUCCESS_MESSAGE
    data: T | None = None
