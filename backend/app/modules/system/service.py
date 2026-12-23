"""服务器状态采集服务（底层指标由 Rust `qingci_accel` / `sysinfo` 采集）。"""

from __future__ import annotations

import asyncio
import contextlib
import json
import sys
import time
import urllib.error
import urllib.request
from datetime import timedelta
from pathlib import Path
from typing import Any

from sqlalchemy import select, text
from sqlalchemy.ext.asyncio import AsyncSession

from app import __version__
from app.core import accel
from app.core.config import settings
from app.core.database import check_database
from app.core.maintenance import get_maintenance_status
from app.core.utils import utc_now_naive
from app.modules.ssl.models import SslCertificate

GATEWAY_HEALTH_URL = "http://127.0.0.1:8001/health"


def _read_process_rss_bytes() -> int | None:
    """读取当前 Python 进程常驻内存（Linux `/proc/self/statm` 优先）。"""
    statm = Path("/proc/self/statm")
    if statm.exists():
        try:
            parts = statm.read_text(encoding="ascii").split()
            if len(parts) >= 2:
                import os

                page_size = os.sysconf("SC_PAGE_SIZE")
                return int(parts[1]) * page_size
        except (OSError, ValueError):
            return None
    return None


def _probe_gateway_sync() -> dict[str, Any]:
    started = time.perf_counter()
    try:
        req = urllib.request.Request(GATEWAY_HEALTH_URL, method="GET")
        with urllib.request.urlopen(req, timeout=0.3) as resp:
            status = "up" if 200 <= resp.status < 300 else "offline"
        latency_ms = round((time.perf_counter() - started) * 1000, 2)
        return {"status": status, "latency_ms": latency_ms, "url": GATEWAY_HEALTH_URL}
    except (urllib.error.URLError, TimeoutError, OSError):
        return {"status": "offline", "latency_ms": None, "url": GATEWAY_HEALTH_URL}


async def _collect_ssl_summary(db: AsyncSession) -> dict[str, Any]:
    rows = (
        await db.execute(
            select(
                SslCertificate.status,
                SslCertificate.not_after,
                SslCertificate.renew_before_days,
            )
        )
    ).all()
    now = utc_now_naive()
    total = len(rows)
    active = 0
    expiring_soon = 0
    expired = 0
    failed = 0
    for status, not_after, renew_before_days in rows:
        if not_after is not None:
            if not_after <= now:
                expired += 1
            elif not_after <= now + timedelta(days=int(renew_before_days or 30)):
                expiring_soon += 1
            else:
                active += 1
        elif status == "failed":
            failed += 1
    return {
        "total": total,
        "active": active,
        "expiring_soon": expiring_soon,
        "expired": expired,
        "failed": failed,
        "cert_dir": str(settings.cert_path),
        "reload_hook_configured": bool(settings.CERT_RELOAD_CMD.strip()),
    }


