"""WebDAV 备份模块的请求与响应模型。"""

from __future__ import annotations

from datetime import datetime
from typing import Literal

from pydantic import BaseModel, Field, field_validator

from app.core.utils import to_iso8601

BackupMode = Literal["full", "incremental"]


class WebDavConfigOut(BaseModel):
    """WebDAV 配置响应（永不返回明文密码）。"""

    enabled: bool
    url: str
    username: str
    has_password: bool
    remote_dir: str
    auto_interval_hours: int
    preferred_hour: int | None = None
    auto_mode: BackupMode
    full_every_n: int
    retention_count: int
    include_uploads: bool
    verify_tls: bool
    last_backup_at: str | None = None
    last_error: str | None = None
    updated_at: str | None = None

    @classmethod
    def from_orm_row(cls, row: object) -> WebDavConfigOut:
        last_at: datetime | None = getattr(row, "last_backup_at", None)
        upd_at: datetime | None = getattr(row, "updated_at", None)
        mode_raw = str(getattr(row, "auto_mode", "incremental"))
        auto_mode: BackupMode = "full" if mode_raw == "full" else "incremental"
        preferred_raw = getattr(row, "preferred_hour", None)
        return cls(
            enabled=bool(getattr(row, "enabled", False)),
            url=str(getattr(row, "url", "")),
            username=str(getattr(row, "username", "")),
            has_password=bool(getattr(row, "password_encrypted", None)),
            remote_dir=str(getattr(row, "remote_dir", "/qingci-backup")),
            auto_interval_hours=int(getattr(row, "auto_interval_hours", 24)),
            preferred_hour=int(preferred_raw) if preferred_raw is not None else None,
            auto_mode=auto_mode,
            full_every_n=int(getattr(row, "full_every_n", 7)),
            retention_count=int(getattr(row, "retention_count", 14)),
            include_uploads=bool(getattr(row, "include_uploads", True)),
            verify_tls=bool(getattr(row, "verify_tls", True)),
            last_backup_at=to_iso8601(last_at) if last_at else None,
            last_error=getattr(row, "last_error", None),
            updated_at=to_iso8601(upd_at) if upd_at else None,
        )


class WebDavConfigUpdate(BaseModel):
    """保存 WebDAV 配置。"""

    enabled: bool = False
    url: str = Field("", max_length=500)
    username: str = Field("", max_length=128)
    #: 留空（None 或 ""）表示保留已存密码；传新值则覆写
    password: str | None = Field(None, max_length=512)
    clear_password: bool = False
    remote_dir: str = Field("/qingci-backup", max_length=255)
    auto_interval_hours: int = Field(24, ge=0, le=720)
    preferred_hour: int | None = Field(default=None, ge=0, le=23)
    auto_mode: BackupMode = "incremental"
    full_every_n: int = Field(7, ge=1, le=100)
    retention_count: int = Field(14, ge=1, le=200)
    include_uploads: bool = True
    verify_tls: bool = True

    @field_validator("url")
    @classmethod
    def _validate_url(cls, value: str) -> str:
        cleaned = value.strip().rstrip("/")
        if cleaned and not (cleaned.startswith("http://") or cleaned.startswith("https://")):
            raise ValueError("WebDAV 地址必须以 http:// 或 https:// 开头")
        return cleaned

    @field_validator("remote_dir")
    @classmethod
    def _validate_remote_dir(cls, value: str) -> str:
        cleaned = value.strip()
        if not cleaned:
            return "/"
        if ".." in cleaned.split("/"):
            raise ValueError("远端目录不能包含 ..")
        return "/" + cleaned.strip("/")


class WebDavTestRequest(BaseModel):
    """测试 WebDAV 连接（允许在保存前用表单当前值测试；密码留空时回落到已存密码）。"""

    url: str | None = Field(None, max_length=500)
    username: str | None = Field(None, max_length=128)
    password: str | None = Field(None, max_length=512)
    remote_dir: str | None = Field(None, max_length=255)
    verify_tls: bool | None = None


class BackupRunRequest(BaseModel):
    """手动触发备份。"""

    mode: BackupMode = "incremental"
    include_uploads: bool | None = None


class BackupRestoreRequest(BaseModel):
    """恢复指定备份。"""

    restore_db: bool = True
    restore_uploads: bool = True
    preserve_security: bool = False


class RecoveryBundleRequest(BaseModel):
    """导出 All-in-One 密钥灾备包（需验证当前管理员密码）。"""

    password: str = Field(..., min_length=1, max_length=256)


class LocalBackupExportRequest(BaseModel):
    """无需 WebDAV，直接导出本地全量快照 .tar.gz。"""

    include_uploads: bool = True


class BackupRecordOut(BaseModel):
    """单条备份历史。"""

    id: int
    backup_id: str
    mode: str
    trigger: str
    status: str
    filename: str
    base_backup_id: str | None
    parent_backup_id: str | None
    size_bytes: int
    db_tables_total: int
    db_tables_changed: int
    files_total: int
    files_changed: int
    files_deleted: int
    app_version: str
    alembic_revision: str
    error_message: str | None
    created_at: str
    chain_depth: int = 1
    dependents_count: int = 0
