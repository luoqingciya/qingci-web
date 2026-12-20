"""Track the latest accepted revision for each exam answer."""

import sqlalchemy as sa
from alembic import op

revision = "a26012190001"
down_revision = "f1b2c3d4e506"
branch_labels = None
depends_on = None


def upgrade() -> None:
    op.add_column(
        "exam_answers",
        sa.Column("revision", sa.BigInteger(), nullable=False, server_default="0"),
    )


def downgrade() -> None:
    op.drop_column("exam_answers", "revision")
