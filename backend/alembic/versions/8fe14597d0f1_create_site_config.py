"""create site_config

Revision ID: 8fe14597d0f1
Revises: 30fb9f540a47
Create Date: 2026-10-12 11:36:52.749009

"""

from __future__ import annotations

from collections.abc import Sequence

import sqlalchemy as sa
from alembic import op

revision: str = "8fe14597d0f1"
down_revision: str | None = "30fb9f540a47"
branch_labels: str | Sequence[str] | None = None
depends_on: str | Sequence[str] | None = None


def upgrade() -> None:
    op.create_table(
        "site_config",
        sa.Column("id", sa.BigInteger(), autoincrement=True, nullable=False),
        sa.Column("site_name", sa.String(length=64), nullable=False),
        sa.Column("tagline", sa.String(length=255), nullable=True),
        sa.Column("hero_images", sa.JSON(), nullable=True),
        sa.Column("about_content", sa.Text(), nullable=True),
        sa.Column("footer_text", sa.String(length=255), nullable=True),
        sa.Column("social_links", sa.JSON(), nullable=True),
        sa.Column("icp_enabled", sa.Boolean(), nullable=False),
        sa.Column("icp_number", sa.String(length=64), nullable=True),
        sa.Column("icp_link", sa.String(length=255), nullable=True),
        sa.Column("police_enabled", sa.Boolean(), nullable=False),
        sa.Column("police_number", sa.String(length=64), nullable=True),
        sa.Column("police_link", sa.String(length=255), nullable=True),
        sa.Column("police_icon", sa.String(length=255), nullable=True),
        sa.Column("updated_at", sa.DateTime(), nullable=False),
        sa.PrimaryKeyConstraint("id", name=op.f("pk_site_config")),
    )
    # 单行表：迁移期写入默认行，对应规划书 14.6「写入默认 site_config」。
    # 应用侧对缺失行也有兜底默认值，因此即便此行被误删，接口也不会 404。
    op.execute(
        "INSERT INTO site_config ("
        " id, site_name, tagline, hero_images, about_content, footer_text, social_links,"
        " icp_enabled, icp_number, icp_link, police_enabled, police_number, police_link,"
        " police_icon, updated_at"
        ") VALUES ("
        " 1, 'qingci-web', '记录与输出', '[]', '', '© qingci-web', '[]',"
        " 0, NULL, 'https://beian.miit.gov.cn/', 0, NULL, NULL, NULL, UTC_TIMESTAMP()"
        ")"
    )


def downgrade() -> None:
    # 直接删表即可：MySQL 会随表删除索引与外键，不要显式 drop_index（会报 1553）。
    op.drop_table("site_config")
