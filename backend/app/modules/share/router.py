"""生活分享模块路由（规划书第九章）。

公开：时间线（分页）。
后台：新建 / 更新 / 删除，全部需登录。

分享**没有草稿态**——发布即公开，因此不设独立的后台列表接口，
后台管理界面直接复用公开时间线。

「转为博客草稿」不在这里：创建文章属博客模块的职责，端点放在
``POST /api/blog/admin/posts/from-share``，以保持依赖方向单向（blog → share）。
"""

from __future__ import annotations

from typing import Any

from fastapi import APIRouter

from app.core.pagination import PageDep, page_response
from app.core.response import ok
from app.modules.auth.dependencies import CurrentUser, DbSession
from app.modules.share import service
from app.modules.share.schemas import ShareCreate, ShareUpdate

router = APIRouter(prefix="/share", tags=["share"])


@router.get("/shares", summary="时间线（分页）")
async def list_shares(params: PageDep, db: DbSession) -> dict[str, Any]:
    items, total = await service.list_shares(db, params)
    return page_response(items, total, params)


@router.get("/shares/{share_id}", summary="单条分享")
async def get_share(share_id: int, db: DbSession) -> dict[str, Any]:
    return ok(await service.get_share(db, share_id))


@router.post("/admin/shares", status_code=201, summary="发动态")
async def create_share(
    body: ShareCreate,
    user: CurrentUser,
    db: DbSession,
) -> dict[str, Any]:
    return ok(await service.create_share(db, body))


@router.patch("/admin/shares/{share_id}", summary="更新动态")
async def update_share(
    share_id: int,
    body: ShareUpdate,
    user: CurrentUser,
    db: DbSession,
) -> dict[str, Any]:
    return ok(await service.update_share(db, share_id, body))


@router.delete("/admin/shares/{share_id}", summary="删除动态")
async def delete_share(
    share_id: int,
    user: CurrentUser,
    db: DbSession,
) -> dict[str, Any]:
    await service.delete_share(db, share_id)
    return ok(None)
