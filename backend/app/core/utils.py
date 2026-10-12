"""通用工具函数。"""

from __future__ import annotations

from datetime import UTC, datetime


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
