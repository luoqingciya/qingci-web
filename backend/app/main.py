"""FastAPI 应用入口。

本地启动::

    cd backend
    .venv/Scripts/python -m uvicorn app.main:app --reload --port 8000

生产启动见 ``manager.sh``。
"""

from __future__ import annotations

from collections.abc import AsyncGenerator
from contextlib import asynccontextmanager
from typing import Any

from fastapi import FastAPI, Response
from fastapi.middleware.cors import CORSMiddleware
from fastapi.responses import JSONResponse
from fastapi.staticfiles import StaticFiles
from loguru import logger
from starlette.datastructures import MutableHeaders

from app import __version__
from app.core.accel import accel_info, start_server_history_sampler
from app.core.config import settings
from app.core.csrf import SameOriginWriteMiddleware
from app.core.database import check_database, dispose_engine
from app.core.errors import BizError, ErrorCode
from app.core.exceptions import register_exception_handlers
from app.core.logging import setup_logging
from app.core.maintenance import start_maintenance_scheduler, stop_maintenance_scheduler
from app.core.response import fail, ok
from app.core.utils import to_iso8601, utc_now
from app.modules import ROOT_ROUTERS, ROUTERS
from app.modules.backup.scheduler import start_backup_scheduler, stop_backup_scheduler
from app.modules.ops.scheduler import start_ops_scheduler, stop_ops_scheduler
from app.modules.search.provider import close_provider as close_search_provider
from app.modules.ssl.scheduler import start_ssl_scheduler, stop_ssl_scheduler
from app.modules.workspace.ai import close_provider as close_ai_provider

API_PREFIX = "/api"

UPLOADS_CSP = "default-src 'none'; style-src 'unsafe-inline'; sandbox"
UPLOADS_NOSNIFF = "nosniff"


class UploadsStaticHeadersMiddleware:
    """给 ``/uploads`` 静态响应附加 CSP 与 nosniff 头。

    上传目录里可能有 SVG（浏览器按文档解析，内嵌脚本会在站点 origin 上执行）。
    上传侧已在 :func:`app.modules.upload.service._sanitize_svg` 剥掉脚本载体，
    这里再加两层兜底：``sandbox`` 指令让静态目录内的任何文档都无法执行脚本；
    ``X-Content-Type-Options: nosniff`` 禁止浏览器对响应做 MIME 嗅探
    （防止把上传内容猜成 HTML/脚本执行）。
    生产环境 OpenResty 直服 /uploads 时不会经过本中间件，需在 nginx 配置里
    对 ``location /uploads/`` 加同款响应头（模板已自带）。
    """

    def __init__(self, app: Any) -> None:
        self.app = app

    async def __call__(self, scope: Any, receive: Any, send: Any) -> None:
        if scope["type"] != "http":
            await self.app(scope, receive, send)
            return

        # 规范化分段，防止 `/uploads//proctor/...` 或 `/uploads/x/../proctor/...` 绕过拦截路由
        segments = [seg for seg in scope["path"].split("/") if seg and seg != "."]
        if not segments or segments[0] != "uploads":
            await self.app(scope, receive, send)
            return
        if ".." in segments or (len(segments) >= 2 and segments[1] == "proctor"):
            resp = JSONResponse(
                status_code=404,
                content=fail(int(ErrorCode.RESOURCE_NOT_FOUND), "抓拍图片需通过监控接口鉴权访问"),
            )
            await resp(scope, receive, send)
            return

        async def send_with_headers(message: Any) -> None:
            if message["type"] == "http.response.start":
                message.setdefault("headers", [])
                headers = MutableHeaders(scope=message)
                headers["Content-Security-Policy"] = UPLOADS_CSP
                headers["X-Content-Type-Options"] = UPLOADS_NOSNIFF
            await send(message)

        await self.app(scope, receive, send_with_headers)


@asynccontextmanager
async def lifespan(app: FastAPI) -> AsyncGenerator[None, None]:
    """应用生命周期：启动时初始化日志，退出时释放连接池。"""
    setup_logging()
    logger.info(
        "{} 启动完成 | env={} version={}",
        settings.APP_NAME,
        settings.APP_ENV,
        __version__,
    )
    start_server_history_sampler()
    try:
        from app.core.database import SessionLocal
        from app.core.runtime_settings import refresh_runtime_settings

        async with SessionLocal() as _db:
            await refresh_runtime_settings(_db)
    except Exception:
        pass
    start_maintenance_scheduler()
    start_backup_scheduler()
    start_ssl_scheduler()
    start_ops_scheduler()
    yield
    # 搜索与 AI 均是可选依赖：未启用时 close_* 为空操作
    await stop_ops_scheduler()
    await stop_ssl_scheduler()
    await stop_backup_scheduler()
    await stop_maintenance_scheduler()
    await close_ai_provider()
    await close_search_provider()
    await dispose_engine()
    logger.info("{} 已停止", settings.APP_NAME)


