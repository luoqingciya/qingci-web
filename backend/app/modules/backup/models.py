"""WebDAV 备份配置与历史记录 ORM 模型。

WebDAV 密码使用 ``FERNET_KEY`` 加密入库，接口仅返回 ``has_password`` 布尔标记。
"""

from __future__ import annotations

from datetime import datetime

from sqlalchemy import BigInteger, Boolean, DateTime, Integer, String, Text, text
from sqlalchemy.dialects.mysql import MEDIUMTEXT
from sqlalchemy.orm import Mapped, mapped_column

from app.core.database import Base

# manifest_json 在站点文件数量较多时可能超过 MySQL TEXT (64KB)，使用 MEDIUMTEXT (16MB)
_ManifestText = Text().with_variant(MEDIUMTEXT(), "mysql")


class WebDavConfig(Base):
    """WebDAV 备份配置（单行表，固定 id=1）。"""

    __tablename__ = "webdav_configs"

    id: Mapped[int] = mapped_column(Integer, primary_key=True, autoincrement=False)
    enabled: Mapped[bool] = mapped_column(
        Boolean, nullable=False, default=False, server_default=text("0")
    )
    url: Mapped[str] = mapped_column(String(500), nullable=False, default="")
    username: Mapped[str] = mapped_column(String(128), nullable=False, default="")
    password_encrypted: Mapped[str | None] = mapped_column(Text, nullable=True)
    remote_dir: Mapped[str] = mapped_column(
        String(255), nullable=False, default="/qingci-backup", server_default="/qingci-backup"
    )
    auto_interval_hours: Mapped[int] = mapped_column(
        Integer, nullable=False, default=24, server_default=text("24")
    )
    preferred_hour: Mapped[int | None] = mapped_column(Integer, nullable=True)
    auto_mode: Mapped[str] = mapped_column(
        String(16), nullable=False, default="incremental", server_default="incremental"
    )
    full_every_n: Mapped[int] = mapped_column(
        Integer, nullable=False, default=7, server_default=text("7")
    )
    retention_count: Mapped[int] = mapped_column(
        Integer, nullable=False, default=14, server_default=text("14")
    )
    include_uploads: Mapped[bool] = mapped_column(
        Boolean, nullable=False, default=True, server_default=text("1")
    )
    verify_tls: Mapped[bool] = mapped_column(
        Boolean, nullable=False, default=True, server_default=text("1")
    )
    last_backup_at: Mapped[datetime | None] = mapped_column(DateTime, nullable=True)
    last_error: Mapped[str | None] = mapped_column(Text, nullable=True)
    created_at: Mapped[datetime] = mapped_column(DateTime, nullable=False)
    updated_at: Mapped[datetime] = mapped_column(DateTime, nullable=False)


class BackupRecord(Base):
    """WebDAV 备份历史与清单索引。"""

    __tablename__ = "backup_records"

    id: Mapped[int] = mapped_column(BigInteger, primary_key=True, autoincrement=True)
    backup_id: Mapped[str] = mapped_column(String(64), nullable=False, unique=True, index=True)
    mode: Mapped[str] = mapped_column(String(16), nullable=False)  # full | incremental
    trigger: Mapped[str] = mapped_column(
        String(16), nullable=False, default="manual", server_default="manual"
    )  # manual | auto | synced
    status: Mapped[str] = mapped_column(
        String(16), nullable=False, default="success", server_default="success"
    )  # success | failed
    filename: Mapped[str] = mapped_column(String(255), nullable=False)
    base_backup_id: Mapped[str | None] = mapped_column(String(64), nullable=True, index=True)
    parent_backup_id: Mapped[str | None] = mapped_column(String(64), nullable=True, index=True)
    size_bytes: Mapped[int] = mapped_column(
        BigInteger, nullable=False, default=0, server_default=text("0")
    )
    db_tables_total: Mapped[int] = mapped_column(
        Integer, nullable=False, default=0, server_default=text("0")
    )
    db_tables_changed: Mapped[int] = mapped_column(
        Integer, nullable=False, default=0, server_default=text("0")
    )
    files_total: Mapped[int] = mapped_column(
        Integer, nullable=False, default=0, server_default=text("0")
    )
    files_changed: Mapped[int] = mapped_column(
        Integer, nullable=False, default=0, server_default=text("0")
    )
    files_deleted: Mapped[int] = mapped_column(
        Integer, nullable=False, default=0, server_default=text("0")
    )
    app_version: Mapped[str] = mapped_column(String(32), nullable=False, default="")
    alembic_revision: Mapped[str] = mapped_column(String(64), nullable=False, default="")
    manifest_json: Mapped[str | None] = mapped_column(_ManifestText, nullable=True)
    error_message: Mapped[str | None] = mapped_column(Text, nullable=True)
    created_at: Mapped[datetime] = mapped_column(DateTime, nullable=False, index=True)
