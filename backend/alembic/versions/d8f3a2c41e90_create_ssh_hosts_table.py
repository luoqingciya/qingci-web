"""create ssh_hosts table for admin WebSSH tool

Revision ID: d8f3a2c41e90
Revises: c9e4a1b27d03
Create Date: 2026-12-07 10:55:00.000000

"""

from __future__ import annotations

from collections.abc import Sequence

import sqlalchemy as sa
from alembic import op

revision: str = "d8f3a2c41e90"
down_revision: str | None = "c9e4a1b27d03"
branch_labels: str | Sequence[str] | None = None
depends_on: str | Sequence[str] | None = None


def upgrade() -> None:
    op.create_table(
        "ssh_hosts",
        sa.Column("id", sa.BigInteger(), autoincrement=True, nullable=False),
        sa.Column("name", sa.String(length=100), nullable=False),
        sa.Column("host", sa.String(length=255), nullable=False),
        sa.Column("port", sa.Integer(), nullable=False, server_default=sa.text("22")),
        sa.Column("username", sa.String(length=100), nullable=False, server_default="root"),
        sa.Column("auth_type", sa.String(length=16), nullable=False, server_default="password"),
        sa.Column("secret_encrypted", sa.Text(), nullable=True),
        sa.Column("passphrase_encrypted", sa.Text(), nullable=True),
        sa.Column("host_key_fingerprint", sa.String(length=128), nullable=True),
        sa.Column("created_at", sa.DateTime(), nullable=False),
        sa.Column("updated_at", sa.DateTime(), nullable=False),
        sa.PrimaryKeyConstraint("id"),
    )
    op.create_index("ix_ssh_hosts_updated_at", "ssh_hosts", ["updated_at"])


def downgrade() -> None:
    op.drop_index("ix_ssh_hosts_updated_at", table_name="ssh_hosts")
    op.drop_table("ssh_hosts")