def create_app() -> FastAPI:
    """构建 FastAPI 应用。"""
    # 接口文档在生产默认关闭：完整的 schema 相当于一份免费的内部结构说明。
    # 需要时用 API_DOCS_ENABLED=true 打开。
    docs_enabled = settings.api_docs_enabled
    app = FastAPI(
        title=f"{settings.APP_NAME} API",
        version=__version__,
        description=(
            "qingci-web 后端 API。\n\n"
            "统一响应格式：`{code, message, data}`，失败时 `data` 为 `null`。"
        ),
        lifespan=lifespan,
        docs_url="/docs" if docs_enabled else None,
        redoc_url=None,
        openapi_url="/openapi.json" if docs_enabled else None,
    )

    # 中间件顺序：后 add 的更靠外层。CORS 放最外层，保证错误响应（含下面的
    # CSRF 403）也能带上跨源头，否则浏览器只会给一个看不懂的 CORS 报错。
    #
    # 同站跨子域 CSRF：SameSite=Lax 挡不住 www/blog/exam → admin 的跨子域写请求
    app.add_middleware(SameOriginWriteMiddleware)
    app.add_middleware(UploadsStaticHeadersMiddleware)
    app.add_middleware(
        CORSMiddleware,
        allow_origins=settings.cors_origin_list,
        # Cookie 鉴权下 ``allow_origins=["*"]`` 会被浏览器直接忽略，必须列白名单；
        # 生产环境应让 CORS_ORIGINS 留空——各子域都经 OpenResty 同域反代 /api/，
        # 浏览器视角下永远是同源请求，根本不需要 CORS。
        allow_credentials=True,
        allow_methods=["GET", "POST", "PUT", "PATCH", "DELETE", "OPTIONS"],
        allow_headers=["Content-Type", "Accept"],
    )

    register_exception_handlers(app)

    for router in ROUTERS:
        app.include_router(router, prefix=API_PREFIX)

    # sitemap.xml / robots.txt / feed.xml 这类根资源不加 /api 前缀
    for router in ROOT_ROUTERS:
        app.include_router(router)

    # 开发环境由应用直接服务 /uploads；生产由 1Panel OpenResty 直服同名路径（性能更好），
    # 若 OpenResty 已配置静态目录，该挂载不会生效也不会冲突。
    settings.upload_path.mkdir(parents=True, exist_ok=True)

    # 抓拍含考生屏幕内容，必须鉴权访问（规划书 11.5 隐私条款）。
    # 静态挂载在路由表中排在后面，因此这里先注册一条拦截路由，
    # 让 /uploads/proctor/** 的直连请求一律 404，只能走
    # GET /api/exam/proctor/snapshots/{id}/file。
    # 生产环境 OpenResty 直服 /uploads，需同步配置
    # `location ^~ /uploads/proctor/ { return 404; }`（见 docs/dev-guide.md）。
    @app.api_route(
        "/uploads/proctor/{rest:path}",
        methods=["GET", "HEAD"],
        include_in_schema=False,
        tags=["upload"],
    )
    async def block_proctor_static(rest: str) -> dict[str, Any]:
        raise BizError(ErrorCode.RESOURCE_NOT_FOUND, "抓拍图片需通过监控接口鉴权访问")

    app.mount(
        "/uploads",
        StaticFiles(directory=str(settings.upload_path)),
        name="uploads",
    )

    @app.get("/", tags=["system"], summary="服务信息")
    async def root() -> dict[str, Any]:
        return ok(
            {
                "app": settings.APP_NAME,
                "version": __version__,
                "env": settings.APP_ENV,
                "docs": "/docs",
            }
        )

    @app.get(f"{API_PREFIX}/health", tags=["system"], summary="健康检查（不访问数据库）")
    async def health() -> dict[str, Any]:
        return ok(
            {
                "status": "ok",
                "app": settings.APP_NAME,
                "version": __version__,
                "env": settings.APP_ENV,
                "accel": accel_info(),
                "time": to_iso8601(utc_now()),
            }
        )

    @app.get(f"{API_PREFIX}/health/db", tags=["system"], summary="数据库连通性检查")
    async def health_db(response: Response) -> dict[str, Any]:
        available, detail = await check_database()
        # 宕机必须返回 503：探针通常是 ``curl -f``，200 会被判成健康，
        # 故障期间流量继续打进来，排障时也看不出异常。
        if not available:
            response.status_code = 503
        return ok(
            {
                "status": "ok" if available else "error",
                "database": "up" if available else "down",
                # 异常原文含 MySQL 版本等内部信息，生产环境默认不返回
                "detail": detail if settings.expose_error_detail else None,
            }
        )

    return app


app = create_app()


if __name__ == "__main__":  # pragma: no cover - 手动调试入口
    import uvicorn

    uvicorn.run("app.main:app", host="127.0.0.1", port=8000, reload=True)
