"""首页模块 ORM 模型（规划书 5.2）。

``site_config`` 是**单行表**：全站只有一条配置记录，由迁移插入默认行，
后台通过 ``PUT /api/home/config`` 更新。因此不需要多行语义，也不设唯一键。
"""

from __future__ import annotations

from datetime import datetime
from typing import Any

from sqlalchemy import JSON, BigInteger, Boolean, DateTime, String, Text
from sqlalchemy.orm import Mapped, mapped_column

from app.core.database import Base


class SiteConfig(Base):
    """站点配置（单行）。"""

    __tablename__ = "site_config"

    id: Mapped[int] = mapped_column(BigInteger, primary_key=True, autoincrement=True)
    site_name: Mapped[str] = mapped_column(String(64), nullable=False)
    tagline: Mapped[str | None] = mapped_column(String(255))
    #: 站点图标（favicon）：站内路径（/uploads/...）或完整 URL；留空用内置默认
    favicon: Mapped[str | None] = mapped_column(String(255))
    hero_images: Mapped[list[Any] | None] = mapped_column(JSON)
    about_content: Mapped[str | None] = mapped_column(Text)
    footer_text: Mapped[str | None] = mapped_column(String(255))
    social_links: Mapped[list[Any] | None] = mapped_column(JSON)

    icp_enabled: Mapped[bool] = mapped_column(Boolean, nullable=False, default=False)
    icp_number: Mapped[str | None] = mapped_column(String(64))
    icp_link: Mapped[str | None] = mapped_column(String(255))

    police_enabled: Mapped[bool] = mapped_column(Boolean, nullable=False, default=False)
    police_number: Mapped[str | None] = mapped_column(String(64))
    police_link: Mapped[str | None] = mapped_column(String(255))
    police_icon: Mapped[str | None] = mapped_column(String(255))

    # 外观设置（背景图、模糊、遮罩、主色）。
    # 存 JSON 而不是拆成一堆列：这是一组「一起改」的外观参数，
    # 后续再加一项（字体、圆角等）不必每次都动 schema 与迁移。
    # 结构由 ``schemas.ThemeSettings`` 校验，不依赖数据库约束。
    theme: Mapped[dict[str, Any] | None] = mapped_column(JSON)

    updated_at: Mapped[datetime] = mapped_column(DateTime, nullable=False)
