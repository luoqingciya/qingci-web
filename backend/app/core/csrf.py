"""同站跨子域 CSRF 防护。

**为什么只靠 ``SameSite=Lax`` 不够**：认证 Cookie 是 ``SameSite=Lax``，能挡住
跨「站」的 POST，但挡不住跨「子域」——www / blog / share / exam 与 admin
共享同一主域，浏览器把它们视作**同一个 Site**，因此从任一公开子域发起的
``<form method="post" action="https://admin.域名/api/...">`` 仍会自动携带
管理端 Cookie。只要某个公开子域出现 XSS 或第三方脚本沦陷，就能借管理员
正在登录的浏览器调用后台接口。

**判定规则**（仅作用于写方法 ``POST/PUT/PATCH/DELETE``）：

1. 请求带 ``Origin`` 时，必须是**同源**（scheme + host 与请求本身一致），
   或落在 ``CORS_ORIGINS`` 白名单内（本地开发走 Vite 代理时 Host 已被改写，
   需要这条兜底）；
2. 请求不带 ``Origin`` 时，看 ``Sec-Fetch-Site``：``cross-site`` /
   ``same-site`` 一律拒绝；
3. 两者都没有（curl、cron、服务端调用、测试客户端）则放行——它们不携带
   浏览器 Cookie，也不构成 CSRF 载体。

浏览器对写请求**一定**会带 ``Origin``（Chrome 76+ / Firefox 70+ / Safari 12.1+
起全量），所以第 2、3 条只影响非浏览器客户端。
"""

from __future__ import annotations

from typing import Any

from fastapi import Request
from starlette.middleware.base import BaseHTTPMiddleware
from starlette.responses import JSONResponse

from app.core.config import settings
from app.core.errors import ErrorCode
from app.core.response import fail

WRITE_METHODS = frozenset({"POST", "PUT", "PATCH", "DELETE"})

# ``Sec-Fetch-Site`` 里表示「不是本站发起」的两个取值
_UNTRUSTED_FETCH_SITES = frozenset({"cross-site", "same-site"})


def _request_origin(request: Request) -> str | None:
    """请求自身的来源（scheme://host），兼容反向代理。"""
    host = request.headers.get("host")
    if not host:
        return None
    # OpenResty 终结 TLS，应用侧看到的 scheme 恒为 http，必须读转发头
    forwarded = request.headers.get("x-forwarded-proto")
    scheme = forwarded.split(",")[0].strip() if forwarded else request.url.scheme
    return f"{scheme}://{host}".lower()


def _trusted_origins() -> set[str]:
    """显式放行的跨源（本地开发用；生产环境应留空）。"""
    return {origin.rstrip("/").lower() for origin in settings.cors_origin_list}


def is_same_origin_write(request: Request) -> bool:
    """写请求是否来自本站（或白名单内）。"""
    origin = request.headers.get("origin")
    if origin is not None:
        normalized = origin.rstrip("/").lower()
        if normalized in _trusted_origins():
            return True
        return normalized == _request_origin(request)

    fetch_site = (request.headers.get("sec-fetch-site") or "").strip().lower()
    return fetch_site not in _UNTRUSTED_FETCH_SITES


class SameOriginWriteMiddleware(BaseHTTPMiddleware):
    """拒绝对写方法的跨站请求。"""

    async def dispatch(self, request: Request, call_next: Any) -> Any:
        if request.method in WRITE_METHODS and not is_same_origin_write(request):
            body = fail(int(ErrorCode.FORBIDDEN), "跨站请求已被拒绝")
            return JSONResponse(status_code=403, content=body)
        return await call_next(request)
