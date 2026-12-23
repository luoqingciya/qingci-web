"""create ops alert, audit, kv state, and shell snippets tables

Revision ID: c48123340002
Revises: b37012230001
Create Date: 2026-12-23 14:55:00.000000
"""

from __future__ import annotations

from collections.abc import Sequence

import sqlalchemy as sa

from alembic import op

revision: str = "c48123340002"
down_revision: str | Sequence[str] | None = "b37012230001"
branch_labels: str | Sequence[str] | None = None
depends_on: str | Sequence[str] | None = None


def upgrade() -> None:
    op.create_table(
        "ops_alert_configs",
        sa.Column("id", sa.Integer(), nullable=False),
        sa.Column("enabled", sa.Boolean(), server_default=sa.text("0"), nullable=False),
        sa.Column("smtp_enabled", sa.Boolean(), server_default=sa.text("0"), nullable=False),
        sa.Column("smtp_host", sa.String(length=255), server_default=sa.text("''"), nullable=False),
        sa.Column("smtp_port", sa.Integer(), server_default=sa.text("465"), nullable=False),
        sa.Column("smtp_user", sa.String(length=255), server_default=sa.text("''"), nullable=False),
        sa.Column("smtp_password_encrypted", sa.Text(), nullable=True),
        sa.Column("smtp_from", sa.String(length=255), server_default=sa.text("''"), nullable=False),
        sa.Column(
            "notify_email", sa.String(length=255), server_default=sa.text("''"), nullable=False
        ),
        sa.Column("webhook_enabled", sa.Boolean(), server_default=sa.text("0"), nullable=False),
        sa.Column(
            "webhook_provider",
            sa.String(length=32),
            server_default=sa.text("'generic'"),
            nullable=False,
        ),
        sa.Column("webhook_url_encrypted", sa.Text(), nullable=True),
        sa.Column("webhook_secret_encrypted", sa.Text(), nullable=True),
        sa.Column("alert_ssl_failure", sa.Boolean(), server_default=sa.text("1"), nullable=False),
        sa.Column(
            "alert_ssl_expiring_days", sa.Integer(), server_default=sa.text("14"), nullable=False
        ),
        sa.Column(
            "alert_backup_failure", sa.Boolean(), server_default=sa.text("1"), nullable=False
        ),
        sa.Column(
            "alert_resource_enabled", sa.Boolean(), server_default=sa.text("1"), nullable=False
        ),
        sa.Column(
            "disk_threshold_pct", sa.Integer(), server_default=sa.text("85"), nullable=False
        ),
        sa.Column(
            "memory_threshold_pct", sa.Integer(), server_default=sa.text("90"), nullable=False
        ),
        sa.Column(
            "todo_digest_enabled", sa.Boolean(), server_default=sa.text("0"), nullable=False
        ),
        sa.Column("todo_digest_hour", sa.Integer(), server_default=sa.text("8"), nullable=False),
        sa.Column(
            "cooldown_minutes", sa.Integer(), server_default=sa.text("60"), nullable=False
        ),
        sa.Column("updated_at", sa.DateTime(), nullable=False),
        sa.PrimaryKeyConstraint("id"),
    )

    op.create_table(
        "ops_audit_logs",
        sa.Column("id", sa.BigInteger(), autoincrement=True, nullable=False),
        sa.Column("module", sa.String(length=32), nullable=False),
        sa.Column("action", sa.String(length=64), nullable=False),
        sa.Column("level", sa.String(length=16), server_default=sa.text("'info'"), nullable=False),
        sa.Column("actor", sa.String(length=100), server_default=sa.text("''"), nullable=False),
        sa.Column(
            "ip_address", sa.String(length=64), server_default=sa.text("''"), nullable=False
        ),
        sa.Column("target", sa.String(length=255), server_default=sa.text("''"), nullable=False),
        sa.Column("detail", sa.Text(), nullable=False),
        sa.Column("created_at", sa.DateTime(), nullable=False),
        sa.PrimaryKeyConstraint("id"),
    )
    op.create_index("ix_ops_audit_logs_module", "ops_audit_logs", ["module"], unique=False)
    op.create_index("ix_ops_audit_logs_action", "ops_audit_logs", ["action"], unique=False)
    op.create_index("ix_ops_audit_logs_level", "ops_audit_logs", ["level"], unique=False)
    op.create_index("ix_ops_audit_logs_created_at", "ops_audit_logs", ["created_at"], unique=False)

    op.create_table(
        "ops_kv_state",
        sa.Column("key", sa.String(length=100), nullable=False),
        sa.Column("value_json", sa.Text(), nullable=False),
        sa.Column("updated_at", sa.DateTime(), nullable=False),
        sa.PrimaryKeyConstraint("key"),
    )

    op.create_table(
        "shell_snippets",
        sa.Column("id", sa.BigInteger(), autoincrement=True, nullable=False),
        sa.Column("name", sa.String(length=80), nullable=False),
        sa.Column("command", sa.Text(), nullable=False),
        sa.Column(
            "category", sa.String(length=40), server_default=sa.text("'自定义'"), nullable=False
        ),
        sa.Column("sort_order", sa.Integer(), server_default=sa.text("0"), nullable=False),
        sa.Column("created_at", sa.DateTime(), nullable=False),
        sa.Column("updated_at", sa.DateTime(), nullable=False),
        sa.PrimaryKeyConstraint("id"),
    )


def downgrade() -> None:
    op.drop_table("shell_snippets")
    op.drop_table("ops_kv_state")
    op.drop_index("ix_ops_audit_logs_created_at", table_name="ops_audit_logs")
    op.drop_index("ix_ops_audit_logs_level", table_name="ops_audit_logs")
    op.drop_index("ix_ops_audit_logs_action", table_name="ops_audit_logs")
    op.drop_index("ix_ops_audit_logs_module", table_name="ops_audit_logs")
    op.drop_table("ops_audit_logs")
    op.drop_table("ops_alert_configs")
