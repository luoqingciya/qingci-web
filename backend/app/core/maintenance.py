"""内置数据库自我规整服务与后台定时调度（零外部依赖）。

设计要点：
1. **多 worker 安全**：通过 MySQL 原生咨询锁 ``GET_LOCK('qingci_db_maintenance', 0)``
   保证 ``--workers 2`` 下同一时刻仅一个 worker 执行规整，不依赖 Redis 或宿主机 cron；
2. **四合一规整**：清理过期会话/Passkey 挑战/2FA 挂起令牌、清理过期考试抓拍、
   清理孤儿上传文件，并对当前库所有基表执行 ``ANALYZE TABLE`` 刷新 InnoDB 索引统计；
3. **非阻塞启动**：应用启动 60 秒后执行首次巡检，之后每隔 ``DB_MAINTENANCE_INTERVAL_HOURS``
   小时自动运行一次，停机时优雅取消。
"""

from __future__ import annotations

import asyncio
import contextlib
import re
from datetime import timedelta
from typing import Any

from loguru import logger
from sqlalchemy import text
from sqlalchemy.ext.asyncio import AsyncSession

from app.core.config import settings
from app.core.database import SessionLocal, engine
from app.core.utils import to_iso8601, utc_now, utc_now_naive

LOCK_NAME = "qingci_db_maintenance"
INITIAL_DELAY_SECONDS = 60
_SAFE_TABLE_RE = re.compile(r"^[a-zA-Z0-9_]+$")

_scheduler_task: asyncio.Task[None] | None = None
_last_run: dict[str, Any] | None = None


async def get_maintenance_status(db: AsyncSession) -> dict[str, Any]:
    """读取当前数据库的表空间统计与最近一次规整摘要。"""
    stmt = text("""
        SELECT
            COUNT(*) AS table_count,
            COALESCE(SUM(TABLE_ROWS), 0) AS total_rows,
            COALESCE(SUM(DATA_LENGTH), 0) AS data_bytes,
            COALESCE(SUM(INDEX_LENGTH), 0) AS index_bytes,
            COALESCE(SUM(DATA_FREE), 0) AS free_bytes
        FROM information_schema.TABLES
        WHERE TABLE_SCHEMA = DATABASE() AND TABLE_TYPE = 'BASE TABLE'
        """)
    row = (await db.execute(stmt)).mappings().one()
    last_run = _last_run
    with contextlib.suppress(Exception):
        from app.modules.ops.service import get_kv_state

        persisted = await get_kv_state(db, "maintenance_last_run")
        if persisted is not None:
            last_run = persisted
    from app.core.runtime_settings import effective_maintenance_config

    eff_interval, _ = effective_maintenance_config()
    return {
        "enabled": eff_interval > 0,
        "interval_hours": eff_interval,
        "table_count": int(row["table_count"] or 0),
        "total_rows": int(row["total_rows"] or 0),
        "data_bytes": int(row["data_bytes"] or 0),
        "index_bytes": int(row["index_bytes"] or 0),
        "free_bytes": int(row["free_bytes"] or 0),
        "last_run": last_run,
    }


async def _analyze_all_tables(db: AsyncSession) -> int:
    """对当前库所有基表执行非阻塞 ANALYZE TABLE，刷新 InnoDB 查询优化器统计。"""
    stmt = text("""
        SELECT TABLE_NAME
        FROM information_schema.TABLES
        WHERE TABLE_SCHEMA = DATABASE() AND TABLE_TYPE = 'BASE TABLE'
        """)
    names = [str(r[0]) for r in (await db.execute(stmt)).all()]
    analyzed = 0
    for name in names:
        if not _SAFE_TABLE_RE.match(name):
            continue
        await db.execute(text(f"ANALYZE TABLE `{name}`"))
        analyzed += 1
    return analyzed


