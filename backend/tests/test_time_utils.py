"""时间工具：客户端本地日历日的 UTC 边界换算。"""

from __future__ import annotations

from datetime import datetime

from app.core.utils import client_day_bounds, to_db_utc, to_iso8601


def test_client_day_bounds_utc_offset_zero() -> None:
    now = datetime(2026, 10, 12, 4, 0, 0)

    start, end = client_day_bounds(0, now=now)

    assert start == datetime(2026, 10, 12, 0, 0, 0)
    assert end == datetime(2026, 10, 13, 0, 0, 0)


def test_client_day_bounds_utc_plus_8() -> None:
    """东八区偏移为 -480：本地 10-12 的一天 = UTC 10-11 16:00 ~ 10-12 16:00。"""
    now = datetime(2026, 10, 12, 4, 0, 0)

    start, end = client_day_bounds(-480, now=now)

    assert start == datetime(2026, 10, 11, 16, 0, 0)
    assert end == datetime(2026, 10, 12, 16, 0, 0)


def test_client_day_bounds_utc_minus_5() -> None:
    """西五区偏移为 300。"""
    now = datetime(2026, 10, 12, 4, 0, 0)

    start, end = client_day_bounds(300, now=now)

    assert start == datetime(2026, 10, 11, 5, 0, 0)
    assert end == datetime(2026, 10, 12, 5, 0, 0)


def test_client_day_bounds_is_left_closed_right_open() -> None:
    start, end = client_day_bounds(-480, now=datetime(2026, 10, 12, 4, 0, 0))

    assert (end - start).total_seconds() == 86_400


def test_client_day_bounds_crosses_month_boundary() -> None:
    start, end = client_day_bounds(-480, now=datetime(2026, 11, 1, 1, 0, 0))

    assert start == datetime(2026, 10, 31, 16, 0, 0)
    assert end == datetime(2026, 11, 1, 16, 0, 0)


def test_to_db_utc_converts_aware_to_naive_utc() -> None:
    aware = datetime.fromisoformat("2026-10-12T18:00:00+08:00")

    assert to_db_utc(aware) == datetime(2026, 10, 12, 10, 0, 0)


def test_to_db_utc_passes_through_naive() -> None:
    naive = datetime(2026, 10, 12, 10, 0, 0)

    assert to_db_utc(naive) == naive


def test_to_iso8601_marks_utc_with_z() -> None:
    assert to_iso8601(datetime(2026, 10, 12, 10, 0, 0)) == "2026-10-12T10:00:00Z"
    assert to_iso8601(None) is None
