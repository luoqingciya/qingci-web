"""add posts.views

Revision ID: d6e3f8a92b17
Revises: c4d8e21a97b3
Create Date: 2026-11-11 11:40:00.000000

"""

from __future__ import annotations

from collections.abc import Sequence

import sqlalchemy as sa
from alembic import op

revision: str = "d6e3f8a92b17"
down_revision: str | None = "c4d8e21a97b3"
branch_labels: str | Sequence[str] | None = None
depends_on: str | Sequence[str] | None = None


def upgrade() -> None:
    # NOT NULL 列带 server_default：非空表加列必须可回填（docs/database.md 约定三）
    op.add_column("posts", sa.Column("views", sa.BigInteger(), nullable=False, server_default="0"))


def downgrade() -> None:
    op.drop_column("posts", "views")
