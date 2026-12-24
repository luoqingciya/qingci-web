"""Temporary per-address throttling for password-based login."""

import sqlalchemy as sa
from alembic import op

revision = "a81577662206"
down_revision = "f71456671105"
branch_labels = None
depends_on = None


def upgrade() -> None:
    op.create_table(
        "login_ip_windows",
        sa.Column("ip_address", sa.String(45), primary_key=True),
        sa.Column("failures", sa.Integer(), nullable=False),
        sa.Column("expires_at", sa.DateTime(), nullable=False),
    )
    op.create_index("ix_login_ip_windows_expires_at", "login_ip_windows", ["expires_at"])


def downgrade() -> None:
    op.drop_table("login_ip_windows")
