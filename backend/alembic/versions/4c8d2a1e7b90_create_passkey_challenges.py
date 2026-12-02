"""create passkey_challenges

WebAuthn 挑战的跨进程一次性消费记录。

背景：挑战由 ``StatelessChallengeStore`` 以 HMAC 签名令牌承载，签名本身能防篡改，
但**无法标记「已用」**。该库只在进程内做去重，``--workers 2`` 下截获的
``{state, credential}`` 可以在另一个 worker 上重放（最长 5 分钟）；同步型 Passkey
的 ``sign_count`` 恒为 0，计数器检查也拦不住。这张表用条件 UPDATE 补上这一环。

Revision ID: 4c8d2a1e7b90
Revises: 9b41c7e05f3a
Create Date: 2026-11-30 19:40:00.000000

"""

from __future__ import annotations

from collections.abc import Sequence

import sqlalchemy as sa
from alembic import op

revision: str = "4c8d2a1e7b90"
down_revision: str | None = "9b41c7e05f3a"
branch_labels: str | Sequence[str] | None = None
depends_on: str | Sequence[str] | None = None


def upgrade() -> None:
    op.create_table(
        "passkey_challenges",
        sa.Column("id", sa.BigInteger(), autoincrement=True, nullable=False),
        sa.Column("challenge_hash", sa.String(length=64), nullable=False),
        sa.Column("expires_at", sa.DateTime(), nullable=False),
        sa.Column("used", sa.Boolean(), nullable=False, server_default=sa.text("0")),
        sa.Column("created_at", sa.DateTime(), nullable=False),
        sa.PrimaryKeyConstraint("id"),
        sa.UniqueConstraint("challenge_hash", name="uq_passkey_challenges_hash"),
    )
    op.create_index(
        "ix_passkey_challenges_expires_at", "passkey_challenges", ["expires_at"]
    )


def downgrade() -> None:
    op.drop_index("ix_passkey_challenges_expires_at", table_name="passkey_challenges")
    op.drop_table("passkey_challenges")
