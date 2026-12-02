"""security hardening: pending_2fa_tokens + exam_submissions.session_nonce

1. ``pending_2fa_tokens``：为第二因子中间态令牌增加单次消费与尝试次数上限，
   防止签发后在 300 秒内反复尝试或成功后被重放。
2. ``exam_submissions.session_nonce``：绑定进行中答卷的客户端设备会话，
   防止知道学号和姓名的其他考生中途劫持答卷；监考老师可通过重置接口放行换机。

Revision ID: c9e4a1b27d03
Revises: 7f2b9c3d81ae
Create Date: 2026-12-01 16:45:00.000000

"""

from __future__ import annotations

from collections.abc import Sequence

import sqlalchemy as sa
from alembic import op

revision: str = "c9e4a1b27d03"
down_revision: str | None = "7f2b9c3d81ae"
branch_labels: str | Sequence[str] | None = None
depends_on: str | Sequence[str] | None = None


def upgrade() -> None:
    op.create_table(
        "pending_2fa_tokens",
        sa.Column("id", sa.BigInteger(), autoincrement=True, nullable=False),
        sa.Column("user_id", sa.BigInteger(), nullable=False),
        sa.Column("token_hash", sa.String(length=64), nullable=False),
        sa.Column("attempts", sa.Integer(), nullable=False, server_default=sa.text("0")),
        sa.Column("used", sa.Boolean(), nullable=False, server_default=sa.text("0")),
        sa.Column("expires_at", sa.DateTime(), nullable=False),
        sa.Column("created_at", sa.DateTime(), nullable=False),
        sa.ForeignKeyConstraint(["user_id"], ["users.id"], ondelete="CASCADE"),
        sa.PrimaryKeyConstraint("id"),
        sa.UniqueConstraint("token_hash", name="uq_pending_2fa_tokens_token_hash"),
    )
    op.create_index("ix_pending_2fa_tokens_user_id", "pending_2fa_tokens", ["user_id"])
    op.create_index("ix_pending_2fa_tokens_expires_at", "pending_2fa_tokens", ["expires_at"])

    op.add_column(
        "exam_submissions",
        sa.Column("session_nonce", sa.String(length=64), nullable=True),
    )


def downgrade() -> None:
    op.drop_column("exam_submissions", "session_nonce")
    # 不单独 drop_index(user_id)：MySQL 外键依赖其索引，直接 drop_table 一并清理
    op.drop_table("pending_2fa_tokens")
