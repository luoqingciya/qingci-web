"""WebDAV 全量/增量备份与恢复 API 路由（全部需要后台管理员登录）。"""

from __future__ import annotations

from typing import Annotated, Any

from fastapi import APIRouter, BackgroundTasks, Query, Request
from fastapi.responses import FileResponse

from app.core.config import settings
from app.core.errors import BizError, ErrorCode
from app.core.response import ok
from app.core.utils import to_iso8601, utc_now
from app.modules.auth.dependencies import CurrentUser, DbSession
from app.modules.auth.password import verify_password
from app.modules.backup import service
from app.modules.backup.schemas import (
    BackupRestoreRequest,
    BackupRunRequest,
    LocalBackupExportRequest,
    RecoveryBundleRequest,
    WebDavConfigUpdate,
    WebDavTestRequest,
)
from app.modules.ops.service import record_audit

router = APIRouter(prefix="/backup", tags=["backup"])


def _client_ip(request: Request) -> str:
    fwd = request.headers.get("x-real-ip") or request.headers.get("x-forwarded-for") or ""
    if fwd:
        return fwd.split(",")[0].strip()
    return request.client.host if request.client else ""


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


@router.post("/local-export", summary="无需 WebDAV，直接导出下载全量快照 .tar.gz")
async def local_export_snapshot(
    body: LocalBackupExportRequest,
    background_tasks: BackgroundTasks,
    request: Request,
    user: CurrentUser,
    db: DbSession,
) -> FileResponse:
    import shutil

    filename, archive_path, tmp_dir = await service.export_local_snapshot(
        db, include_uploads=body.include_uploads
    )
    background_tasks.add_task(shutil.rmtree, str(tmp_dir), True)
    await record_audit(
        "backup",
        "local_snapshot_export",
        actor=user.username,
        ip_address=_client_ip(request),
        target=filename,
        detail=f"include_uploads={body.include_uploads}",
    )
    return FileResponse(
        path=str(archive_path),
        filename=filename,
        media_type="application/gzip",
        headers={"Cache-Control": "no-store"},
    )


@router.get("/records/{backup_id}/preview", summary="预览备份恢复范围")
async def preview_restore(backup_id: str, user: CurrentUser, db: DbSession) -> dict[str, Any]:
    return ok(await service.preview_restore(db, backup_id))


@router.post("/records/{backup_id}/restore", summary="恢复到指定全量或增量备份节点")
async def restore_backup(
    backup_id: str,
    body: BackupRestoreRequest,
    request: Request,
    user: CurrentUser,
) -> dict[str, Any]:
    res = await service.restore_backup(backup_id, body)
    await record_audit(
        "backup",
        "backup_restore",
        level="warning",
        actor=user.username,
        ip_address=_client_ip(request),
        target=backup_id,
        detail=(
            f"restore_db={body.restore_db}, restore_uploads={body.restore_uploads}, "
            f"preserve_security={body.preserve_security}, "
            f"restored_certs={res.get('restored_certs', 0)}"
        ),
    )
    return ok(res)


@router.post("/recovery-bundle", summary="验证密码后导出关键密钥灾备包（含 FERNET_KEY）")
async def export_recovery_bundle(
    body: RecoveryBundleRequest,
    request: Request,
    user: CurrentUser,
) -> dict[str, Any]:
    if not user.password_hash or not verify_password(body.password, user.password_hash):
        await record_audit(
            "backup",
            "recovery_export_failed",
            level="warning",
            actor=user.username,
            ip_address=_client_ip(request),
            target="secrets",
            detail="导出灾备密钥包时密码校验失败",
        )
        raise BizError(ErrorCode.PASSWORD_INVALID, "管理员密码不正确")

    await record_audit(
        "backup",
        "recovery_export",
        level="warning",
        actor=user.username,
        ip_address=_client_ip(request),
        target="secrets",
        detail="管理员已导出 FERNET_KEY / SECRET_KEY 灾备恢复清单",
    )
    return ok(
        {
            "exported_at": to_iso8601(utc_now()),
            "app_name": settings.APP_NAME,
            "site_domain": settings.SITE_DOMAIN,
            "rp_origin": settings.RP_ORIGIN,
            "secrets": {
                "FERNET_KEY": settings.FERNET_KEY,
                "SECRET_KEY": settings.SECRET_KEY,
            },
            "secrets_env_snippet": (
                f"FERNET_KEY={settings.FERNET_KEY}\n" f"SECRET_KEY={settings.SECRET_KEY}\n"
            ),
            "restore_guide": [
                "1. 妥善离线保存本文件中的 FERNET_KEY 与 SECRET_KEY（密码管理器或加密 U 盘），切勿上传到公开仓库或同盘存放。",
                "2. 新服务器部署 All-in-One 容器前，在挂载卷 /data/secrets.env 中写入上述 FERNET_KEY 和 SECRET_KEY（或在 compose environment 中传入）。",
                "3. 启动容器后登录后台 → 备份，配置同一个 WebDAV 地址并点击「同步远端清单」，选择目标节点执行恢复。",
                "4. 恢复完成后，系统会自动解密库内凭据并将有效 SSL 证书重新落盘激活 HTTPS。",
            ],
        }
    )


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
