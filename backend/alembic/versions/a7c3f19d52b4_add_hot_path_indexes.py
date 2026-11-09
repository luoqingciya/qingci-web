"""add hot-path indexes

proctor_events(submission_id, event_type)：监控面板的心跳取最新、事件计数与
在线判定都按「答卷 × 事件类型」切，复合索引让 GROUP BY + MAX(id) 走索引内扫描。
posts(status, published_at)：公开侧查询（列表/归档/相邻文章/sitemap）一律是
status=已发布 + published_at 条件/排序。

Revision ID: a7c3f19d52b4
Revises: e41d6201aeb1
Create Date: 2026-11-07 19:05:00.000000

"""

from __future__ import annotations

from collections.abc import Sequence

from alembic import op

revision: str = "a7c3f19d52b4"
down_revision: str | None = "e41d6201aeb1"
branch_labels: str | Sequence[str] | None = None
depends_on: str | Sequence[str] | None = None


def upgrade() -> None:
    op.create_index(
        "ix_proctor_events_submission_event",
        "proctor_events",
        ["submission_id", "event_type"],
    )
    op.create_index("ix_posts_status_published_at", "posts", ["status", "published_at"])


def downgrade() -> None:
    op.drop_index("ix_posts_status_published_at", table_name="posts")
    op.drop_index("ix_proctor_events_submission_event", table_name="proctor_events")
