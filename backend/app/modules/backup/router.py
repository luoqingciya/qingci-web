"""WebDAV 全量/增量备份与恢复 API 路由（全部需要后台管理员登录）。"""

from __future__ import annotations

from typing import Annotated, Any

from fastapi import APIRouter, Query

from app.core.response import ok
from app.modules.auth.dependencies import CurrentUser, DbSession
from app.modules.backup import service
from app.modules.backup.schemas import (
    BackupRestoreRequest,
    BackupRunRequest,
    WebDavConfigUpdate,
    WebDavTestRequest,
)

router = APIRouter(prefix="/backup", tags=["backup"])


@router.get("/status", summary="获取 WebDAV 配置、汇总指标与备份历史")
async def get_backup_status(
    user: CurrentUser,
    db: DbSession,
) -> dict[str, Any]:
    return ok(await service.get_status_summary(db))


@router.put("/config", summary="保存 WebDAV 备份配置")
async def update_backup_config(
    body: WebDavConfigUpdate,
    user: CurrentUser,
    db: DbSession,
) -> dict[str, Any]:
    return ok((await service.update_config(db, body)).model_dump())


@router.post("/test", summary="测试 WebDAV 连接与目录权限")
async def test_webdav_connection(
    body: WebDavTestRequest,
    user: CurrentUser,
    db: DbSession,
) -> dict[str, Any]:
    return ok(await service.test_connection(db, body))


@router.post("/run", summary="立即执行一次全量或增量备份")
async def trigger_backup(
    body: BackupRunRequest,
    user: CurrentUser,
) -> dict[str, Any]:
    return ok(
        await service.run_backup(
            requested_mode=body.mode,
            trigger="manual",
            include_uploads=body.include_uploads,
        )
    )


@router.post("/sync", summary="从 WebDAV 远端扫描并同步历史备份清单")
async def sync_remote_backups(
    user: CurrentUser,
    db: DbSession,
) -> dict[str, Any]:
    return ok(await service.sync_remote_backups(db))


@router.get("/records/{backup_id}/preview", summary="预览备份恢复范围")
async def preview_restore(backup_id: str, user: CurrentUser, db: DbSession) -> dict[str, Any]:
    return ok(await service.preview_restore(db, backup_id))


@router.post("/records/{backup_id}/restore", summary="恢复到指定全量或增量备份节点")
async def restore_backup(
    backup_id: str,
    body: BackupRestoreRequest,
    user: CurrentUser,
) -> dict[str, Any]:
    return ok(await service.restore_backup(backup_id, body))


@router.delete("/records/{backup_id}", summary="删除指定备份记录与远端文件")
async def delete_backup(
    backup_id: str,
    user: CurrentUser,
    db: DbSession,
    cascade: Annotated[bool, Query(description="是否级联删除依赖该记录的后代增量备份")] = False,
    delete_remote: Annotated[bool, Query(description="是否同时删除 WebDAV 远端归档文件")] = True,
) -> dict[str, Any]:
    return ok(
        await service.delete_backup(db, backup_id, cascade=cascade, delete_remote=delete_remote)
    )
