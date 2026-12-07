"""add jump_host_id to ssh_hosts for ProxyJump support

Revision ID: e9a4c3d12f01
Revises: d8f3a2c41e90
Create Date: 2026-12-07 14:38:00.000000

"""

from __future__ import annotations

from collections.abc import Sequence

import sqlalchemy as sa
from alembic import op

revision: str = "e9a4c3d12f01"
down_revision: str | None = "d8f3a2c41e90"
branch_labels: str | Sequence[str] | None = None
depends_on: str | Sequence[str] | None = None


def upgrade() -> None:
    op.add_column(
        "ssh_hosts",
        sa.Column("jump_host_id", sa.BigInteger(), nullable=True),
    )
    op.create_foreign_key(
        "fk_ssh_hosts_jump_host_id_ssh_hosts",
        "ssh_hosts",
        "ssh_hosts",
        ["jump_host_id"],
        ["id"],
        ondelete="SET NULL",
    )


def downgrade() -> None:
    op.drop_constraint("fk_ssh_hosts_jump_host_id_ssh_hosts", "ssh_hosts", type_="foreignkey")
    op.drop_column("ssh_hosts", "jump_host_id")
