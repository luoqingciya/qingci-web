"""工作台模块业务逻辑。

包含三块：待办、快速笔记、后台仪表盘聚合。

仪表盘的跨模块数据通过 **service 层**获取（``blog_service`` / ``share_service``），
依赖方向为 workspace → blog / share，不会成环。
"""

from __future__ import annotations

import re
from typing import Any

from sqlalchemy.ext.asyncio import AsyncSession

from app.core.crud import apply_patch, extract_patch
from app.core.errors import BizError, ErrorCode
from app.core.pagination import PageParams, paginate
from app.core.utils import client_day_bounds, to_iso8601, utc_now, utc_now_naive
from app.modules.blog import repository as blog_repo
from app.modules.blog import service as blog_service
from app.modules.blog.models import PostStatus
from app.modules.exam import submission_repository as submission_repo
from app.modules.share import service as share_service
from app.modules.workspace import repository as repo
from app.modules.workspace.ai import build_ai_service
from app.modules.workspace.models import Note, Todo, TodoStatus
from app.modules.workspace.schemas import (
    NoteCreate,
    NoteUpdate,
    TodoCreate,
    TodoUpdate,
    note_payload,
    todo_payload,
)

# #标签：# 后跟非空白、非 # 的连续字符；中英文标点作为边界
_TAG_PATTERN = re.compile(r"#([^\s#，。！？；：、,.;:!?]+)")
MAX_TAGS = 20
DASHBOARD_PREVIEW = 5


def extract_tags(content: str) -> list[str]:
    """从正文提取 ``#标签``（规划书 10.2：标签自动归类）。"""
    tags: list[str] = []
    for match in _TAG_PATTERN.finditer(content):
        tag = match.group(1).strip()
        if tag and tag not in tags:
            tags.append(tag)
        if len(tags) >= MAX_TAGS:
            break
    return tags


def _resolve_tags(content: str, provided: list[str] | None) -> list[str]:
    """显式传入的标签优先；否则从正文自动提取。"""
    if provided is not None:
        return [tag.strip() for tag in provided if tag.strip()][:MAX_TAGS]
    return extract_tags(content)


# ---------------- 待办 ----------------


async def list_todos(
    db: AsyncSession,
    params: PageParams,
    *,
    status: int | None = None,
    due: str | None = None,
    tz_offset_minutes: int = 0,
) -> tuple[list[dict[str, Any]], int]:
    """待办列表。``due`` 支持 ``today``（今日到期）与 ``overdue``（已逾期）。"""
    now = utc_now_naive()
    statuses = [TodoStatus(status)] if status is not None else None
    due_from = due_to = None

    if due == "today":
        day_start, day_end = client_day_bounds(tz_offset_minutes, now=now)
        due_from, due_to = day_start, day_end
        statuses = statuses or [TodoStatus.PENDING]
    elif due == "overdue":
        due_to = now
        statuses = statuses or [TodoStatus.PENDING]

    stmt = repo.build_todo_query(
        statuses=statuses,
        keyword=params.keyword,
        due_from=due_from,
        due_to=due_to,
    )
    field, order = params.resolve_sort(repo.TODO_SORT_FIELDS, repo.DEFAULT_TODO_SORT)
    column = repo.TODO_SORT_FIELDS[field]
    # 追加 id 次级键：MySQL DATETIME 精度为秒，同秒记录只按主键排序结果不确定
    primary = column.desc if order == "desc" else column.asc
    tiebreaker = Todo.id.desc if order == "desc" else Todo.id.asc
    stmt = stmt.order_by(primary(), tiebreaker())

    rows, total = await paginate(db, stmt, params)
    return [todo_payload(row, now=now) for row in rows], total


async def _require_todo(db: AsyncSession, todo_id: int) -> Todo:
    todo = await repo.get_todo(db, todo_id)
    if todo is None:
        raise BizError(ErrorCode.TODO_NOT_FOUND)
    return todo


async def get_todo(db: AsyncSession, todo_id: int) -> dict[str, Any]:
    todo = await _require_todo(db, todo_id)
    return todo_payload(todo, now=utc_now_naive())


async def create_todo(db: AsyncSession, payload: TodoCreate) -> dict[str, Any]:
    todo = repo.build_todo(
        title=payload.title.strip(),
        description=payload.description,
        due_at=payload.due_at,
        priority=payload.priority,
    )
    await repo.add_todo(db, todo)
    await db.commit()
    await db.refresh(todo)
    return todo_payload(todo, now=utc_now_naive())


async def update_todo(db: AsyncSession, todo_id: int, payload: TodoUpdate) -> dict[str, Any]:
    todo = await _require_todo(db, todo_id)

    values = extract_patch(payload, not_null_fields=("title",))
    if "title" in values:
        values["title"] = values["title"].strip()

    apply_patch(todo, values)

    await db.commit()
    await db.refresh(todo)
    return todo_payload(todo, now=utc_now_naive())


async def set_todo_status(db: AsyncSession, todo_id: int, status: int) -> dict[str, Any]:
    todo = await _require_todo(db, todo_id)

    todo.status = int(TodoStatus(status))
    todo.updated_at = utc_now_naive()
    await db.commit()
    await db.refresh(todo)
    return todo_payload(todo, now=utc_now_naive())


