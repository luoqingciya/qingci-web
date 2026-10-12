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

from fastapi import FastAPI
from fastapi.middleware.cors import CORSMiddleware
from fastapi.staticfiles import StaticFiles
from loguru import logger

from app import __version__
from app.core.config import settings
from app.core.database import check_database, dispose_engine
from app.core.errors import BizError, ErrorCode
from app.core.exceptions import register_exception_handlers
from app.core.logging import setup_logging
from app.core.response import ok
from app.core.utils import to_iso8601, utc_now
from app.modules import ROOT_ROUTERS, ROUTERS
from app.modules.search.provider import close_provider as close_search_provider

API_PREFIX = "/api"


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
    yield
    # 搜索是可选依赖：未启用时 close_provider 是空操作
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

    app.add_middleware(
        CORSMiddleware,
        allow_origins=settings.cors_origin_list,
        allow_credentials=True,
        allow_methods=["*"],
        allow_headers=["*"],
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
                "time": to_iso8601(utc_now()),
            }
        )

    @app.get(f"{API_PREFIX}/health/db", tags=["system"], summary="数据库连通性检查")
    async def health_db() -> dict[str, Any]:
        available, detail = await check_database()
        return ok(
            {
                "status": "ok" if available else "error",
                "database": "up" if available else "down",
                "detail": detail,
            }
        )

    return app


app = create_app()


if __name__ == "__main__":  # pragma: no cover - 手动调试入口
    import uvicorn

    uvicorn.run("app.main:app", host="127.0.0.1", port=8000, reload=True)
