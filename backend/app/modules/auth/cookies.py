"""会话 Cookie 读写。

规划书 6.4：``HttpOnly + Secure + SameSite=Lax``，本地 ``Secure=false``
（浏览器对 ``localhost`` 豁免 HTTPS 要求）。
"""

from __future__ import annotations

from fastapi import Response

from app.core.config import settings
from app.core.security import SESSION_COOKIE_NAME

_SECONDS_PER_DAY = 86_400


def set_session_cookie(response: Response, token: str, *, max_age: int | None = None) -> None:
    response.set_cookie(
        key=SESSION_COOKIE_NAME,
        value=token,
        max_age=max_age if max_age is not None else settings.SESSION_EXPIRE_DAYS * _SECONDS_PER_DAY,
        httponly=True,
        secure=settings.is_production,
        samesite="lax",
        path="/",
    )


def clear_session_cookie(response: Response) -> None:
    response.delete_cookie(
        key=SESSION_COOKIE_NAME,
        path="/",
        httponly=True,
        secure=settings.is_production,
        samesite="lax",
    )
