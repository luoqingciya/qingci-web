"""工作台模块路由（规划书第十章）。

- 待办：CRUD + 状态流转 + 按状态/到期过滤；
- 笔记：CRUD，标签由正文 ``#标签`` 自动提取；
- 仪表盘：聚合最近文章、最近动态与待办统计；
- AI：状态查询 + 待办解析 + 摘要/改写，未启用时由 service 抛 ``AI_DISABLED``。

全部端点需登录（工作台属后台功能）。
"""

from __future__ import annotations

from typing import Annotated, Any

from fastapi import APIRouter, Query

from app.core.config import settings
from app.core.maintenance import get_maintenance_status, run_maintenance
from app.core.pagination import PageDep, page_response
from app.core.response import ok
from app.modules.auth.dependencies import CurrentUser, DbSession
from app.modules.workspace import service
from app.modules.workspace.schemas import (
    NoteCreate,
    NoteUpdate,
    ParseTodoRequest,
    SummarizeRequest,
    TodoCreate,
    TodoStatusUpdate,
    TodoUpdate,
)

router = APIRouter(prefix="/ws", tags=["workspace"])


if not settings.QINGCI_RUST_ROUTES:
    # ---------------- 仪表盘 ----------------

    @router.get("/dashboard", summary="后台仪表盘聚合数据")
    async def get_dashboard(
        user: CurrentUser,
        db: DbSession,
        tz_offset_minutes: Annotated[
            int,
            Query(
                ge=-840,
                le=840,
                description="客户端时区偏移（分钟，JS getTimezoneOffset 语义），用于算今日到期",
            ),
        ] = 0,
    ) -> dict[str, Any]:
        return ok(await service.get_dashboard(db, tz_offset_minutes=tz_offset_minutes))

    # ---------------- 待办 ----------------

    @router.get("/todos", summary="待办列表")
    async def list_todos(
        params: PageDep,
        user: CurrentUser,
        db: DbSession,
        status: Annotated[int | None, Query(ge=0, le=2, description="0 待办 1 完成 2 归档")] = None,
        due: Annotated[str | None, Query(description="today 今日到期 / overdue 已逾期")] = None,
        tz_offset_minutes: Annotated[
            int, Query(ge=-840, le=840, description="客户端时区偏移（分钟）")
        ] = 0,
    ) -> dict[str, Any]:
        items, total = await service.list_todos(
            db, params, status=status, due=due, tz_offset_minutes=tz_offset_minutes
        )
        return page_response(items, total, params)

    @router.post("/todos", status_code=201, summary="新建待办")
    async def create_todo(
        body: TodoCreate,
        user: CurrentUser,
        db: DbSession,
    ) -> dict[str, Any]:
        return ok(await service.create_todo(db, body))

    @router.get("/todos/{todo_id}", summary="待办详情")
    async def get_todo(
        todo_id: int,
        user: CurrentUser,
        db: DbSession,
    ) -> dict[str, Any]:
        return ok(await service.get_todo(db, todo_id))

    @router.patch("/todos/{todo_id}", summary="更新待办")
    async def update_todo(
        todo_id: int,
        body: TodoUpdate,
        user: CurrentUser,
        db: DbSession,
    ) -> dict[str, Any]:
        return ok(await service.update_todo(db, todo_id, body))

    @router.patch("/todos/{todo_id}/status", summary="待办状态流转")
    async def set_todo_status(
        todo_id: int,
        body: TodoStatusUpdate,
        user: CurrentUser,
        db: DbSession,
    ) -> dict[str, Any]:
        return ok(await service.set_todo_status(db, todo_id, body.status))

    @router.delete("/todos/{todo_id}", summary="删除待办")
    async def delete_todo(
        todo_id: int,
        user: CurrentUser,
        db: DbSession,
    ) -> dict[str, Any]:
        await service.delete_todo(db, todo_id)
        return ok(None)

    # ---------------- 笔记 ----------------

    @router.get("/notes", summary="笔记列表")
    async def list_notes(
        params: PageDep,
        user: CurrentUser,
        db: DbSession,
        tag: Annotated[str | None, Query(description="按标签筛选（不含 # 号）")] = None,
    ) -> dict[str, Any]:
        items, total = await service.list_notes(db, params, tag=tag)
        return page_response(items, total, params)

    @router.post("/notes", status_code=201, summary="新建笔记")
    async def create_note(
        body: NoteCreate,
        user: CurrentUser,
        db: DbSession,
    ) -> dict[str, Any]:
        return ok(await service.create_note(db, body))

    @router.get("/notes/{note_id}", summary="笔记详情")
    async def get_note(
        note_id: int,
        user: CurrentUser,
        db: DbSession,
    ) -> dict[str, Any]:
        return ok(await service.get_note(db, note_id))

    @router.patch("/notes/{note_id}", summary="更新笔记")
    async def update_note(
        note_id: int,
        body: NoteUpdate,
        user: CurrentUser,
        db: DbSession,
    ) -> dict[str, Any]:
        return ok(await service.update_note(db, note_id, body))

    @router.delete("/notes/{note_id}", summary="删除笔记")
    async def delete_note(
        note_id: int,
        user: CurrentUser,
        db: DbSession,
    ) -> dict[str, Any]:
        await service.delete_note(db, note_id)
        return ok(None)


# ---------------- AI（规划书 10.3） ----------------


@router.get("/ai/status", summary="AI 功能是否启用")
async def ai_status(
    user: CurrentUser,
) -> dict[str, Any]:
    return ok({"enabled": service.ai_enabled()})


@router.post("/ai/parse-todo", summary="自然语言解析待办")
async def ai_parse_todo(
    body: ParseTodoRequest,
    user: CurrentUser,
) -> dict[str, Any]:
    return ok(await service.parse_todo_with_ai(body.text))


@router.post("/ai/summarize", summary="笔记摘要 / 改写")
async def ai_summarize(
    body: SummarizeRequest,
    user: CurrentUser,
) -> dict[str, Any]:
    return ok(await service.summarize_with_ai(body.text, mode=body.mode))


# ---------------- 数据库自我规整 ----------------


@router.get("/maintenance", summary="数据库表空间统计与自动规整状态")
async def maintenance_status(
    user: CurrentUser,
    db: DbSession,
) -> dict[str, Any]:
    return ok(await get_maintenance_status(db))


@router.post("/maintenance/run", summary="立即执行一次数据库自我规整")
async def maintenance_run(
    user: CurrentUser,
) -> dict[str, Any]:
    return ok(await run_maintenance(trigger="manual"))
