"""认证相关依赖。

``require_auth`` 供后台路由统一使用（规划书 6.4）：
未认证或会话过期时抛 ``ErrorCode.UNAUTHENTICATED``，由全局异常处理器转成 401。
"""

from __future__ import annotations

from typing import Annotated

from fastapi import Cookie, Depends, Response
from sqlalchemy.ext.asyncio import AsyncSession

from app.core.database import get_db
from app.core.errors import BizError, ErrorCode
from app.core.security import SESSION_COOKIE_NAME
from app.modules.auth import service
from app.modules.auth.cookies import set_session_cookie
from app.modules.auth.models import User

DbSession = Annotated[AsyncSession, Depends(get_db)]
SessionToken = Annotated[str | None, Cookie(alias=SESSION_COOKIE_NAME)]


async def require_auth(response: Response, db: DbSession, token: SessionToken = None) -> User:
    """要求已登录，返回当前账号；触发滑动续期时同步刷新浏览器 Cookie。"""
    user, renew_max_age = await service.resolve_session_with_renewal(db, token or "")
    if user is None:
        raise BizError(ErrorCode.UNAUTHENTICATED)
    if renew_max_age is not None and token:
        set_session_cookie(response, token, max_age=renew_max_age)
    return user


CurrentUser = Annotated[User, Depends(require_auth)]
