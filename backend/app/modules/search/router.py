r"""搜索路由（规划书第十二章）。

| 端点 | 可见性 | 说明 |
|---|---|---|
| `GET /api/search` | 公开 | 聚合搜索，`type=post\|question\|share`，结果按类型分组 |
| `GET /api/search/status` | 需登录 | 索引连通性与文档数 |
| `POST /api/search/rebuild` | 需登录 | 全量重建（定时任务调用） |

**题目检索必须带 `exam_token`**：考题在开考前是保密的，若允许跨考试检索，
任何人都能把别人的卷子搜出来。校验逻辑复用考生入口（未开放的考试一律搜不到）。

重建端点**同步执行**并返回各索引文档数：调用方是定时任务，需要知道这次到底成功没有；
若改成后台任务，调用方只能看到「已提交」。班级规模的站点一次重建在秒级。
"""

from __future__ import annotations

from typing import Annotated, Any, Literal

from fastapi import APIRouter, Query

from app.core.config import settings
from app.core.response import ok
from app.modules.auth.dependencies import CurrentUser, DbSession
from app.modules.search import service

router = APIRouter(prefix="/search", tags=["search"])


if not settings.QINGCI_RUST_ROUTES:

    @router.get("", summary="聚合搜索（公开）")
    async def search(
        db: DbSession,
        q: Annotated[str, Query(min_length=1, max_length=100, description="搜索关键词")],
        type: Annotated[
            Literal["all", "post", "question", "share"],
            Query(description="all 全部 / post 文章 / question 题目 / share 动态"),
        ] = "all",
        exam_token: Annotated[
            str | None, Query(description="检索题目时必填，限定在某场考试内")
        ] = None,
        limit: Annotated[int, Query(ge=1, le=service.MAX_LIMIT)] = service.DEFAULT_LIMIT,
        offset: Annotated[int, Query(ge=0, le=service.MAX_OFFSET)] = 0,
    ) -> dict[str, Any]:
        return ok(
            await service.search(
                db, q, kind=type, exam_token=exam_token, limit=limit, offset=offset
            )
        )

    @router.get("/status", summary="索引状态（需登录）")
    async def index_status(user: CurrentUser) -> dict[str, Any]:
        return ok(await service.status())


@router.post("/rebuild", summary="全量重建索引（需登录，供定时任务调用）")
async def rebuild_index(user: CurrentUser, db: DbSession) -> dict[str, Any]:
    return ok(await service.rebuild(db))
