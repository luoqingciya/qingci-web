"""通用工具函数。"""

from __future__ import annotations

from collections.abc import Mapping
from datetime import UTC, datetime, timedelta


def utc_now() -> datetime:
    """返回带 UTC 时区的当前时间。

    全项目禁止使用 ``datetime.now()``（规划书 3.3）：数据库统一存 UTC，
    应用层取时间必须带时区。
    """
    return datetime.now(UTC)


def utc_now_naive() -> datetime:
    """返回不带时区信息的 UTC 当前时间，用于写入 MySQL ``DATETIME``。

    MySQL 的 ``DATETIME`` 不保存时区，直接写入带 tzinfo 的值会丢失时区且
    与读回值（naive）比较时抛 ``TypeError``。因此凡是入库或与库内值比较，
    一律用本函数，保证比较双方都是 naive UTC。
    """
    return datetime.now(UTC).replace(tzinfo=None)


def to_db_utc(value: datetime) -> datetime:
    """把任意 datetime 归一化为 naive UTC，供写入数据库使用。"""
    if value.tzinfo is None:
        return value
    return value.astimezone(UTC).replace(tzinfo=None)


def to_iso8601(value: datetime | None) -> str | None:
    """把 datetime 序列化为 ISO 8601 字符串，UTC 时区以 ``Z`` 结尾。

    例：``2026-10-12T14:30:00Z``
    """
    if value is None:
        return None
    if value.tzinfo is None:
        value = value.replace(tzinfo=UTC)
    return value.astimezone(UTC).isoformat().replace("+00:00", "Z")


def client_day_bounds(
    tz_offset_minutes: int = 0, *, now: datetime | None = None
) -> tuple[datetime, datetime]:
    """返回客户端「今天」在 UTC 下的起止时刻（左闭右开）。

    数据库统一存 UTC，但「今日到期」是按**用户本地日历日**定义的，
    服务端不知道客户端时区，因此由客户端把偏移传进来。

    ``tz_offset_minutes`` 沿用 JS ``Date.getTimezoneOffset()`` 的语义：
    值为「UTC 减本地」的分钟数，东八区为 ``-480``。

    例：UTC 时刻 2026-10-12 04:00、偏移 -480（UTC+8）时，
    本地为 10-12 12:00，本地日区间 10-12 00:00 ~ 10-13 00:00，
    换算成 UTC 即 10-11 16:00 ~ 10-12 16:00。
    """
    reference = now if now is not None else utc_now_naive()
    offset = timedelta(minutes=tz_offset_minutes)
    local_now = reference - offset
    local_start = local_now.replace(hour=0, minute=0, second=0, microsecond=0)
    return local_start + offset, local_start + timedelta(days=1) + offset


def resolve_client_ip(headers: Mapping[str, str], fallback: str | None = None) -> str | None:
    """取客户端真实 IP（规划书 11.6）。

    生产环境前面有 1Panel OpenResty 反向代理，直连地址永远是代理自身，
    因此优先读 ``X-Forwarded-For`` 的第一段（最靠近客户端的那个），
    其次 ``X-Real-IP``，最后才用直连地址。

    只取第一段是刻意的：后续段由各级代理追加，可被伪造；
    而第一段由最外层代理写入，相对可信。
    """
    forwarded = headers.get("x-forwarded-for")
    if forwarded:
        first = forwarded.split(",")[0].strip()
        if first:
            return first[:64]
    real_ip = headers.get("x-real-ip")
    if real_ip and real_ip.strip():
        return real_ip.strip()[:64]
    return fallback[:64] if fallback else None
