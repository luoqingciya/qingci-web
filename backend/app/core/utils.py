"""通用工具函数。"""

from __future__ import annotations

from datetime import UTC, datetime


def utc_now() -> datetime:
    """返回带 UTC 时区的当前时间。

    全项目禁止使用 ``datetime.now()``（规划书 3.3）：数据库统一存 UTC，
    应用层取时间必须带时区。
    """
    return datetime.now(UTC)


def to_iso8601(value: datetime | None) -> str | None:
    """把 datetime 序列化为 ISO 8601 字符串，UTC 时区以 ``Z`` 结尾。

    例：``2026-10-12T14:30:00Z``
    """
    if value is None:
        return None
    if value.tzinfo is None:
        value = value.replace(tzinfo=UTC)
    return value.astimezone(UTC).isoformat().replace("+00:00", "Z")
