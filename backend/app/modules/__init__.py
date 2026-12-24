"""业务模块集合。

``ROUTERS`` 挂载在 ``/api`` 前缀下；
``ROOT_ROUTERS`` 挂在站点根路径（sitemap / robots / feed 这类约定俗成的根资源）。
新增模块时在对应元组里追加一行即可。
"""

from __future__ import annotations

from fastapi import APIRouter

from app.core.config import settings
from app.modules.auth.router import router as auth_router
from app.modules.backup.router import router as backup_router
from app.modules.blog.router import router as blog_router
from app.modules.exam.router import router as exam_router
from app.modules.ops.router import router as ops_router
from app.modules.search.router import router as search_router
from app.modules.shell.router import router as shell_router
from app.modules.ssl.router import router as ssl_router
from app.modules.system.router import router as system_router
from app.modules.upload.router import router as upload_router
from app.modules.workspace.router import router as workspace_router

ROUTERS: tuple[APIRouter, ...] = (
    auth_router,
    backup_router,
    blog_router,
    shell_router,
    ssl_router,
    system_router,
    ops_router,
    workspace_router,
    exam_router,
    search_router,
    upload_router,
)

ROOT_ROUTERS: tuple[APIRouter, ...] = ()

# 单独运行 FastAPI 的开发环境仍可使用旧接口。官方容器不再挂载这些处理器。
if not settings.QINGCI_RUST_ROUTES:
    from app.modules.blog.seo import router as seo_router
    from app.modules.home.router import router as home_router
    from app.modules.share.router import router as share_router

    ROUTERS += (home_router, share_router)
    ROOT_ROUTERS = (seo_router,)

__all__ = ["ROOT_ROUTERS", "ROUTERS"]
