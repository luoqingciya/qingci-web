"""create wrong questions table

Revision ID: c4d8e21a97b3
Revises: a7c3f19d52b4
Create Date: 2026-11-11 09:30:00.000000

"""

from __future__ import annotations

from collections.abc import Sequence

import sqlalchemy as sa
from alembic import op

revision: str = "c4d8e21a97b3"
down_revision: str | None = "a7c3f19d52b4"
branch_labels: str | Sequence[str] | None = None
depends_on: str | Sequence[str] | None = None


def upgrade() -> None:
    op.create_table(
        "wrong_questions",
        sa.Column("id", sa.BigInteger(), autoincrement=True, nullable=False),
        sa.Column("question_id", sa.BigInteger(), nullable=False),
        sa.Column("learner_key", sa.String(length=64), nullable=False),
        sa.Column("wrong_count", sa.Integer(), nullable=False, server_default="1"),
        sa.Column("stage", sa.Integer(), nullable=False, server_default="0"),
        sa.Column("next_review_at", sa.DateTime(), nullable=True),
        sa.Column("last_wrong_at", sa.DateTime(), nullable=False),
        sa.Column("last_correct_at", sa.DateTime(), nullable=True),
        sa.Column("created_at", sa.DateTime(), nullable=False),
        sa.Column("updated_at", sa.DateTime(), nullable=False),
        sa.ForeignKeyConstraint(
            ["question_id"],
            ["exam_questions.id"],
            name=op.f("fk_wrong_questions_question_id_exam_questions"),
            ondelete="CASCADE",
        ),
        sa.PrimaryKeyConstraint("id", name=op.f("pk_wrong_questions")),
        sa.UniqueConstraint(
            "question_id", "learner_key", name=op.f("uq_wrong_questions_question_learner")
        ),
    )
    op.create_index(
        op.f("ix_wrong_questions_learner"), "wrong_questions", ["learner_key"], unique=False
    )


def downgrade() -> None:
    # 降级只写 drop_table（索引随表删除）：MySQL 外键依赖索引，
    # 先删索引会报 1553（见 docs/database.md 的迁移约定）
    op.drop_table("wrong_questions")
