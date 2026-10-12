"""工作台模块 ORM 模型（规划书 5.5）。

- ``todos``：待办清单，``priority`` 0–3、``status`` 0 待办 / 1 完成 / 2 归档；
- ``notes``：快速笔记，正文为 Markdown，``tags`` 用 JSON 存标签数组。
"""

from __future__ import annotations

from datetime import datetime
from enum import IntEnum
from typing import Any

from sqlalchemy import JSON, BigInteger, DateTime, String, Text
from sqlalchemy.dialects.mysql import TINYINT
from sqlalchemy.orm import Mapped, mapped_column

from app.core.database import Base


class TodoStatus(IntEnum):
    """待办状态（规划书 5.5：0 待办 1 完成 2 归档）。"""

    PENDING = 0
    DONE = 1
    ARCHIVED = 2


class TodoPriority(IntEnum):
    """待办优先级（规划书 5.5：0–3）。"""

    NONE = 0
    LOW = 1
    MEDIUM = 2
    HIGH = 3


class Todo(Base):
    """待办事项。"""

    __tablename__ = "todos"

    id: Mapped[int] = mapped_column(BigInteger, primary_key=True, autoincrement=True)
    title: Mapped[str] = mapped_column(String(255), nullable=False)
    description: Mapped[str | None] = mapped_column(Text)
    due_at: Mapped[datetime | None] = mapped_column(DateTime, index=True)
    priority: Mapped[int] = mapped_column(TINYINT, nullable=False, default=TodoPriority.NONE)
    status: Mapped[int] = mapped_column(
        TINYINT, nullable=False, default=TodoStatus.PENDING, index=True
    )
    created_at: Mapped[datetime] = mapped_column(DateTime, nullable=False)
    updated_at: Mapped[datetime] = mapped_column(DateTime, nullable=False)


class Note(Base):
    """快速笔记。"""

    __tablename__ = "notes"

    id: Mapped[int] = mapped_column(BigInteger, primary_key=True, autoincrement=True)
    content: Mapped[str] = mapped_column(Text, nullable=False)
    tags: Mapped[list[Any] | None] = mapped_column(JSON)
    created_at: Mapped[datetime] = mapped_column(DateTime, nullable=False)
    updated_at: Mapped[datetime] = mapped_column(DateTime, nullable=False)
