"""业务模块集合。

``ROUTERS`` 是模块路由的唯一注册入口，``main.py`` 只依赖它。
新增模块时在此追加一行即可。
"""

from __future__ import annotations

from fastapi import APIRouter

from app.modules.auth.router import router as auth_router
from app.modules.blog.router import router as blog_router
from app.modules.exam.router import router as exam_router
from app.modules.home.router import router as home_router
from app.modules.search.router import router as search_router
from app.modules.share.router import router as share_router
from app.modules.upload.router import router as upload_router
from app.modules.workspace.router import router as workspace_router

ROUTERS: tuple[APIRouter, ...] = (
    home_router,
    auth_router,
    blog_router,
    share_router,
    workspace_router,
    exam_router,
    search_router,
    upload_router,
)

__all__ = ["ROUTERS"]