async def delete_todo(db: AsyncSession, todo_id: int) -> None:
    todo = await _require_todo(db, todo_id)
    await db.delete(todo)
    await db.commit()


# ---------------- 笔记 ----------------


async def list_notes(
    db: AsyncSession, params: PageParams, *, tag: str | None = None
) -> tuple[list[dict[str, Any]], int]:
    stmt = repo.build_note_query(keyword=params.keyword, tag=tag)
    field, order = params.resolve_sort(repo.NOTE_SORT_FIELDS, repo.DEFAULT_NOTE_SORT)
    column = repo.NOTE_SORT_FIELDS[field]
    primary = column.desc if order == "desc" else column.asc
    tiebreaker = Note.id.desc if order == "desc" else Note.id.asc
    stmt = stmt.order_by(primary(), tiebreaker())

    rows, total = await paginate(db, stmt, params)
    return [note_payload(row) for row in rows], total


async def get_note(db: AsyncSession, note_id: int) -> dict[str, Any]:
    note = await repo.get_note(db, note_id)
    if note is None:
        raise BizError(ErrorCode.NOTE_NOT_FOUND)
    return note_payload(note)


async def create_note(db: AsyncSession, payload: NoteCreate) -> dict[str, Any]:
    note = repo.build_note(
        content=payload.content,
        tags=_resolve_tags(payload.content, payload.tags),
    )
    await repo.add_note(db, note)
    await db.commit()
    await db.refresh(note)
    return note_payload(note)


async def update_note(db: AsyncSession, note_id: int, payload: NoteUpdate) -> dict[str, Any]:
    note = await repo.get_note(db, note_id)
    if note is None:
        raise BizError(ErrorCode.NOTE_NOT_FOUND)

    values = extract_patch(payload, not_null_fields=("content",))

    content = values.get("content", note.content)
    if "content" in values:
        note.content = values["content"]
    # 标签：显式传入优先；只改正文时按新正文重新提取，保持「自动归类」语义
    if "tags" in values:
        note.tags = _resolve_tags(content, values["tags"])
    elif "content" in values:
        note.tags = extract_tags(content)

    note.updated_at = utc_now_naive()
    await db.commit()
    await db.refresh(note)
    return note_payload(note)


async def delete_note(db: AsyncSession, note_id: int) -> None:
    note = await repo.get_note(db, note_id)
    if note is None:
        raise BizError(ErrorCode.NOTE_NOT_FOUND)
    await db.delete(note)
    await db.commit()


# ---------------- 仪表盘（规划书 10.4） ----------------


async def get_dashboard(db: AsyncSession, *, tz_offset_minutes: int = 0) -> dict[str, Any]:
    """后台仪表盘聚合数据。

    「今日到期」按**客户端本地日历日**计算，因此需要前端传时区偏移
    （见 ``core.utils.client_day_bounds``）。
    """
    now = utc_now_naive()
    day_start, day_end = client_day_bounds(tz_offset_minutes, now=now)

    preview = PageParams(page=1, page_size=DASHBOARD_PREVIEW)
    recent_posts, _ = await blog_service.list_posts(
        db, preview, statuses=None, default_sort="updated_at"
    )
    recent_shares, _ = await share_service.list_shares(db, preview)
    review_groups = await submission_repo.pending_review_groups(db)
    due = await db.scalars(
        repo.build_todo_query(statuses=[TodoStatus.PENDING], due_to=day_end)
        .order_by(Todo.due_at, Todo.priority.desc(), Todo.id)
        .limit(DASHBOARD_PREVIEW)
    )

    return {
        "recent_posts": recent_posts,
        "recent_shares": recent_shares,
        # 三个数字合并成一条条件聚合（原来三次独立 count，各扫一遍同样的行）
        "todos": await repo.todo_dashboard_stats(db, now=now, day_start=day_start, day_end=day_end),
        "notes_count": await repo.count_notes(db),
        "drafts_count": await blog_repo.count_posts(db, statuses=[PostStatus.DRAFT]),
        # 待评判答卷数（规划书 10.4 的红点）
        "pending_reviews": sum(group["count"] for group in review_groups),
        "review_groups": review_groups[:DASHBOARD_PREVIEW],
        "due_tasks": [todo_payload(row, now=now) for row in due],
        "generated_at": to_iso8601(now),
    }


# ---------------- AI（规划书 10.3） ----------------


def ai_enabled() -> bool:
    return build_ai_service().enabled


async def parse_todo_with_ai(text: str) -> dict[str, Any]:
    """自然语言 → 待办字段。未启用时抛 ``AI_DISABLED``。"""
    ai = build_ai_service()
    parsed = await ai.parse_todo(text, now_iso=to_iso8601(utc_now()) or "")
    return {"enabled": True, "parsed": parsed}


async def summarize_with_ai(text: str, *, mode: str = "summary") -> dict[str, Any]:
    """笔记摘要 / 改写。"""
    ai = build_ai_service()
    result = await ai.summarize(text, mode=mode)
    return {"enabled": True, "result": result}
