"""密码登录路径的限时 IP 封禁。与账号的指数退避独立，Passkey 可用于恢复。"""

from collections.abc import AsyncIterator
from contextlib import asynccontextmanager
from datetime import timedelta
from ipaddress import IPv6Address, ip_address
from math import ceil

from fastapi import Request
from sqlalchemy import delete, select
from sqlalchemy.dialects.mysql import insert
from sqlalchemy.ext.asyncio import AsyncSession

from app.core.errors import BizError, ErrorCode
from app.core.utils import utc_now_naive
from app.modules.auth.models import LoginIpWindow

LIMIT = 5
WINDOW = timedelta(minutes=10)
BAN = timedelta(minutes=15)
_FAILURES = {
    ErrorCode.PASSWORD_INVALID,
    ErrorCode.TOTP_VERIFY_FAILED,
    ErrorCode.RECOVERY_CODE_INVALID,
}


def client_address(request: Request | None) -> str | None:
    """只使用 ASGI 已按受信代理配置解析的对端，不再解析客户端传入的原始头。"""
    if not request or not request.client:
        return None
    host = request.client.host
    try:
        addr = ip_address(host)
    except ValueError:
        return host[:64]  # 非 IP 的本地传输仅用于会话展示
    if isinstance(addr, IPv6Address) and addr.ipv4_mapped:
        return str(addr.ipv4_mapped)
    return str(addr)


async def _record_failure(db: AsyncSession, ip: str) -> None:
    # 首次插入和重复请求都获得同一主键排它锁，跨 worker 并发时不会丢计数。
    now = utc_now_naive()
    stmt = insert(LoginIpWindow).values(ip_address=ip, failures=0, expires_at=now + WINDOW)
    await db.execute(stmt.on_duplicate_key_update(ip_address=stmt.inserted.ip_address))
    row = (
        await db.scalars(
            select(LoginIpWindow)
            .where(LoginIpWindow.ip_address == ip)
            .with_for_update()
            .execution_options(populate_existing=True)
        )
    ).one()
    if row.expires_at <= now:
        row.failures = 0
        row.expires_at = now + WINDOW
    if row.failures < LIMIT:
        row.failures += 1
        if row.failures == LIMIT:
            row.expires_at = now + BAN
    await db.commit()


@asynccontextmanager
async def guard(db: AsyncSession, request: Request) -> AsyncIterator[None]:
    ip = client_address(request)
    try:
        ip_address(ip or "")
    except ValueError:
        yield
        return
    assert ip
    current = await db.get(LoginIpWindow, ip)
    if current and current.failures >= LIMIT:
        remaining = ceil((current.expires_at - utc_now_naive()).total_seconds())
        if remaining > 0:
            raise BizError(
                ErrorCode.LOGIN_LOCKED,
                f"此 IP 的密码登录已临时暂停，请在 {remaining} 秒后重试或使用 Passkey",
            )
    try:
        yield
    except BizError as exc:
        if exc.code in _FAILURES:
            await db.rollback()
            await _record_failure(db, ip)
        raise


async def reset(db: AsyncSession, ip: str | None) -> None:
    if ip:
        await db.execute(delete(LoginIpWindow).where(LoginIpWindow.ip_address == ip))
