"""生活分享模块 ORM 模型（规划书 5.4）。

与博客刻意分离：`shares` 与 `posts` 是两张独立表，查询模式、生命周期与扩展方向都不同
（规划书 9.6）。分享是「状态」——短文本 + 图片 + 心情，按时间线倒序浏览。

规划书该表只有 ``created_at``，没有 ``updated_at``：时间线的排序依据是**发布时刻**，
编辑旧动态不应让它跳到时间线顶部，因此这里保持规划书的字段集。
"""

from __future__ import annotations

from datetime import datetime
from typing import Any

from sqlalchemy import JSON, BigInteger, DateTime, String, Text
from sqlalchemy.orm import Mapped, mapped_column

from app.core.database import Base


class Share(Base):
    """一条生活分享（动态）。"""

    __tablename__ = "shares"

    id: Mapped[int] = mapped_column(BigInteger, primary_key=True, autoincrement=True)
    content: Mapped[str] = mapped_column(Text, nullable=False, default="")
    images: Mapped[list[Any] | None] = mapped_column(JSON)
    mood: Mapped[str | None] = mapped_column(String(32))
    created_at: Mapped[datetime] = mapped_column(DateTime, nullable=False)
