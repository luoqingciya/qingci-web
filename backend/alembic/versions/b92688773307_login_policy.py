"""Login rate buckets and reasons for temporary bans."""

import sqlalchemy as sa
from alembic import op

revision = "b92688773307"
down_revision = "a81577662206"
branch_labels = None
depends_on = None


def upgrade() -> None:
    op.add_column("login_ip_windows", sa.Column("blocked_at", sa.DateTime(), nullable=True))
    op.add_column("login_ip_windows", sa.Column("reason", sa.String(160), nullable=True))
    op.execute(
        "UPDATE login_ip_windows SET blocked_at=DATE_SUB(expires_at, INTERVAL 15 MINUTE), "
        "reason='旧版登录验证连续失败' WHERE failures >= 5"
    )
    op.create_table(
        "login_rate_buckets",
        sa.Column("ip_address", sa.String(45), primary_key=True),
        sa.Column("next_ms", sa.BigInteger(), nullable=False),
    )
    op.create_index("ix_login_rate_buckets_next_ms", "login_rate_buckets", ["next_ms"])


def downgrade() -> None:
    op.drop_table("login_rate_buckets")
    op.drop_column("login_ip_windows", "reason")
    op.drop_column("login_ip_windows", "blocked_at")
