"""日志时间的时区处理。

容器默认是 UTC，日志时间会比北京时间少 8 小时，排查时很容易把「几点出的问题」看错。
这里固化两条**互不干扰**的约定：
  1. **日志显示**按 `settings.LOG_TIMEZONE`（默认北京时间）；
  2. **业务时间**一律存 UTC，不随日志时区改动而变。
"""

from __future__ import annotations

from datetime import UTC, datetime, timedelta

from app.core.config import settings
from app.core.logging import _apply_log_timezone
from app.core.utils import utc_now, utc_now_naive


def test_default_log_timezone_is_beijing() -> None:
    assert settings.LOG_TIMEZONE == "Asia/Shanghai"


def test_log_time_is_converted_to_configured_timezone() -> None:
    """日志记录的时间要被转成配置时区。"""
    record: dict[str, object] = {"time": datetime(2026, 10, 14, 11, 0, tzinfo=UTC)}

    _apply_log_timezone(record)  # type: ignore[arg-type]

    moment = record["time"]
    assert isinstance(moment, datetime)
    assert moment.utcoffset() == timedelta(hours=8)
    # UTC 11:00 对应北京时间 19:00
    assert moment.hour == 19


def test_business_time_stays_utc() -> None:
    """改日志时区**不能**把业务时间带偏：入库的必须仍是 UTC。"""
    assert utc_now().utcoffset() == timedelta(0)

    # naive 那个是写 MySQL DATETIME 用的，值应等于 UTC 的墙上时间
    naive = utc_now_naive()
    aware_utc = datetime.now(UTC).replace(tzinfo=None)
    assert abs((aware_utc - naive).total_seconds()) < 5