async def run_maintenance(*, trigger: str = "auto") -> dict[str, Any]:
    """执行一次完整的数据库自我规整。若另一 worker 正在执行则直接跳过。"""
    global _last_run
    # 延迟导入业务模块，避免 app.core <-> app.modules.__init__ 循环依赖
    from app.modules.auth import repository as auth_repo
    from app.modules.exam import proctor_service
    from app.modules.upload import cleanup as upload_cleanup

    async with engine.connect() as lock_conn:
        got_lock = (
            await lock_conn.execute(
                text("SELECT GET_LOCK(:name, 0)"),
                {"name": LOCK_NAME},
            )
        ).scalar()
        if got_lock != 1:
            return {"skipped": True, "reason": "已有规整任务正在执行"}

        try:
            async with SessionLocal() as db:
                now = utc_now_naive()
                min_created_at = now - timedelta(days=settings.SESSION_MAX_AGE_DAYS)

                expired_sessions = await auth_repo.purge_expired_sessions(
                    db, now, min_created_at=min_created_at
                )
                expired_pending = await auth_repo.purge_expired_pending_tokens(db, now)
                expired_challenges = await auth_repo.purge_expired_passkey_challenges(db, now)
                await db.commit()

                from app.core.runtime_settings import effective_maintenance_config

                _, eff_snap_days = effective_maintenance_config()
                snap_res = await proctor_service.purge_expired_snapshots(db, days=eff_snap_days)
                orphan_res = await upload_cleanup.purge_orphans(db, dry_run=False)
                purged_audits = 0
                with contextlib.suppress(Exception):
                    from app.modules.ops.service import (
                        get_or_create_alert_config,
                        purge_old_audit_logs,
                    )

                    acfg = await get_or_create_alert_config(db)
                    purged_audits = await purge_old_audit_logs(
                        db, retain_days=max(7, int(acfg.audit_retain_days or 90))
                    )
                analyzed_tables = await _analyze_all_tables(db)
                await db.commit()

                summary: dict[str, Any] = {
                    "skipped": False,
                    "trigger": trigger,
                    "ran_at": to_iso8601(utc_now()),
                    "expired_sessions": expired_sessions,
                    "expired_pending_tokens": expired_pending,
                    "expired_passkey_challenges": expired_challenges,
                    "purged_snapshots": int(snap_res.get("snapshots", 0)),
                    "purged_snapshot_files": int(snap_res.get("files", 0)),
                    "purged_orphan_files": int(orphan_res.get("removed", 0)),
                    "purged_audit_logs": purged_audits,
                    "analyzed_tables": analyzed_tables,
                }
                _last_run = summary
                with contextlib.suppress(Exception):
                    from app.modules.ops.service import set_kv_state

                    await set_kv_state(db, "maintenance_last_run", summary)
            logger.info(
                "数据库自我规整完成 ({}) | 会话={} 2FA={} 挑战={} 抓拍={} 孤儿文件={} 审计={} 表统计={}",
                trigger,
                expired_sessions,
                expired_pending,
                expired_challenges,
                summary["purged_snapshots"],
                summary["purged_orphan_files"],
                purged_audits,
                analyzed_tables,
            )
            return summary
        finally:
            with contextlib.suppress(Exception):
                await lock_conn.execute(
                    text("SELECT RELEASE_LOCK(:name)"),
                    {"name": LOCK_NAME},
                )


async def _maintenance_loop(interval_hours: int) -> None:
    interval_seconds = interval_hours * 3600
    try:
        await asyncio.sleep(INITIAL_DELAY_SECONDS)
        while True:
            try:
                await run_maintenance(trigger="auto")
            except Exception as exc:
                logger.warning("数据库自动规整异常（将在下一周期重试）: {}", exc)
            await asyncio.sleep(interval_seconds)
    except asyncio.CancelledError:
        return


def start_maintenance_scheduler() -> None:
    """在应用 lifespan 中启动内置定时规整协程。"""
    global _scheduler_task
    hours = settings.DB_MAINTENANCE_INTERVAL_HOURS
    if hours <= 0 or _scheduler_task is not None:
        return
    _scheduler_task = asyncio.create_task(_maintenance_loop(hours))
    logger.info("数据库内置自动规整已启用 | 周期={}小时", hours)


async def stop_maintenance_scheduler() -> None:
    """停机时优雅取消内置定时规整协程。"""
    global _scheduler_task
    task = _scheduler_task
    _scheduler_task = None
    if task is not None:
        task.cancel()
        with contextlib.suppress(asyncio.CancelledError):
            await task
