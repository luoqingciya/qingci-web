"""密码登录路径的限时 IP 封禁。与账号的指数退避独立，Passkey 可用于恢复。"""

import time
from collections.abc import AsyncIterator
from contextlib import asynccontextmanager
from datetime import timedelta
from ipaddress import IPv6Address, ip_address
from math import ceil

from fastapi import Request
from pydantic import BaseModel, ConfigDict, Field, ValidationError
from sqlalchemy import delete, select
from sqlalchemy.dialects.mysql import insert
from sqlalchemy.ext.asyncio import AsyncSession

from app.core.errors import BizError, ErrorCode
from app.core.utils import utc_now_naive
from app.modules.auth.models import LoginIpWindow, LoginRateBucket
from app.modules.ops.models import OpsKvState

LIMIT = 5
POLICY_KEY = "auth_ip_policy_v1"
_FAILURES: dict[int, str] = {
    ErrorCode.PASSWORD_INVALID: "密码错误",
    ErrorCode.TOTP_VERIFY_FAILED: "动态码验证失败",
    ErrorCode.RECOVERY_CODE_INVALID: "恢复码无效",
}


class Policy(BaseModel):
    model_config = ConfigDict(extra="forbid", strict=True)

    requests_per_minute: int = Field(20, ge=2, le=120)
    burst: int = Field(10, ge=2, le=30)
    failure_limit: int = Field(LIMIT, ge=2, le=30)
    window_minutes: int = Field(10, ge=1, le=1440)
    ban_minutes: int = Field(15, ge=1, le=10080)


async def policy(db: AsyncSession) -> Policy:
    row = await db.get(OpsKvState, POLICY_KEY)
    if row:
        try:
            return Policy.model_validate_json(row.value_json)
        except ValidationError:
            pass
    return Policy.model_validate({})


async def save_policy(db: AsyncSession, value: Policy) -> None:
    previous = await policy(db)
    stmt = insert(OpsKvState).values(
        key=POLICY_KEY, value_json=value.model_dump_json(), updated_at=utc_now_naive()
    )
    await db.execute(
        stmt.on_duplicate_key_update(
            value_json=stmt.inserted.value_json, updated_at=stmt.inserted.updated_at
        )
    )
    if (value.window_minutes, value.failure_limit) != (
        previous.window_minutes,
        previous.failure_limit,
    ):
        await db.execute(delete(LoginIpWindow).where(LoginIpWindow.blocked_at.is_(None)))
    if (value.requests_per_minute, value.burst) != (previous.requests_per_minute, previous.burst):
        await db.execute(delete(LoginRateBucket))
    await db.commit()


async def rate_limit(db: AsyncSession, request: Request) -> None:
    """同 IP 的五个认证入口共用漏桶。只在入桶时持有行锁，不跨密码校验。"""
    ip = client_address(request)
    try:
        ip_address(ip or "")
    except ValueError:
        return
    assert ip
    cfg = await policy(db)
    stmt = insert(LoginRateBucket).values(ip_address=ip, next_ms=0)
    await db.execute(stmt.on_duplicate_key_update(ip_address=stmt.inserted.ip_address))
    row = (
        await db.scalars(
            select(LoginRateBucket)
            .where(LoginRateBucket.ip_address == ip)
            .with_for_update()
            .execution_options(populate_existing=True)
        )
    ).one()
    now = time.time_ns() // 1_000_000
    step = ceil(60000 / cfg.requests_per_minute)
    delay = row.next_ms - now - cfg.burst * step
    if delay > 0:
        await db.rollback()
        raise BizError(
            ErrorCode.RATE_LIMITED, f"登录请求过于频繁，请在 {ceil(delay/1000)} 秒后重试"
        )
    row.next_ms = max(row.next_ms, now) + step
    await db.commit()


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


async def _record_failure(db: AsyncSession, ip: str, failure: int) -> None:
    # 首次插入和重复请求都获得同一主键排它锁，跨 worker 并发时不会丢计数。
    cfg = await policy(db)
    window = timedelta(minutes=cfg.window_minutes)
    now = utc_now_naive().replace(microsecond=0)
    stmt = insert(LoginIpWindow).values(ip_address=ip, failures=0, expires_at=now + window)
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
        row.expires_at = now + window
        row.reason = None
        row.blocked_at = None
    new_ban = False
    if row.blocked_at is None:
        row.failures += 1
        if row.failures >= cfg.failure_limit:
            new_ban = True
            row.blocked_at = now
            row.expires_at = now + timedelta(minutes=cfg.ban_minutes)
            row.reason = f"{cfg.window_minutes} 分钟内验证失败 {row.failures} 次，最后一次为{_FAILURES[failure]}"
    await db.commit()
    if new_ban:
        from app.modules.ops.service import record_audit

        await record_audit(
            "auth",
            "ip_auto_ban",
            level="warning",
            ip_address=ip,
            target=ip,
            detail=f"{row.reason}，暂停 {cfg.ban_minutes} 分钟",
        )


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
    if current and current.blocked_at is not None:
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
            await _record_failure(db, ip, exc.code)
        raise


async def reset(db: AsyncSession, ip: str | None) -> None:
    if ip:
        await db.execute(delete(LoginIpWindow).where(LoginIpWindow.ip_address == ip))
