"""运维中心后台调度协程（多 worker 安全，基于 MySQL GET_LOCK）。

承担两类此前依赖 1Panel 外部计划任务或无告警闭环的巡检：
1. **资源水位巡检**（每 5 分钟）：检查根/数据磁盘与内存（优先容器 cgroup 限额水位），
   超阈值时通过 `ops.service.send_alert` 发送邮件/Webhook（受冷却时间抑制）；
2. **每日待办到期摘要**（每 5 分钟核对一次本地小时）：在配置的 `todo_digest_hour`
   （按 `LOG_TIMEZONE`）每日触发一次待办到期与逾期摘要推送，替代原 1Panel 计划任务。
"""

from __future__ import annotations

import asyncio
import contextlib
import json
from datetime import UTC, datetime, timedelta, timezone
from zoneinfo import ZoneInfo, ZoneInfoNotFoundError

from loguru import logger
from sqlalchemy import select, text

from app.core import accel
from app.core.config import settings
from app.core.database import SessionLocal, engine
from app.core.utils import client_day_bounds
from app.modules.ops import service as ops_service

CHECK_INTERVAL_SECONDS = 300  # 每 5 分钟巡检一次
INITIAL_DELAY_SECONDS = 75
LOCK_NAME = "qingci_ops_monitor"

_scheduler_task: asyncio.Task[None] | None = None


def _local_now() -> datetime:
    tz: ZoneInfo | timezone
    try:
        tz = ZoneInfo(settings.LOG_TIMEZONE)
    except ZoneInfoNotFoundError:
        tz = UTC
    return datetime.now(tz)


async def _check_resource_alerts(
    disk_threshold: int,
    mem_threshold: int,
    recovery_enabled: bool,
) -> None:
    raw = await asyncio.to_thread(accel.collect_server_status_json)
    data = json.loads(raw)
    hostname = (data.get("host") or {}).get("hostname", "unknown")

    # 内存水位：若容器内设置了 cgroup 限额则优先按容器限额计算
    limits = data.get("container_limits") or {}
    mem_pct = limits.get("memory_usage_percent")
    mem_scope = "容器配额内存"
    if mem_pct is None:
        mem_pct = (data.get("memory") or {}).get("usage_percent", 0.0)
        mem_scope = "主机内存"

    async with SessionLocal() as db:
        mem_flag_key = "alert_active:resource:memory"
        mem_active = bool((await ops_service.get_kv_state(db, mem_flag_key) or {}).get("active"))
        if float(mem_pct) >= mem_threshold:
            await ops_service.set_kv_state(db, mem_flag_key, {"active": True})
            await ops_service.send_alert(
                alert_key="resource:memory",
                subject=f"服务器内存告警：{mem_pct:.1f}%（阈值 {mem_threshold}%）",
                body=(
                    f"- 指标范围：{mem_scope}\n"
                    f"- 当前使用率：{mem_pct:.1f}%\n"
                    f"- 告警阈值：{mem_threshold}%\n"
                    f"- 主机名：{hostname}\n"
                    "建议前往后台「服务器」页面排查高占用进程。"
                ),
                level="warning",
            )
        elif mem_active and float(mem_pct) < max(10, mem_threshold - 5):
            await ops_service.set_kv_state(db, mem_flag_key, {"active": False})
            if recovery_enabled:
                await ops_service.send_alert(
                    alert_key="resource:memory",
                    subject=f"服务器内存已恢复：{mem_pct:.1f}%",
                    body=(
                        f"- 指标范围：{mem_scope}\n"
                        f"- 当前使用率：{mem_pct:.1f}%（已低于恢复线 {max(10, mem_threshold - 5)}%）\n"
                        f"- 主机名：{hostname}\n"
                    ),
                    level="info",
                    bypass_cooldown=True,
                    is_recovery=True,
                )

        # 磁盘水位：逐挂载点检查
        for disk in data.get("disks") or []:
            usage = float(disk.get("usage_percent") or 0.0)
            mount = str(disk.get("mount_point") or "/")
            disk_flag_key = f"alert_active:resource:disk:{mount}"
            disk_active = bool(
                (await ops_service.get_kv_state(db, disk_flag_key) or {}).get("active")
            )
            if usage >= disk_threshold:
                await ops_service.set_kv_state(db, disk_flag_key, {"active": True})
                await ops_service.send_alert(
                    alert_key=f"resource:disk:{mount}",
                    subject=f"磁盘空间告警：{mount} 已用 {usage:.1f}%（阈值 {disk_threshold}%）",
                    body=(
                        f"- 挂载点：{mount}\n"
                        f"- 文件系统：{disk.get('fs_type', '-')}\n"
                        f"- 当前使用率：{usage:.1f}%\n"
                        f"- 告警阈值：{disk_threshold}%\n"
                        "请及时清理日志、旧备份或扩容磁盘，防止数据库写入失败。"
                    ),
                    level="error" if usage >= 95 else "warning",
                )
            elif disk_active and usage < max(10, disk_threshold - 5):
                await ops_service.set_kv_state(db, disk_flag_key, {"active": False})
                if recovery_enabled:
                    await ops_service.send_alert(
                        alert_key=f"resource:disk:{mount}",
                        subject=f"磁盘空间已恢复：{mount} 当前 {usage:.1f}%",
                        body=(
                            f"- 挂载点：{mount}\n"
                            f"- 当前使用率：{usage:.1f}%（已低于恢复线 {max(10, disk_threshold - 5)}%）\n"
                        ),
                        level="info",
                        bypass_cooldown=True,
                        is_recovery=True,
                    )


