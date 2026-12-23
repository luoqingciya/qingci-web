"""服务器状态监控 API 路由（全部需要管理员登录）。"""

from __future__ import annotations

from typing import Annotated, Any

from fastapi import APIRouter, Query

from app.core.response import ok
from app.modules.auth.dependencies import CurrentUser, DbSession
from app.modules.system import service

router = APIRouter(prefix="/system", tags=["system"])


@router.get("/status", summary="获取服务器实时状态、应用运行时、数据库与证书概览")
async def get_server_status(
    user: CurrentUser,
    db: DbSession,
) -> dict[str, Any]:
    return ok(await service.collect_server_status(db))


@router.get("/history", summary="获取服务器近 24 小时历史资源趋势（Rust 环形缓冲）")
async def get_server_history(
    user: CurrentUser,
    limit: Annotated[int, Query(ge=10, le=1440)] = 360,
) -> dict[str, Any]:
    return ok(await service.collect_server_history(limit=limit))
