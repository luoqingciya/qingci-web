"""首页模块路由（规划书 7.3）。

分层：路由只做参数声明与响应组装，业务逻辑在 ``service`` 层。

``CurrentUser`` 是从 auth 模块引入的依赖。跨模块引用**依赖**（而非 service/model）
属于鉴权这一横切关注点的常规做法，不违反「模块间通过 service 调用」的约束。
"""

from __future__ import annotations

from typing import Any

from fastapi import APIRouter

from app.core.response import ok
from app.modules.auth.dependencies import CurrentUser, DbSession
from app.modules.home import service
from app.modules.home.schemas import SiteConfigUpdate

router = APIRouter(prefix="/home", tags=["home"])


@router.get("/config", summary="获取站点配置（公开）")
async def get_config(db: DbSession) -> dict[str, Any]:
    return ok(await service.get_public_config(db))


@router.put("/config", summary="更新站点配置（需登录）")
async def update_config(
    body: SiteConfigUpdate,
    user: CurrentUser,
    db: DbSession,
) -> dict[str, Any]:
    return ok(await service.update_config(db, body))


@router.get("/about", summary="关于内容（公开）")
async def get_about(db: DbSession) -> dict[str, Any]:
    return ok(await service.get_about(db))
