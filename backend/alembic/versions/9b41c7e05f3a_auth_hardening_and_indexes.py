"""auth hardening: totp replay guard + session/snapshot indexes

totp_secrets.last_used_timestep：拒绝同一时间片内的动态码重放。没有它，截获一次
验证码就能在 valid_window（90 秒）内反复签发会话。

sessions.expires_at：``purge_expired_sessions`` 与过期校验都按时间列过滤。
proctor_snapshots.captured_at：按考试/答卷清理过期抓拍图时按时间范围扫描。

Revision ID: 9b41c7e05f3a
Revises: d6e3f8a92b17
Create Date: 2026-11-30 18:50:00.000000

"""

from __future__ import annotations

from collections.abc import Sequence

import sqlalchemy as sa
from alembic import op

revision: str = "9b41c7e05f3a"
down_revision: str | None = "d6e3f8a92b17"
branch_labels: str | Sequence[str] | None = None
depends_on: str | Sequence[str] | None = None


def upgrade() -> None:
    # 可空列不加 server_default：历史行保持 NULL（含义是「从未用该码校验过」）
    op.add_column("totp_secrets", sa.Column("last_used_timestep", sa.BigInteger(), nullable=True))
    op.create_index("ix_sessions_expires_at", "sessions", ["expires_at"])
    op.create_index("ix_proctor_snapshots_captured_at", "proctor_snapshots", ["captured_at"])


def downgrade() -> None:
    op.drop_index("ix_proctor_snapshots_captured_at", table_name="proctor_snapshots")
    op.drop_index("ix_sessions_expires_at", table_name="sessions")
    op.drop_column("totp_secrets", "last_used_timestep")
