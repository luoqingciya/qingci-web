"""域名 SSL 证书自动续签后台调度协程。

每 6 小时巡检一次 ``ssl_certificates`` 表：
- 仅处理 ``source='acme'`` 且 ``auto_renew=True`` 的证书；
- 若尚未签发或距离过期不足 ``renew_before_days`` 天则自动发起续签；
- 失败记录 6 小时内不重复重试，避免触发 CA 速率限制；
- 通过 MySQL ``GET_LOCK('qingci_ssl_auto_renew', 0)`` 保证多 worker 互斥。
"""

from __future__ import annotations

import asyncio
import contextlib
from datetime import timedelta

from loguru import logger
from sqlalchemy import select, text

from app.core.database import SessionLocal, engine
from app.core.utils import utc_now_naive
from app.modules.ssl import service
from app.modules.ssl.models import SslCertificate

CHECK_INTERVAL_SECONDS = 21600  # 每 6 小时巡检一次
INITIAL_DELAY_SECONDS = 120  # 避开启动峰值
RETRY_COOLDOWN_HOURS = 6
LOCK_NAME = "qingci_ssl_auto_renew"

_scheduler_task: asyncio.Task[None] | None = None


async def _check_and_renew_once() -> None:
    async with engine.connect() as lock_conn:
        got_lock = (
            await lock_conn.execute(
                text("SELECT GET_LOCK(:name, 0)"),
                {"name": LOCK_NAME},
            )
        ).scalar()
        if got_lock != 1:
            return
        try:
            now = utc_now_naive()
            due_ids: list[int] = []
            expiring_alerts: list[tuple[int, str, int]] = []
            async with SessionLocal() as db:
                from app.modules.ops import service as ops_service

                alert_cfg = await ops_service.get_or_create_alert_config(db)
                alert_ssl_failure = alert_cfg.enabled and alert_cfg.alert_ssl_failure
                expiring_days = alert_cfg.alert_ssl_expiring_days if alert_cfg.enabled else 0

                all_rows = (await db.execute(select(SslCertificate))).scalars().all()
                for row in all_rows:
                    if expiring_days > 0 and row.not_after is not None:
                        rem_days = (row.not_after - now).days
                        if rem_days <= expiring_days:
                            expiring_alerts.append((row.id, row.primary_domain, rem_days))

                    if not (
                        row.source == "acme"
                        and row.auto_renew
                        and row.dns_account_id is not None
                        and row.acme_account_id is not None
                    ):
                        continue
                    if row.status == "failed" and row.updated_at > now - timedelta(
                        hours=RETRY_COOLDOWN_HOURS
                    ):
                        continue
                    if row.not_after is None:
                        due_ids.append(row.id)
                        continue
                    if row.not_after <= now + timedelta(days=int(row.renew_before_days or 30)):
                        due_ids.append(row.id)

            for cert_id in due_ids:
                try:
                    await service.issue_certificate(cert_id, trigger="auto")
                    logger.info("SSL 自动续签成功 | cert_id={}", cert_id)
                except Exception as exc:
                    logger.warning("SSL 自动续签失败 | cert_id={} err={}", cert_id, exc)
                    if alert_ssl_failure:
                        await ops_service.send_alert(
                            alert_key=f"ssl:renew_failed:{cert_id}",
                            subject=f"SSL 证书自动续签失败（ID={cert_id}）",
                            body=f"证书 ID={cert_id} 自动续签失败：\n\n{exc}\n\n请登录后台「证书」页查看签发日志并排查 DNS 账户或网络连通性。",
                            level="error",
                        )

            for cert_id, domain, rem_days in expiring_alerts:
                status_text = "已过期" if rem_days <= 0 else f"剩余 {rem_days} 天过期"
                await ops_service.send_alert(
                    alert_key=f"ssl:expiring:{cert_id}",
                    subject=f"SSL 证书临期预警：{domain}（{status_text}）",
                    body=f"域名 {domain}（证书 ID={cert_id}）当前{status_text}，请前往后台「证书」页确认自动续签状态或手动更新证书。",
                    level="error" if rem_days <= 3 else "warning",
                )
        finally:
            await lock_conn.execute(text("SELECT RELEASE_LOCK(:name)"), {"name": LOCK_NAME})


async def _ssl_loop() -> None:
    try:
        await asyncio.sleep(INITIAL_DELAY_SECONDS)
        while True:
            try:
                await _check_and_renew_once()
            except Exception as exc:
                logger.warning("SSL 自动续签巡检异常（将在下个周期重试）: {}", exc)
            await asyncio.sleep(CHECK_INTERVAL_SECONDS)
    except asyncio.CancelledError:
        return


def start_ssl_scheduler() -> None:
    """在应用 lifespan 中启动 SSL 自动续签协程。"""
    global _scheduler_task
    if _scheduler_task is not None:
        return
    _scheduler_task = asyncio.create_task(_ssl_loop())
    logger.info("SSL 自动续签调度器已启动 | 巡检周期={}秒", CHECK_INTERVAL_SECONDS)


async def stop_ssl_scheduler() -> None:
    """停机时优雅停止 SSL 自动续签协程。"""
    global _scheduler_task
    task = _scheduler_task
    _scheduler_task = None
    if task is not None:
        task.cancel()
        with contextlib.suppress(asyncio.CancelledError):
            await task
