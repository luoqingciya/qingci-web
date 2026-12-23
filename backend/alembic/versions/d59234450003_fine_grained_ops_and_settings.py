"""fine-grained ops, alert history, proxy rules, backup preferred hour, and ssh host groups

Revision ID: d59234450003
Revises: c48123340002
Create Date: 2026-12-23 16:00:00.000000
"""

from __future__ import annotations

from collections.abc import Sequence

import sqlalchemy as sa

from alembic import op

revision: str = "d59234450003"
down_revision: str | Sequence[str] | None = "c48123340002"
branch_labels: str | Sequence[str] | None = None
depends_on: str | Sequence[str] | None = None


def upgrade() -> None:
    # ops_alert_configs new columns
    op.add_column(
        "ops_alert_configs",
        sa.Column(
            "quiet_hours_enabled", sa.Boolean(), server_default=sa.text("0"), nullable=False
        ),
    )
    op.add_column(
        "ops_alert_configs",
        sa.Column("quiet_start_hour", sa.Integer(), server_default=sa.text("0"), nullable=False),
    )
    op.add_column(
        "ops_alert_configs",
        sa.Column("quiet_end_hour", sa.Integer(), server_default=sa.text("7"), nullable=False),
    )
    op.add_column(
        "ops_alert_configs",
        sa.Column(
            "alert_login_new_device", sa.Boolean(), server_default=sa.text("1"), nullable=False
        ),
    )
    op.add_column(
        "ops_alert_configs",
        sa.Column(
            "alert_recovery_enabled", sa.Boolean(), server_default=sa.text("1"), nullable=False
        ),
    )
    op.add_column(
        "ops_alert_configs",
        sa.Column("audit_retain_days", sa.Integer(), server_default=sa.text("90"), nullable=False),
    )

    # ops_alert_history table
    op.create_table(
        "ops_alert_history",
        sa.Column("id", sa.BigInteger(), autoincrement=True, nullable=False),
        sa.Column("alert_key", sa.String(length=120), nullable=False),
        sa.Column("subject", sa.String(length=255), nullable=False),
        sa.Column(
            "level", sa.String(length=16), server_default=sa.text("'warning'"), nullable=False
        ),
        sa.Column("status", sa.String(length=16), nullable=False),
        sa.Column("channels", sa.String(length=64), server_default=sa.text("''"), nullable=False),
        sa.Column("detail", sa.Text(), nullable=False),
        sa.Column("created_at", sa.DateTime(), nullable=False),
        sa.PrimaryKeyConstraint("id"),
    )
    op.create_index("ix_ops_alert_history_alert_key", "ops_alert_history", ["alert_key"], unique=False)
    op.create_index("ix_ops_alert_history_status", "ops_alert_history", ["status"], unique=False)
    op.create_index(
        "ix_ops_alert_history_created_at", "ops_alert_history", ["created_at"], unique=False
    )

    # ops_proxy_rules table
    op.create_table(
        "ops_proxy_rules",
        sa.Column("id", sa.BigInteger(), autoincrement=True, nullable=False),
        sa.Column("name", sa.String(length=80), nullable=False),
        sa.Column("domain", sa.String(length=255), nullable=False),
        sa.Column("upstream_url", sa.String(length=500), nullable=False),
        sa.Column("enabled", sa.Boolean(), server_default=sa.text("1"), nullable=False),
        sa.Column("websocket", sa.Boolean(), server_default=sa.text("1"), nullable=False),
        sa.Column(
            "client_max_body_mb", sa.Integer(), server_default=sa.text("50"), nullable=False
        ),
        sa.Column("remark", sa.String(length=255), server_default=sa.text("''"), nullable=False),
        sa.Column("created_at", sa.DateTime(), nullable=False),
        sa.Column("updated_at", sa.DateTime(), nullable=False),
        sa.PrimaryKeyConstraint("id"),
        sa.UniqueConstraint("domain"),
    )

    # webdav_configs preferred_hour
    op.add_column(
        "webdav_configs",
        sa.Column("preferred_hour", sa.Integer(), nullable=True),
    )

    # ssh_hosts group_name
    op.add_column(
        "ssh_hosts",
        sa.Column("group_name", sa.String(length=40), server_default=sa.text("'默认'"), nullable=False),
    )


def downgrade() -> None:
    op.drop_column("ssh_hosts", "group_name")
    op.drop_column("webdav_configs", "preferred_hour")
    op.drop_table("ops_proxy_rules")
    op.drop_index("ix_ops_alert_history_created_at", table_name="ops_alert_history")
    op.drop_index("ix_ops_alert_history_status", table_name="ops_alert_history")
    op.drop_index("ix_ops_alert_history_alert_key", table_name="ops_alert_history")
    op.drop_table("ops_alert_history")
    op.drop_column("ops_alert_configs", "audit_retain_days")
    op.drop_column("ops_alert_configs", "alert_recovery_enabled")
    op.drop_column("ops_alert_configs", "alert_login_new_device")
    op.drop_column("ops_alert_configs", "quiet_end_hour")
    op.drop_column("ops_alert_configs", "quiet_start_hour")
    op.drop_column("ops_alert_configs", "quiet_hours_enabled")
