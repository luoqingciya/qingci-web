"""工作台模块请求 / 响应模型。

时间字段：``due_at`` 建议由客户端传**带偏移的** ISO 8601（如
``2026-10-12T18:00:00+08:00``），服务端统一归一化为 UTC 存储；
若传不带偏移的值，按 UTC 解释。
"""

from __future__ import annotations

from datetime import datetime
from typing import Literal

from pydantic import BaseModel, Field, field_validator

from app.core.utils import to_db_utc, to_iso8601
from app.modules.workspace.models import Note, Todo, TodoStatus

MAX_TITLE_LENGTH = 255
MAX_NOTE_LENGTH = 20000


class TodoCreate(BaseModel):
    title: str = Field(min_length=1, max_length=MAX_TITLE_LENGTH)
    description: str | None = None
    due_at: datetime | None = None
    priority: int = Field(default=0, ge=0, le=3)

    @field_validator("due_at")
    @classmethod
    def _normalize_due_at(cls, value: datetime | None) -> datetime | None:
        return to_db_utc(value) if value is not None else None


class TodoUpdate(BaseModel):
    """部分更新；未传的字段保持不变。"""

    title: str | None = Field(default=None, min_length=1, max_length=MAX_TITLE_LENGTH)
    description: str | None = None
    due_at: datetime | None = None
    priority: int | None = Field(default=None, ge=0, le=3)

    @field_validator("due_at")
    @classmethod
    def _normalize_due_at(cls, value: datetime | None) -> datetime | None:
        return to_db_utc(value) if value is not None else None


class TodoStatusUpdate(BaseModel):
    """状态流转：0 待办 / 1 完成 / 2 归档。"""

    status: int = Field(ge=0, le=2)


class TodoOut(BaseModel):
    id: int
    title: str
    description: str | None = None
    due_at: str | None = None
    priority: int
    status: int
    overdue: bool = False
    created_at: str | None = None
    updated_at: str | None = None


def todo_payload(todo: Todo, *, now: datetime) -> dict[str, object]:
    """把 Todo 转为响应字典，并顺带算出是否逾期。"""
    return {
        "id": todo.id,
        "title": todo.title,
        "description": todo.description,
        "due_at": to_iso8601(todo.due_at),
        "priority": int(todo.priority),
        "status": int(todo.status),
        # 只有未完成且已过期的才叫逾期
        "overdue": bool(
            todo.due_at is not None
            and int(todo.status) == int(TodoStatus.PENDING)
            and todo.due_at < now
        ),
        "created_at": to_iso8601(todo.created_at),
        "updated_at": to_iso8601(todo.updated_at),
    }


class NoteCreate(BaseModel):
    content: str = Field(min_length=1, max_length=MAX_NOTE_LENGTH)
    tags: list[str] | None = Field(default=None, max_length=20)


class NoteUpdate(BaseModel):
    content: str | None = Field(default=None, min_length=1, max_length=MAX_NOTE_LENGTH)
    tags: list[str] | None = Field(default=None, max_length=20)


class NoteOut(BaseModel):
    id: int
    content: str
    tags: list[str] = Field(default_factory=list)
    created_at: str | None = None
    updated_at: str | None = None


def note_payload(note: Note) -> dict[str, object]:
    return {
        "id": note.id,
        "content": note.content,
        "tags": list(note.tags or []),
        "created_at": to_iso8601(note.created_at),
        "updated_at": to_iso8601(note.updated_at),
    }


class ParseTodoRequest(BaseModel):
    """把自然语言解析成待办字段（规划书 10.1）。"""

    text: str = Field(min_length=1, max_length=500)


class SummarizeRequest(BaseModel):
    """笔记摘要 / 改写（规划书 10.3）。"""

    text: str = Field(min_length=1, max_length=MAX_NOTE_LENGTH)
    mode: Literal["summary", "rewrite"] = "summary"


class AIResult(BaseModel):
    """AI 调用结果。``enabled`` 便于前端判断是否需要展示 AI 入口。"""

    enabled: bool = True
    result: str = ""
    parsed: dict[str, object] | None = None
