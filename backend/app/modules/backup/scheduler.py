"""WebDAV 自动定时备份后台调度协程。

每 10 分钟检查一次数据库中的 ``webdav_configs`` 配置：
- 若 ``enabled=True`` 且 ``auto_interval_hours > 0`` 且已配置 ``url``，
- 且距上次成功备份已超过 ``auto_interval_hours`` 小时，
- 则自动执行备份（内部通过 MySQL ``GET_LOCK`` 保证多 worker 互斥）。
"""

from __future__ import annotations

import asyncio
import contextlib
from datetime import timedelta

from loguru import logger

from app.core.database import SessionLocal
from app.core.utils import utc_now_naive
from app.modules.backup import service

CHECK_INTERVAL_SECONDS = 600  # 每 10 分钟巡检一次
INITIAL_DELAY_SECONDS = 90  # 避开启动峰值与数据库维护首次巡检

_scheduler_task: asyncio.Task[None] | None = None


async def _check_and_run_once() -> None:
    from datetime import UTC, datetime, timezone
    from zoneinfo import ZoneInfo, ZoneInfoNotFoundError

    from app.core.config import settings

    async with SessionLocal() as db:
        cfg = await service.get_or_create_config(db)
        if not cfg.enabled or not cfg.url or cfg.auto_interval_hours <= 0:
            return
        now = utc_now_naive()
        preferred = cfg.preferred_hour
        if preferred is not None and cfg.auto_interval_hours >= 24:
            tz: ZoneInfo | timezone
            try:
                tz = ZoneInfo(settings.LOG_TIMEZONE)
            except ZoneInfoNotFoundError:
                tz = UTC
            local_now = datetime.now(tz)
            if local_now.hour < preferred:
                return
            if cfg.last_backup_at is not None:
                last_local = cfg.last_backup_at.replace(tzinfo=UTC).astimezone(tz)
                if last_local.date() == local_now.date():
                    return
                min_gap = timedelta(hours=max(12, cfg.auto_interval_hours - 12))
                if now - cfg.last_backup_at < min_gap:
                    return
        elif cfg.last_backup_at is not None:
            next_due = cfg.last_backup_at + timedelta(hours=cfg.auto_interval_hours)
            if now < next_due:
                return
    await service.run_backup(requested_mode=None, trigger="auto")


async def _backup_loop() -> None:
    try:
        await asyncio.sleep(INITIAL_DELAY_SECONDS)
        while True:
            try:
                await _check_and_run_once()
            except Exception as exc:
                logger.warning("WebDAV 自动备份巡检异常（将在下个周期重试）: {}", exc)
            await asyncio.sleep(CHECK_INTERVAL_SECONDS)
    except asyncio.CancelledError:
        return


def start_backup_scheduler() -> None:
    """在应用 lifespan 中启动 WebDAV 定时备份协程。"""
    global _scheduler_task
    if _scheduler_task is not None:
        return
    _scheduler_task = asyncio.create_task(_backup_loop())
    logger.info("WebDAV 自动备份调度器已启动 | 巡检周期={}秒", CHECK_INTERVAL_SECONDS)


async def stop_backup_scheduler() -> None:
    """停机时优雅停止 WebDAV 定时备份协程。"""
    global _scheduler_task
    task = _scheduler_task
    _scheduler_task = None
    if task is not None:
        task.cancel()
        with contextlib.suppress(asyncio.CancelledError):
            await task
