"""全局异常处理器。

把业务异常、请求校验异常、HTTP 异常与未捕获异常统一转换为
``{code, message, data, detail}`` 结构（规划书 3.1）。
"""

from __future__ import annotations

from typing import Any

from fastapi import FastAPI, Request
from fastapi.exceptions import RequestValidationError
from fastapi.responses import JSONResponse
from loguru import logger
from starlette.exceptions import HTTPException as StarletteHTTPException

from app.core.config import settings
from app.core.errors import BizError, ErrorCode, default_message
from app.core.response import fail

# HTTP 状态码 → 通用业务错误码
_HTTP_STATUS_TO_CODE: dict[int, int] = {
    400: ErrorCode.PARAM_INVALID,
    401: ErrorCode.UNAUTHENTICATED,
    403: ErrorCode.FORBIDDEN,
    404: ErrorCode.RESOURCE_NOT_FOUND,
    405: ErrorCode.METHOD_NOT_ALLOWED,
    409: ErrorCode.EXAM_STATE_CONFLICT,
    429: ErrorCode.RATE_LIMITED,
}

_LOCATION_KEYS = {"body", "query", "path", "header", "cookie"}

# Starlette 内置的英文兜底文案：命中时改用本项目的默认中文文案
_GENERIC_HTTP_DETAILS = {
    "Bad Request",
    "Unauthorized",
    "Forbidden",
    "Not Found",
    "Method Not Allowed",
    "Internal Server Error",
}


def _json(status_code: int, body: dict[str, Any]) -> JSONResponse:
    return JSONResponse(status_code=status_code, content=body)


def _validation_detail(exc: RequestValidationError) -> dict[str, str]:
    """把 pydantic 校验错误压平成 ``{字段: 原因}``。"""
    detail: dict[str, str] = {}
    for error in exc.errors():
        parts = [str(part) for part in error.get("loc", ()) if part not in _LOCATION_KEYS]
        detail[".".join(parts) or "request"] = str(error.get("msg", "取值不合法"))
    return detail


def _detail_or_none(detail: Any) -> Any:
    """按配置决定是否输出 ``detail``。

    规划书 3.1：``detail`` 可选，生产环境可关闭。校验错误里的字段名与原因
    对攻击者是有用的信息（能推断出内部字段结构），因此生产环境默认不输出；
    服务端日志里仍然记全，排障不受影响。
    """
    return detail if settings.expose_error_detail else None


def register_exception_handlers(app: FastAPI) -> None:
    """在应用上注册全部异常处理器。"""

    @app.exception_handler(BizError)
    async def _handle_biz_error(request: Request, exc: BizError) -> JSONResponse:
        logger.warning(
            "业务异常 {} {} -> [{}] {} detail={}",
            request.method,
            request.url.path,
            exc.code,
            exc.message,
            exc.detail,
        )
        return _json(exc.http_status, fail(exc.code, exc.message, _detail_or_none(exc.detail)))

    @app.exception_handler(RequestValidationError)
    async def _handle_validation_error(
        request: Request, exc: RequestValidationError
    ) -> JSONResponse:
        detail = _validation_detail(exc)
        logger.info("参数校验失败 {} {} -> {}", request.method, request.url.path, detail)
        return _json(
            400,
            fail(
                ErrorCode.PARAM_INVALID,
                default_message(ErrorCode.PARAM_INVALID),
                _detail_or_none(detail),
            ),
        )

    @app.exception_handler(StarletteHTTPException)
    async def _handle_http_error(request: Request, exc: StarletteHTTPException) -> JSONResponse:
        code = _HTTP_STATUS_TO_CODE.get(exc.status_code, ErrorCode.INTERNAL_ERROR)
        detail = exc.detail
        if isinstance(detail, str) and detail not in _GENERIC_HTTP_DETAILS:
            message = detail
        else:
            message = default_message(code)
        return _json(exc.status_code, fail(code, message))

    @app.exception_handler(Exception)
    async def _handle_unexpected_error(request: Request, exc: Exception) -> JSONResponse:
        logger.exception("未捕获异常 {} {} -> {}", request.method, request.url.path, exc)
        return _json(500, fail(ErrorCode.INTERNAL_ERROR, default_message(ErrorCode.INTERNAL_ERROR)))
