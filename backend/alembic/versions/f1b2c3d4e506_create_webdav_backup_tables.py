"""create webdav_configs and backup_records tables

Revision ID: f1b2c3d4e506
Revises: e9a4c3d12f01
Create Date: 2026-12-07 17:16:00.000000

"""

from __future__ import annotations

from collections.abc import Sequence

import sqlalchemy as sa
from alembic import op
from sqlalchemy.dialects import mysql

revision: str = "f1b2c3d4e506"
down_revision: str | None = "e9a4c3d12f01"
branch_labels: str | Sequence[str] | None = None
depends_on: str | Sequence[str] | None = None


def upgrade() -> None:
    op.create_table(
        "webdav_configs",
        sa.Column("id", sa.Integer(), autoincrement=False, nullable=False),
        sa.Column("enabled", sa.Boolean(), server_default=sa.text("0"), nullable=False),
        sa.Column("url", sa.String(length=500), nullable=False),
        sa.Column("username", sa.String(length=128), nullable=False),
        sa.Column("password_encrypted", sa.Text(), nullable=True),
        sa.Column(
            "remote_dir",
            sa.String(length=255),
            server_default="/qingci-backup",
            nullable=False,
        ),
        sa.Column(
            "auto_interval_hours", sa.Integer(), server_default=sa.text("24"), nullable=False
        ),
        sa.Column("auto_mode", sa.String(length=16), server_default="incremental", nullable=False),
        sa.Column("full_every_n", sa.Integer(), server_default=sa.text("7"), nullable=False),
        sa.Column("retention_count", sa.Integer(), server_default=sa.text("14"), nullable=False),
        sa.Column("include_uploads", sa.Boolean(), server_default=sa.text("1"), nullable=False),
        sa.Column("verify_tls", sa.Boolean(), server_default=sa.text("1"), nullable=False),
        sa.Column("last_backup_at", sa.DateTime(), nullable=True),
        sa.Column("last_error", sa.Text(), nullable=True),
        sa.Column("created_at", sa.DateTime(), nullable=False),
        sa.Column("updated_at", sa.DateTime(), nullable=False),
        sa.PrimaryKeyConstraint("id"),
    )

    op.create_table(
        "backup_records",
        sa.Column("id", sa.BigInteger(), autoincrement=True, nullable=False),
        sa.Column("backup_id", sa.String(length=64), nullable=False),
        sa.Column("mode", sa.String(length=16), nullable=False),
        sa.Column("trigger", sa.String(length=16), server_default="manual", nullable=False),
        sa.Column("status", sa.String(length=16), server_default="success", nullable=False),
        sa.Column("filename", sa.String(length=255), nullable=False),
        sa.Column("base_backup_id", sa.String(length=64), nullable=True),
        sa.Column("parent_backup_id", sa.String(length=64), nullable=True),
        sa.Column("size_bytes", sa.BigInteger(), server_default=sa.text("0"), nullable=False),
        sa.Column("db_tables_total", sa.Integer(), server_default=sa.text("0"), nullable=False),
        sa.Column("db_tables_changed", sa.Integer(), server_default=sa.text("0"), nullable=False),
        sa.Column("files_total", sa.Integer(), server_default=sa.text("0"), nullable=False),
        sa.Column("files_changed", sa.Integer(), server_default=sa.text("0"), nullable=False),
        sa.Column("files_deleted", sa.Integer(), server_default=sa.text("0"), nullable=False),
        sa.Column("app_version", sa.String(length=32), nullable=False),
        sa.Column("alembic_revision", sa.String(length=64), nullable=False),
        sa.Column(
            "manifest_json",
            sa.Text().with_variant(mysql.MEDIUMTEXT(), "mysql"),
            nullable=True,
        ),
        sa.Column("error_message", sa.Text(), nullable=True),
        sa.Column("created_at", sa.DateTime(), nullable=False),
        sa.PrimaryKeyConstraint("id"),
    )
    op.create_index("ix_backup_records_backup_id", "backup_records", ["backup_id"], unique=True)
    op.create_index("ix_backup_records_base_backup_id", "backup_records", ["base_backup_id"])
    op.create_index("ix_backup_records_parent_backup_id", "backup_records", ["parent_backup_id"])
    op.create_index("ix_backup_records_created_at", "backup_records", ["created_at"])


def downgrade() -> None:
    op.drop_index("ix_backup_records_created_at", table_name="backup_records")
    op.drop_index("ix_backup_records_parent_backup_id", table_name="backup_records")
    op.drop_index("ix_backup_records_base_backup_id", table_name="backup_records")
    op.drop_index("ix_backup_records_backup_id", table_name="backup_records")
    op.drop_table("backup_records")
    op.drop_table("webdav_configs")
