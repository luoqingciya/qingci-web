"""personal web platform tables and proxy rule SSO/health columns

Revision ID: e60345560004
Revises: d59234450003
Create Date: 2026-12-23 16:40:00.000000
"""

from __future__ import annotations

from collections.abc import Sequence

import sqlalchemy as sa

from alembic import op

revision: str = "e60345560004"
down_revision: str | Sequence[str] | None = "d59234450003"
branch_labels: str | Sequence[str] | None = None
depends_on: str | Sequence[str] | None = None


def upgrade() -> None:
    # ops_proxy_rules: SSO auth_request & health prober columns
    op.add_column(
        "ops_proxy_rules",
        sa.Column("require_auth", sa.Boolean(), server_default=sa.text("0"), nullable=False),
    )
    op.add_column(
        "ops_proxy_rules",
        sa.Column(
            "health_check_path", sa.String(length=120), server_default=sa.text("''"), nullable=False
        ),
    )
    op.add_column(
        "ops_proxy_rules",
        sa.Column(
            "health_status",
            sa.String(length=16),
            server_default=sa.text("'unknown'"),
            nullable=False,
        ),
    )
    op.add_column(
        "ops_proxy_rules",
        sa.Column("health_latency_ms", sa.Integer(), nullable=True),
    )
    op.add_column(
        "ops_proxy_rules",
        sa.Column("last_checked_at", sa.DateTime(), nullable=True),
    )

    # platform_static_sites
    op.create_table(
        "platform_static_sites",
        sa.Column("id", sa.BigInteger(), autoincrement=True, nullable=False),
        sa.Column("name", sa.String(length=80), nullable=False),
        sa.Column("slug", sa.String(length=64), nullable=False),
        sa.Column("domain", sa.String(length=255), nullable=True),
        sa.Column(
            "mount_mode", sa.String(length=16), server_default=sa.text("'both'"), nullable=False
        ),
        sa.Column("enabled", sa.Boolean(), server_default=sa.text("1"), nullable=False),
        sa.Column("spa_fallback", sa.Boolean(), server_default=sa.text("1"), nullable=False),
        sa.Column("autoindex", sa.Boolean(), server_default=sa.text("0"), nullable=False),
        sa.Column("require_auth", sa.Boolean(), server_default=sa.text("0"), nullable=False),
        sa.Column(
            "index_file",
            sa.String(length=64),
            server_default=sa.text("'index.html'"),
            nullable=False,
        ),
        sa.Column("cache_assets", sa.Boolean(), server_default=sa.text("1"), nullable=False),
        sa.Column("file_count", sa.Integer(), server_default=sa.text("0"), nullable=False),
        sa.Column("total_bytes", sa.BigInteger(), server_default=sa.text("0"), nullable=False),
        sa.Column("last_deployed_at", sa.DateTime(), nullable=True),
        sa.Column("remark", sa.String(length=255), server_default=sa.text("''"), nullable=False),
        sa.Column("created_at", sa.DateTime(), nullable=False),
        sa.Column("updated_at", sa.DateTime(), nullable=False),
        sa.PrimaryKeyConstraint("id"),
        sa.UniqueConstraint("domain"),
        sa.UniqueConstraint("slug"),
    )

    # platform_redirects
    op.create_table(
        "platform_redirects",
        sa.Column("id", sa.BigInteger(), autoincrement=True, nullable=False),
        sa.Column("name", sa.String(length=80), nullable=False),
        sa.Column("domain", sa.String(length=255), server_default=sa.text("''"), nullable=False),
        sa.Column("source_path", sa.String(length=255), nullable=False),
        sa.Column("target_url", sa.String(length=1000), nullable=False),
        sa.Column("status_code", sa.Integer(), server_default=sa.text("302"), nullable=False),
        sa.Column("enabled", sa.Boolean(), server_default=sa.text("1"), nullable=False),
        sa.Column("hits", sa.BigInteger(), server_default=sa.text("0"), nullable=False),
        sa.Column("remark", sa.String(length=255), server_default=sa.text("''"), nullable=False),
        sa.Column("created_at", sa.DateTime(), nullable=False),
        sa.Column("updated_at", sa.DateTime(), nullable=False),
        sa.PrimaryKeyConstraint("id"),
    )

    # platform_portal_items
    op.create_table(
        "platform_portal_items",
        sa.Column("id", sa.BigInteger(), autoincrement=True, nullable=False),
        sa.Column("name", sa.String(length=80), nullable=False),
        sa.Column(
            "description", sa.String(length=255), server_default=sa.text("''"), nullable=False
        ),
        sa.Column("url", sa.String(length=1000), nullable=False),
        sa.Column("icon", sa.String(length=32), server_default=sa.text("'globe'"), nullable=False),
        sa.Column(
            "category", sa.String(length=40), server_default=sa.text("'常用服务'"), nullable=False
        ),
        sa.Column(
            "visibility", sa.String(length=16), server_default=sa.text("'public'"), nullable=False
        ),
        sa.Column("open_in_new_tab", sa.Boolean(), server_default=sa.text("1"), nullable=False),
        sa.Column(
            "health_check_url", sa.String(length=500), server_default=sa.text("''"), nullable=False
        ),
        sa.Column(
            "health_status",
            sa.String(length=16),
            server_default=sa.text("'unknown'"),
            nullable=False,
        ),
        sa.Column("health_latency_ms", sa.Integer(), nullable=True),
        sa.Column("last_checked_at", sa.DateTime(), nullable=True),
        sa.Column("sort_order", sa.Integer(), server_default=sa.text("0"), nullable=False),
        sa.Column("enabled", sa.Boolean(), server_default=sa.text("1"), nullable=False),
        sa.Column("created_at", sa.DateTime(), nullable=False),
        sa.Column("updated_at", sa.DateTime(), nullable=False),
        sa.PrimaryKeyConstraint("id"),
    )

    # platform_short_links
    op.create_table(
        "platform_short_links",
        sa.Column("id", sa.BigInteger(), autoincrement=True, nullable=False),
        sa.Column("code", sa.String(length=32), nullable=False),
        sa.Column("target_url", sa.String(length=2000), nullable=False),
        sa.Column("title", sa.String(length=120), server_default=sa.text("''"), nullable=False),
        sa.Column("clicks", sa.BigInteger(), server_default=sa.text("0"), nullable=False),
        sa.Column("max_clicks", sa.Integer(), nullable=True),
        sa.Column("expires_at", sa.DateTime(), nullable=True),
        sa.Column("enabled", sa.Boolean(), server_default=sa.text("1"), nullable=False),
        sa.Column("created_at", sa.DateTime(), nullable=False),
        sa.Column("updated_at", sa.DateTime(), nullable=False),
        sa.PrimaryKeyConstraint("id"),
        sa.UniqueConstraint("code"),
    )
    op.create_index(
        "ix_platform_short_links_expires_at", "platform_short_links", ["expires_at"], unique=False
    )

    # platform_pastes
    op.create_table(
        "platform_pastes",
        sa.Column("id", sa.BigInteger(), autoincrement=True, nullable=False),
        sa.Column("slug", sa.String(length=32), nullable=False),
        sa.Column("title", sa.String(length=120), server_default=sa.text("''"), nullable=False),
        sa.Column(
            "language", sa.String(length=32), server_default=sa.text("'text'"), nullable=False
        ),
        sa.Column("content_encrypted", sa.Text(), nullable=False),
        sa.Column("password_hash", sa.String(length=128), nullable=True),
        sa.Column("burn_after_read", sa.Boolean(), server_default=sa.text("0"), nullable=False),
        sa.Column("max_views", sa.Integer(), nullable=True),
        sa.Column("views", sa.Integer(), server_default=sa.text("0"), nullable=False),
        sa.Column("expires_at", sa.DateTime(), nullable=True),
        sa.Column("created_at", sa.DateTime(), nullable=False),
        sa.PrimaryKeyConstraint("id"),
        sa.UniqueConstraint("slug"),
    )
    op.create_index("ix_platform_pastes_expires_at", "platform_pastes", ["expires_at"], unique=False)

    # platform_file_drops
    op.create_table(
        "platform_file_drops",
        sa.Column("id", sa.BigInteger(), autoincrement=True, nullable=False),
        sa.Column("token", sa.String(length=32), nullable=False),
        sa.Column("filename", sa.String(length=255), nullable=False),
        sa.Column("storage_relpath", sa.String(length=500), nullable=False),
        sa.Column(
            "content_type",
            sa.String(length=120),
            server_default=sa.text("'application/octet-stream'"),
            nullable=False,
        ),
        sa.Column("size_bytes", sa.BigInteger(), nullable=False),
        sa.Column("sha256", sa.String(length=64), nullable=False),
        sa.Column("password_hash", sa.String(length=128), nullable=True),
        sa.Column("max_downloads", sa.Integer(), nullable=True),
        sa.Column("downloads", sa.Integer(), server_default=sa.text("0"), nullable=False),
        sa.Column("expires_at", sa.DateTime(), nullable=True),
        sa.Column("remark", sa.String(length=255), server_default=sa.text("''"), nullable=False),
        sa.Column("created_at", sa.DateTime(), nullable=False),
        sa.PrimaryKeyConstraint("id"),
        sa.UniqueConstraint("token"),
    )
    op.create_index(
        "ix_platform_file_drops_expires_at", "platform_file_drops", ["expires_at"], unique=False
    )

    # platform_cron_jobs
    op.create_table(
        "platform_cron_jobs",
        sa.Column("id", sa.BigInteger(), autoincrement=True, nullable=False),
        sa.Column("name", sa.String(length=80), nullable=False),
        sa.Column("enabled", sa.Boolean(), server_default=sa.text("1"), nullable=False),
        sa.Column(
            "schedule_type",
            sa.String(length=16),
            server_default=sa.text("'interval'"),
            nullable=False,
        ),
        sa.Column(
            "interval_minutes", sa.Integer(), server_default=sa.text("60"), nullable=False
        ),
        sa.Column("daily_hour", sa.Integer(), server_default=sa.text("8"), nullable=False),
        sa.Column("daily_minute", sa.Integer(), server_default=sa.text("0"), nullable=False),
        sa.Column("method", sa.String(length=10), server_default=sa.text("'GET'"), nullable=False),
        sa.Column("url", sa.String(length=1000), nullable=False),
        sa.Column("headers_json", sa.Text(), nullable=False),
        sa.Column("body", sa.Text(), nullable=False),
        sa.Column("timeout_secs", sa.Integer(), server_default=sa.text("15"), nullable=False),
        sa.Column(
            "expected_status", sa.Integer(), server_default=sa.text("200"), nullable=False
        ),
        sa.Column("notify_on_failure", sa.Boolean(), server_default=sa.text("1"), nullable=False),
        sa.Column("last_run_at", sa.DateTime(), nullable=True),
        sa.Column(
            "last_status",
            sa.String(length=16),
            server_default=sa.text("'pending'"),
            nullable=False,
        ),
        sa.Column("last_http_code", sa.Integer(), nullable=True),
        sa.Column("last_duration_ms", sa.Integer(), nullable=True),
        sa.Column(
            "last_error", sa.String(length=500), server_default=sa.text("''"), nullable=False
        ),
        sa.Column("created_at", sa.DateTime(), nullable=False),
        sa.Column("updated_at", sa.DateTime(), nullable=False),
        sa.PrimaryKeyConstraint("id"),
    )

    # platform_cron_logs
    op.create_table(
        "platform_cron_logs",
        sa.Column("id", sa.BigInteger(), autoincrement=True, nullable=False),
        sa.Column("job_id", sa.BigInteger(), nullable=False),
        sa.Column(
            "trigger", sa.String(length=16), server_default=sa.text("'schedule'"), nullable=False
        ),
        sa.Column("success", sa.Boolean(), nullable=False),
        sa.Column("http_code", sa.Integer(), nullable=True),
        sa.Column("duration_ms", sa.Integer(), server_default=sa.text("0"), nullable=False),
        sa.Column(
            "response_snippet", sa.String(length=500), server_default=sa.text("''"), nullable=False
        ),
        sa.Column(
            "error_message", sa.String(length=500), server_default=sa.text("''"), nullable=False
        ),
        sa.Column("created_at", sa.DateTime(), nullable=False),
        sa.ForeignKeyConstraint(["job_id"], ["platform_cron_jobs.id"], ondelete="CASCADE"),
        sa.PrimaryKeyConstraint("id"),
    )
    op.create_index("ix_platform_cron_logs_job_id", "platform_cron_logs", ["job_id"], unique=False)
    op.create_index(
        "ix_platform_cron_logs_created_at", "platform_cron_logs", ["created_at"], unique=False
    )


def downgrade() -> None:
    op.drop_table("platform_cron_logs")
    op.drop_table("platform_cron_jobs")
    op.drop_table("platform_file_drops")
    op.drop_table("platform_pastes")
    op.drop_table("platform_short_links")
    op.drop_table("platform_portal_items")
    op.drop_table("platform_redirects")
    op.drop_table("platform_static_sites")

    op.drop_column("ops_proxy_rules", "last_checked_at")
    op.drop_column("ops_proxy_rules", "health_latency_ms")
    op.drop_column("ops_proxy_rules", "health_status")
    op.drop_column("ops_proxy_rules", "health_check_path")
    op.drop_column("ops_proxy_rules", "require_auth")
