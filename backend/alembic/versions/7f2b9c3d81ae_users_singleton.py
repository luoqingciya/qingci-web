"""users.singleton: 单账号的库级唯一约束

`/api/auth/setup` 原来只做「count 后 insert」，两个并发请求会各建一个账号。
`username` 的唯一约束挡不住不同名的情况，因此加一列恒为 1 的 `singleton`
并对其建唯一索引——第二行插不进来，application 侧撞约束即返回「已初始化」。

Revision ID: 7f2b9c3d81ae
Revises: 4c8d2a1e7b90
Create Date: 2026-12-01 01:20:00.000000

"""

from __future__ import annotations

from collections.abc import Sequence

import sqlalchemy as sa
from alembic import op

revision: str = "7f2b9c3d81ae"
down_revision: str | None = "4c8d2a1e7b90"
branch_labels: str | Sequence[str] | None = None
depends_on: str | Sequence[str] | None = None


def upgrade() -> None:
    op.add_column(
        "users",
        sa.Column("singleton", sa.SmallInteger(), nullable=False, server_default=sa.text("1")),
    )

    # 先自检：单账号站若历史上真有多行（不该发生），唯一索引会以 1062 失败，
    # 报错信息里只有索引名。这里先给出可操作的提示。
    conn = op.get_bind()
    count = conn.execute(sa.text("SELECT COUNT(*) FROM users")).scalar()
    if count and int(count) > 1:
        raise RuntimeError(
            f"users 表有 {count} 行，无法建立单账号唯一约束；"
            "请先人工确认保留哪一行、删除其余行，再重跑迁移。"
        )

    op.create_unique_constraint("uq_users_singleton", "users", ["singleton"])


def downgrade() -> None:
    op.drop_constraint("uq_users_singleton", "users", type_="unique")
    op.drop_column("users", "singleton")
