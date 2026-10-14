"""工作台模块数据访问层。"""

from __future__ import annotations

import json
from collections.abc import Sequence
from datetime import datetime
from typing import Any

from sqlalchemy import Select, case, func, select
from sqlalchemy.ext.asyncio import AsyncSession
from sqlalchemy.orm.attributes import InstrumentedAttribute

from app.core.utils import utc_now_naive
from app.modules.workspace.models import Note, Todo, TodoStatus

# 排序白名单（规划书 3.2）
TODO_SORT_FIELDS: dict[str, InstrumentedAttribute[Any]] = {
    "created_at": Todo.created_at,
    "updated_at": Todo.updated_at,
    "due_at": Todo.due_at,
    "priority": Todo.priority,
    "id": Todo.id,
}
DEFAULT_TODO_SORT = "created_at"

NOTE_SORT_FIELDS: dict[str, InstrumentedAttribute[Any]] = {
    "created_at": Note.created_at,
    "updated_at": Note.updated_at,
    "id": Note.id,
}
DEFAULT_NOTE_SORT = "updated_at"


# ---------------- todos ----------------


async def get_todo(db: AsyncSession, todo_id: int) -> Todo | None:
    result = await db.execute(select(Todo).where(Todo.id == todo_id))
    return result.scalar_one_or_none()


def build_todo_query(
    *,
    statuses: Sequence[TodoStatus] | None = None,
    keyword: str | None = None,
    due_from: datetime | None = None,
    due_to: datetime | None = None,
) -> Select[Any]:
    """构造待办查询，过滤条件全部可选。"""
    stmt = select(Todo)
    if statuses is not None:
        stmt = stmt.where(Todo.status.in_([int(item) for item in statuses]))
    if keyword:
        pattern = f"%{keyword}%"
        stmt = stmt.where(Todo.title.like(pattern) | Todo.description.like(pattern))
    if due_from is not None:
        stmt = stmt.where(Todo.due_at.is_not(None), Todo.due_at >= due_from)
    if due_to is not None:
        stmt = stmt.where(Todo.due_at.is_not(None), Todo.due_at < due_to)
    return stmt


async def count_todos(db: AsyncSession, **filters: Any) -> int:
    stmt = build_todo_query(**filters)
    return int((await db.execute(select(func.count()).select_from(stmt.subquery()))).scalar_one())


async def todo_dashboard_stats(
    db: AsyncSession, *, now: datetime, day_start: datetime, day_end: datetime
) -> dict[str, int]:
    """仪表盘要的三个待办数字，用**一条条件聚合**查完。

    原来是三次独立 count（pending / due_today / overdue），各自扫一遍同一批行。
    数据量不大，但没有理由付这个成本。

    语义与原来一致：「今日到期」与「逾期」**可以重叠**（今天早上到期的既在今日区间内、
    也早于此刻），这是既有行为，不在这里改。
    """
    is_pending = Todo.status == int(TodoStatus.PENDING)
    has_due = Todo.due_at.is_not(None)

    pending = func.sum(case((is_pending, 1), else_=0))
    due_today = func.sum(
        case(
            (
                is_pending
                & has_due
                & (Todo.due_at >= day_start)
                & (Todo.due_at <= day_end),
                1,
            ),
            else_=0,
        )
    )
    overdue = func.sum(case((is_pending & has_due & (Todo.due_at < now), 1), else_=0))

    row = (await db.execute(select(pending, due_today, overdue))).one()
    return {
        "pending": int(row[0] or 0),
        "due_today": int(row[1] or 0),
        "overdue": int(row[2] or 0),
    }


def build_todo(
    *,
    title: str,
    description: str | None,
    due_at: datetime | None,
    priority: int,
) -> Todo:
    now = utc_now_naive()
    return Todo(
        title=title,
        description=description,
        due_at=due_at,
        priority=priority,
        status=int(TodoStatus.PENDING),
        created_at=now,
        updated_at=now,
    )


async def add_todo(db: AsyncSession, todo: Todo) -> Todo:
    db.add(todo)
    await db.flush()
    return todo


# ---------------- notes ----------------


async def get_note(db: AsyncSession, note_id: int) -> Note | None:
    result = await db.execute(select(Note).where(Note.id == note_id))
    return result.scalar_one_or_none()


def build_note_query(*, keyword: str | None = None, tag: str | None = None) -> Select[Any]:
    stmt = select(Note)
    if keyword:
        stmt = stmt.where(Note.content.like(f"%{keyword}%"))
    if tag:
        # 标签存在 JSON 数组列里，用 MySQL 的 JSON_CONTAINS 判断是否包含。
        # 第二个参数必须是 **JSON 值**，所以字符串要再包一层引号——`json.dumps` 正好做这个；
        # 直接传 `python` 会被当成非法 JSON 而报错。
        stmt = stmt.where(func.json_contains(Note.tags, json.dumps(tag)))
    return stmt


async def count_notes(db: AsyncSession) -> int:
    return int((await db.execute(select(func.count()).select_from(Note))).scalar_one())


def build_note(*, content: str, tags: list[str]) -> Note:
    now = utc_now_naive()
    return Note(content=content, tags=tags, created_at=now, updated_at=now)


async def add_note(db: AsyncSession, note: Note) -> Note:
    db.add(note)
    await db.flush()
    return note
