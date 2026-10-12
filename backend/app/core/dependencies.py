"""共享依赖类型别名。

业务路由直接使用这些别名，避免各模块重复书写 ``Depends``。
"""

from __future__ import annotations

from typing import Annotated

from fastapi import Depends
from sqlalchemy.ext.asyncio import AsyncSession

from app.core.database import get_db
from app.core.pagination import PageDep, PageParams

# 数据库会话
DbSession = Annotated[AsyncSession, Depends(get_db)]

__all__ = ["DbSession", "PageDep", "PageParams"]
