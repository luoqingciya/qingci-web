"""分页、排序、过滤（规划书 3.2）。

请求参数：``page`` / ``page_size`` / ``sort_by`` / ``order`` / ``keyword``

约束：

- ``page`` 从 1 开始，小于 1 直接报参数错误；
- ``page_size`` 最大 100，超出按 100 截断（不报错）；
- ``sort_by`` 非白名单回退默认字段；
- ``order`` 只接受 ``asc`` / ``desc``，其它值报参数错误；
- 总数为 0 时返回空数组。
"""

from __future__ import annotations

from collections.abc import Mapping, Sequence
from dataclasses import dataclass
from typing import Annotated, Any, Generic, Literal, TypeVar

from fastapi import Depends, Query
from pydantic import BaseModel
from sqlalchemy import Select, func, select
from sqlalchemy.ext.asyncio import AsyncSession

from app.core.response import ok

MAX_PAGE_SIZE = 100
DEFAULT_PAGE_SIZE = 20
Order = Literal["asc", "desc"]

T = TypeVar("T")


@dataclass(slots=True)
class PageParams:
    """已归一化的分页参数。"""

    page: int = 1
    page_size: int = DEFAULT_PAGE_SIZE
    sort_by: str | None = None
    order: Order = "desc"
    keyword: str | None = None

    @property
    def offset(self) -> int:
        return (self.page - 1) * self.page_size

    @property
    def limit(self) -> int:
        return self.page_size

    def resolve_sort(
        self,
        whitelist: Sequence[str] | Mapping[str, Any],
        default_sort: str,
    ) -> tuple[str, Order]:
        """解析排序字段：非白名单回退默认值。返回 ``(字段名, 方向)``。"""
        allowed = set(whitelist)
        field = self.sort_by if self.sort_by in allowed else default_sort
        return field, self.order


def page_params(
    page: Annotated[int, Query(ge=1, description="页码，从 1 开始")] = 1,
    page_size: Annotated[int, Query(ge=1, description="每页条数，最大 100")] = DEFAULT_PAGE_SIZE,
    sort_by: Annotated[str | None, Query(max_length=64, description="排序字段，白名单校验")] = None,
    order: Annotated[Order, Query(description="排序方向：asc / desc")] = "desc",
    keyword: Annotated[str | None, Query(max_length=100, description="模糊搜索关键词")] = None,
) -> PageParams:
    """FastAPI 依赖：解析并归一化分页参数。"""
    if page_size > MAX_PAGE_SIZE:
        page_size = MAX_PAGE_SIZE
    keyword = keyword.strip() if keyword else None
    return PageParams(
        page=page,
        page_size=page_size,
        sort_by=sort_by,
        order=order,
        keyword=keyword or None,
    )


PageDep = Annotated[PageParams, Depends(page_params)]


class PageResult(BaseModel, Generic[T]):
    """分页响应体。"""

    items: list[T]
    total: int
    page: int
    page_size: int

    @classmethod
    def build(cls, items: Sequence[T], total: int, params: PageParams) -> PageResult[T]:
        return cls(items=list(items), total=total, page=params.page, page_size=params.page_size)


def page_response(items: Sequence[Any], total: int, params: PageParams) -> dict[str, Any]:
    """构造分页成功响应体（已套统一响应格式）。"""
    return ok(
        {
            "items": list(items),
            "total": total,
            "page": params.page,
            "page_size": params.page_size,
        }
    )


async def paginate(
    db: AsyncSession,
    stmt: Select[Any],
    params: PageParams,
) -> tuple[list[Any], int]:
    """执行「总数 + 当页数据」两次查询，返回 ``(rows, total)``。

    ``stmt`` 需已包含过滤与排序条件。
    """
    count_stmt = select(func.count()).select_from(stmt.order_by(None).subquery())
    total = int((await db.execute(count_stmt)).scalar_one())
    if total == 0:
        return [], 0
    result = await db.execute(stmt.offset(params.offset).limit(params.limit))
    return list(result.scalars().all()), total
