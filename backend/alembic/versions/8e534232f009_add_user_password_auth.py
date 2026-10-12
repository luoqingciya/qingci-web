"""add user password auth

给 users 表补上密码认证需要的字段（见 docs/plan.md 附录 A D50）。

Revision ID: 8e534232f009
Revises: ba7d168f6ae6
Create Date: 2026-10-13 00:07:52.366186

"""

from __future__ import annotations

from collections.abc import Sequence

import sqlalchemy as sa
from alembic import op

revision: str = "8e534232f009"
down_revision: str | None = "ba7d168f6ae6"
branch_labels: str | Sequence[str] | None = None
depends_on: str | Sequence[str] | None = None


def upgrade() -> None:
    # password_hash 刻意可空：本项目的密码在**新初始化**里是必填，但历史账号
    # 可能没有。为空时密码登录被拒并提示改用 Passkey，比塞一个假哈希诚实。
    op.add_column("users", sa.Column("password_hash", sa.String(length=255), nullable=True))
    # NOT NULL 列必须带 server_default：表里若已有行，无默认值的加列会直接失败。
    # 保留 server_default 也让绕过 ORM 的写入（CLI、裸 SQL）不会踩空。
    op.add_column(
        "users",
        sa.Column("failed_login_count", sa.Integer(), nullable=False, server_default=sa.text("0")),
    )
    op.add_column("users", sa.Column("locked_until", sa.DateTime(), nullable=True))
    op.add_column("users", sa.Column("password_changed_at", sa.DateTime(), nullable=True))


def downgrade() -> None:
    # 只删列，不碰索引：这些列上没有索引，autogenerate 也不会生成 drop_index
    op.drop_column("users", "password_changed_at")
    op.drop_column("users", "locked_until")
    op.drop_column("users", "failed_login_count")
    op.drop_column("users", "password_hash")