async def _check_daily_todo_digest(target_hour: int) -> None:
    from app.modules.workspace.models import Todo, TodoStatus

    local_now = _local_now()
    if local_now.hour < target_hour:
        return

    today_key = local_now.strftime("%Y-%m-%d")
    async with SessionLocal() as db:
        state = await ops_service.get_kv_state(db, "todo_digest_last_date")
        if state and state.get("date") == today_key:
            return

        # 计算本地时区偏移（分钟，与前端 getTimezoneOffset 符号一致：东八区为 -480）
        utc_offset = local_now.utcoffset() or timedelta(0)
        tz_offset_minutes = -int(utc_offset.total_seconds() // 60)
        day_start, day_end = client_day_bounds(tz_offset_minutes)

        due_today = list(
            (
                await db.execute(
                    select(Todo)
                    .where(
                        Todo.status == int(TodoStatus.PENDING),
                        Todo.due_at.is_not(None),
                        Todo.due_at >= day_start,
                        Todo.due_at < day_end,
                    )
                    .order_by(Todo.due_at.asc())
                )
            )
            .scalars()
            .all()
        )
        overdue = list(
            (
                await db.execute(
                    select(Todo)
                    .where(
                        Todo.status == int(TodoStatus.PENDING),
                        Todo.due_at.is_not(None),
                        Todo.due_at < day_start,
                    )
                    .order_by(Todo.due_at.asc())
                )
            )
            .scalars()
            .all()
        )

        # 无论今日是否有待办，都记录已巡检日期，避免每 5 分钟重复查表
        await ops_service.set_kv_state(db, "todo_digest_last_date", {"date": today_key})
        if not due_today and not overdue:
            return

        lines: list[str] = [f"日期：{today_key}"]
        if overdue:
            lines.append(f"\n【已逾期 {len(overdue)} 项】")
            for item in overdue[:15]:
                lines.append(f"- {item.title}")
        if due_today:
            lines.append(f"\n【今日到期 {len(due_today)} 项】")
            for item in due_today[:15]:
                lines.append(f"- {item.title}")

        await ops_service.send_alert(
            alert_key=f"todo_digest:{today_key}",
            subject=f"待办提醒：逾期 {len(overdue)} 项，今日到期 {len(due_today)} 项",
            body="\n".join(lines),
            level="info",
            bypass_cooldown=True,
        )


async def _run_ops_tick_once() -> None:
    async with engine.connect() as lock_conn:
        got_lock = (
            await lock_conn.execute(text("SELECT GET_LOCK(:name, 0)"), {"name": LOCK_NAME})
        ).scalar()
        if got_lock != 1:
            return
        try:
            async with SessionLocal() as db:
                cfg = await ops_service.get_or_create_alert_config(db)
                enabled = cfg.enabled
                resource_on = cfg.alert_resource_enabled
                disk_th = cfg.disk_threshold_pct
                mem_th = cfg.memory_threshold_pct
                recovery_on = cfg.alert_recovery_enabled
                todo_on = cfg.todo_digest_enabled
                todo_hour = cfg.todo_digest_hour

            if enabled and resource_on:
                await _check_resource_alerts(disk_th, mem_th, recovery_on)
            if enabled and todo_on:
                await _check_daily_todo_digest(todo_hour)
        finally:
            with contextlib.suppress(Exception):
                await lock_conn.execute(text("SELECT RELEASE_LOCK(:name)"), {"name": LOCK_NAME})


async def _ops_loop() -> None:
    try:
        await asyncio.sleep(INITIAL_DELAY_SECONDS)
        while True:
            try:
                await _run_ops_tick_once()
            except Exception as exc:
                logger.warning("运维巡检调度异常（将在下个周期重试）: {}", exc)
            await asyncio.sleep(CHECK_INTERVAL_SECONDS)
    except asyncio.CancelledError:
        return


def start_ops_scheduler() -> None:
    global _scheduler_task
    if _scheduler_task is not None:
        return
    _scheduler_task = asyncio.create_task(_ops_loop())
    logger.info("运维巡检调度器已启动 | 巡检周期={}秒", CHECK_INTERVAL_SECONDS)


async def stop_ops_scheduler() -> None:
    global _scheduler_task
    task = _scheduler_task
    _scheduler_task = None
    if task is not None:
        task.cancel()
        with contextlib.suppress(asyncio.CancelledError):
            await task