async def _collect_mysql_runtime_metrics(db: AsyncSession) -> dict[str, Any]:
    """采集 MySQL 实时连接水位、InnoDB Buffer Pool 命中率、慢查询与运行时长。"""
    status_rows = (
        await db.execute(
            text(
                "SHOW GLOBAL STATUS WHERE Variable_name IN ("
                "'Threads_connected', 'Threads_running', 'Slow_queries', "
                "'Uptime', 'Questions', 'Innodb_buffer_pool_read_requests', "
                "'Innodb_buffer_pool_reads')"
            )
        )
    ).all()
    var_rows = (
        await db.execute(
            text(
                "SHOW GLOBAL VARIABLES WHERE Variable_name IN ("
                "'max_connections', 'innodb_buffer_pool_size', 'version')"
            )
        )
    ).all()

    st = {str(k): str(v) for k, v in status_rows}
    vr = {str(k): str(v) for k, v in var_rows}

    def _to_int(mapping: dict[str, str], key: str) -> int:
        try:
            return int(mapping.get(key, "0"))
        except ValueError:
            return 0

    read_reqs = _to_int(st, "Innodb_buffer_pool_read_requests")
    disk_reads = _to_int(st, "Innodb_buffer_pool_reads")
    hit_rate: float | None = None
    if read_reqs > 0:
        hit_rate = round(max(0.0, min(100.0, (1.0 - disk_reads / read_reqs) * 100.0)), 2)

    connected = _to_int(st, "Threads_connected")
    max_conn = _to_int(vr, "max_connections")
    conn_pct = round((connected / max_conn) * 100.0, 2) if max_conn > 0 else 0.0

    return {
        "mysql_version": vr.get("version") or None,
        "threads_connected": connected,
        "threads_running": _to_int(st, "Threads_running"),
        "max_connections": max_conn,
        "connection_usage_percent": conn_pct,
        "buffer_pool_size_bytes": _to_int(vr, "innodb_buffer_pool_size"),
        "buffer_pool_hit_rate": hit_rate,
        "slow_queries": _to_int(st, "Slow_queries"),
        "uptime_seconds": _to_int(st, "Uptime"),
        "questions": _to_int(st, "Questions"),
    }


async def collect_server_history(*, limit: int = 360) -> dict[str, Any]:
    raw = await asyncio.to_thread(accel.collect_server_history_json, limit)
    points: list[dict[str, Any]] = json.loads(raw)
    return {
        "interval_seconds": 60,
        "count": len(points),
        "points": points,
    }


async def collect_server_status(db: AsyncSession) -> dict[str, Any]:
    """聚合 Rust 系统指标、应用运行时、数据库、Rust 网关与证书概览。"""
    telemetry_task = asyncio.to_thread(accel.collect_server_status_json)
    gateway_task = asyncio.to_thread(_probe_gateway_sync)

    db_started = time.perf_counter()
    db_ok, db_detail = await check_database()
    db_latency_ms = round((time.perf_counter() - db_started) * 1000, 2)

    db_info: dict[str, Any] = {
        "status": "up" if db_ok else "down",
        "latency_ms": db_latency_ms,
        "detail": db_detail if settings.expose_error_detail else None,
    }
    if db_ok:
        with contextlib.suppress(Exception):
            maint = await get_maintenance_status(db)
            db_info.update(
                {
                    "table_count": maint["table_count"],
                    "total_rows": maint["total_rows"],
                    "data_bytes": maint["data_bytes"],
                    "index_bytes": maint["index_bytes"],
                    "free_bytes": maint["free_bytes"],
                    "maintenance_enabled": maint["enabled"],
                    "maintenance_interval_hours": maint["interval_hours"],
                    "maintenance_last_run": maint["last_run"],
                }
            )
        with contextlib.suppress(Exception):
            db_info.update(await _collect_mysql_runtime_metrics(db))

    ssl_summary = {
        "total": 0,
        "active": 0,
        "expiring_soon": 0,
        "expired": 0,
        "failed": 0,
        "cert_dir": str(settings.cert_path),
        "reload_hook_configured": bool(settings.CERT_RELOAD_CMD.strip()),
    }
    if db_ok:
        with contextlib.suppress(Exception):
            ssl_summary = await _collect_ssl_summary(db)

    raw_telemetry, gateway_info = await asyncio.gather(telemetry_task, gateway_task)
    telemetry: dict[str, Any] = json.loads(raw_telemetry)

    telemetry["app"] = {
        "name": settings.APP_NAME,
        "version": __version__,
        "env": settings.APP_ENV,
        "python_version": f"{sys.version_info.major}.{sys.version_info.minor}.{sys.version_info.micro}",
        "process_rss_bytes": _read_process_rss_bytes(),
        "accel": accel.accel_info(),
    }
    telemetry["database"] = db_info
    telemetry["gateway"] = gateway_info
    telemetry["ssl"] = ssl_summary
    return telemetry
