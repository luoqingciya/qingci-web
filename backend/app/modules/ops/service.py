"""运维中心核心服务：主动告警（SMTP + 多平台 Webhook）、审计日志、运行日志读取与跨 worker KV 状态。"""

from __future__ import annotations

import asyncio
import base64
import contextlib
import hashlib
import hmac
import json
import re
import smtplib
import ssl
import time
import urllib.error
import urllib.parse
import urllib.request
from collections.abc import Iterator
from datetime import timedelta
from pathlib import Path
from typing import Any

from cryptography.fernet import Fernet, InvalidToken
from loguru import logger
from sqlalchemy import desc, func, select
from sqlalchemy.ext.asyncio import AsyncSession

from app.core.config import settings
from app.core.database import SessionLocal
from app.core.logging import get_recent_log_lines
from app.core.utils import to_iso8601, utc_now_naive
from app.modules.ops.models import OpsAlertConfig, OpsAlertHistory, OpsAuditLog, OpsKvState
from app.modules.ops.schemas import (
    OpsAlertConfigOut,
    OpsAlertConfigUpdate,
    OpsAuditLogOut,
    RuntimeSettingsUpdate,
)

CONFIG_ROW_ID = 1
MAX_AUDIT_ROWS = 5000

LOG_SOURCE_FILES: dict[str, tuple[str, str]] = {
    "app": ("app.log", "FastAPI 应用日志"),
    "gateway": ("gateway.log", "Rust 网关日志"),
    "nginx_error": ("nginx-error.log", "Nginx 错误日志"),
    "nginx_access": ("nginx-access.log", "Nginx 访问日志"),
}


def _fernet() -> Fernet:
    return Fernet(settings.FERNET_KEY.encode("utf-8"))


def _encrypt(value: str | None) -> str | None:
    if not value:
        return None
    return _fernet().encrypt(value.encode("utf-8")).decode("ascii")


def _decrypt(value: str | None) -> str:
    if not value:
        return ""
    try:
        return _fernet().decrypt(value.encode("ascii")).decode("utf-8")
    except InvalidToken:
        logger.warning("ops 告警凭据解密失败（FERNET_KEY 可能已变更）")
        return ""


# ---------------- 跨 worker KV 状态 ----------------


async def get_kv_state(db: AsyncSession, key: str) -> dict[str, Any] | None:
    row = await db.get(OpsKvState, key)
    if row is None:
        return None
    try:
        data = json.loads(row.value_json)
        return data if isinstance(data, dict) else {"value": data}
    except json.JSONDecodeError:
        return None


async def set_kv_state(db: AsyncSession, key: str, value: dict[str, Any]) -> None:
    now = utc_now_naive()
    payload = json.dumps(value, ensure_ascii=False, separators=(",", ":"))
    row = await db.get(OpsKvState, key)
    if row is None:
        db.add(OpsKvState(key=key, value_json=payload, updated_at=now))
    else:
        row.value_json = payload
        row.updated_at = now
    await db.commit()


# ---------------- 审计日志 ----------------


async def record_audit(
    module: str,
    action: str,
    *,
    level: str = "info",
    actor: str = "",
    ip_address: str = "",
    target: str = "",
    detail: str = "",
) -> None:
    """异步写入审计日志。绝不抛出异常以免阻塞业务主流程。"""
    try:
        async with SessionLocal() as db:
            db.add(
                OpsAuditLog(
                    module=module[:32],
                    action=action[:64],
                    level=level if level in {"info", "warning", "error"} else "info",
                    actor=actor[:100],
                    ip_address=ip_address[:64],
                    target=target[:255],
                    detail=detail[:4000],
                    created_at=utc_now_naive(),
                )
            )
            await db.commit()
    except Exception as exc:
        logger.debug("写入审计日志失败（已忽略）：{}", exc)


async def list_audit_logs(
    db: AsyncSession,
    *,
    module: str | None = None,
    level: str | None = None,
    keyword: str | None = None,
    page: int = 1,
    page_size: int = 30,
) -> dict[str, Any]:
    page = max(1, page)
    page_size = max(1, min(100, page_size))

    stmt = select(OpsAuditLog)
    count_stmt = select(func.count(OpsAuditLog.id))

    if module:
        stmt = stmt.where(OpsAuditLog.module == module)
        count_stmt = count_stmt.where(OpsAuditLog.module == module)
    if level:
        stmt = stmt.where(OpsAuditLog.level == level)
        count_stmt = count_stmt.where(OpsAuditLog.level == level)
    if keyword and keyword.strip():
        kw = f"%{keyword.strip()}%"
        cond = (
            OpsAuditLog.action.like(kw)
            | OpsAuditLog.target.like(kw)
            | OpsAuditLog.detail.like(kw)
            | OpsAuditLog.ip_address.like(kw)
        )
        stmt = stmt.where(cond)
        count_stmt = count_stmt.where(cond)

    total = int((await db.execute(count_stmt)).scalar() or 0)
    rows = (
        (
            await db.execute(
                stmt.order_by(desc(OpsAuditLog.id)).offset((page - 1) * page_size).limit(page_size)
            )
        )
        .scalars()
        .all()
    )
    items = [
        OpsAuditLogOut(
            id=r.id,
            module=r.module,
            action=r.action,
            level=r.level,
            actor=r.actor,
            ip_address=r.ip_address,
            target=r.target,
            detail=r.detail,
            created_at=to_iso8601(r.created_at),
        ).model_dump()
        for r in rows
    ]
    return {
        "items": items,
        "total": total,
        "page": page,
        "page_size": page_size,
    }


async def purge_old_audit_logs(db: AsyncSession, *, retain_days: int = 90) -> int:
    cutoff = utc_now_naive() - timedelta(days=retain_days)
    rows = (
        (await db.execute(select(OpsAuditLog).where(OpsAuditLog.created_at < cutoff)))
        .scalars()
        .all()
    )
    count = len(rows)
    for row in rows:
        await db.delete(row)
    if count:
        await db.commit()
    return count


# ---------------- 告警配置 ----------------


async def get_or_create_alert_config(db: AsyncSession) -> OpsAlertConfig:
    cfg = await db.get(OpsAlertConfig, CONFIG_ROW_ID)
    if cfg is not None:
        return cfg
    now = utc_now_naive()
    cfg = OpsAlertConfig(
        id=CONFIG_ROW_ID,
        enabled=False,
        smtp_enabled=settings.smtp_ready,
        smtp_host="",
        smtp_port=settings.SMTP_PORT,
        smtp_user="",
        smtp_password_encrypted=None,
        smtp_from="",
        notify_email="",
        webhook_enabled=False,
        webhook_provider="generic",
        webhook_url_encrypted=None,
        webhook_secret_encrypted=None,
        alert_ssl_failure=True,
        alert_ssl_expiring_days=14,
        alert_backup_failure=True,
        alert_resource_enabled=True,
        disk_threshold_pct=85,
        memory_threshold_pct=90,
        todo_digest_enabled=False,
        todo_digest_hour=8,
        cooldown_minutes=60,
        quiet_hours_enabled=False,
        quiet_start_hour=0,
        quiet_end_hour=7,
        alert_login_new_device=True,
        alert_recovery_enabled=True,
        audit_retain_days=90,
        updated_at=now,
    )
    db.add(cfg)
    await db.commit()
    await db.refresh(cfg)
    return cfg


def serialize_alert_config(cfg: OpsAlertConfig) -> OpsAlertConfigOut:
    return OpsAlertConfigOut(
        enabled=cfg.enabled,
        smtp_enabled=cfg.smtp_enabled,
        smtp_host=cfg.smtp_host,
        smtp_port=cfg.smtp_port,
        smtp_user=cfg.smtp_user,
        has_smtp_password=bool(cfg.smtp_password_encrypted),
        smtp_from=cfg.smtp_from,
        notify_email=cfg.notify_email,
        env_smtp_ready=settings.smtp_ready,
        webhook_enabled=cfg.webhook_enabled,
        webhook_provider=cfg.webhook_provider,
        has_webhook_url=bool(cfg.webhook_url_encrypted),
        has_webhook_secret=bool(cfg.webhook_secret_encrypted),
        alert_ssl_failure=cfg.alert_ssl_failure,
        alert_ssl_expiring_days=cfg.alert_ssl_expiring_days,
        alert_backup_failure=cfg.alert_backup_failure,
        alert_resource_enabled=cfg.alert_resource_enabled,
        disk_threshold_pct=cfg.disk_threshold_pct,
        memory_threshold_pct=cfg.memory_threshold_pct,
        todo_digest_enabled=cfg.todo_digest_enabled,
        todo_digest_hour=cfg.todo_digest_hour,
        cooldown_minutes=cfg.cooldown_minutes,
        quiet_hours_enabled=cfg.quiet_hours_enabled,
        quiet_start_hour=cfg.quiet_start_hour,
        quiet_end_hour=cfg.quiet_end_hour,
        alert_login_new_device=cfg.alert_login_new_device,
        alert_recovery_enabled=cfg.alert_recovery_enabled,
        audit_retain_days=cfg.audit_retain_days,
        updated_at=to_iso8601(cfg.updated_at),
    )


async def update_alert_config(
    db: AsyncSession, body: OpsAlertConfigUpdate, *, actor: str = "", ip: str = ""
) -> OpsAlertConfigOut:
    cfg = await get_or_create_alert_config(db)
    cfg.enabled = body.enabled
    cfg.smtp_enabled = body.smtp_enabled
    cfg.smtp_host = body.smtp_host.strip()
    cfg.smtp_port = body.smtp_port
    cfg.smtp_user = body.smtp_user.strip()
    if body.smtp_password is not None:
        cleaned = body.smtp_password.strip()
        cfg.smtp_password_encrypted = _encrypt(cleaned) if cleaned else None
    cfg.smtp_from = body.smtp_from.strip()
    cfg.notify_email = body.notify_email.strip()

    cfg.webhook_enabled = body.webhook_enabled
    cfg.webhook_provider = body.webhook_provider
    if body.webhook_url is not None:
        cleaned_url = body.webhook_url.strip()
        cfg.webhook_url_encrypted = _encrypt(cleaned_url) if cleaned_url else None
    if body.webhook_secret is not None:
        cleaned_sec = body.webhook_secret.strip()
        cfg.webhook_secret_encrypted = _encrypt(cleaned_sec) if cleaned_sec else None

    cfg.alert_ssl_failure = body.alert_ssl_failure
    cfg.alert_ssl_expiring_days = body.alert_ssl_expiring_days
    cfg.alert_backup_failure = body.alert_backup_failure
    cfg.alert_resource_enabled = body.alert_resource_enabled
    cfg.disk_threshold_pct = body.disk_threshold_pct
    cfg.memory_threshold_pct = body.memory_threshold_pct
    cfg.todo_digest_enabled = body.todo_digest_enabled
    cfg.todo_digest_hour = body.todo_digest_hour
    cfg.cooldown_minutes = body.cooldown_minutes
    cfg.quiet_hours_enabled = body.quiet_hours_enabled
    cfg.quiet_start_hour = body.quiet_start_hour
    cfg.quiet_end_hour = body.quiet_end_hour
    cfg.alert_login_new_device = body.alert_login_new_device
    cfg.alert_recovery_enabled = body.alert_recovery_enabled
    cfg.audit_retain_days = body.audit_retain_days
    cfg.updated_at = utc_now_naive()
    await db.commit()
    await db.refresh(cfg)

    await record_audit(
        "ops",
        "alert_config_update",
        actor=actor,
        ip_address=ip,
        target="ops_alert_configs",
        detail=(
            f"enabled={cfg.enabled}, smtp={cfg.smtp_enabled}, "
            f"webhook={cfg.webhook_enabled}({cfg.webhook_provider}), "
            f"todo_digest={cfg.todo_digest_enabled}@{cfg.todo_digest_hour}:00"
        ),
    )
    return serialize_alert_config(cfg)


# ---------------- 多通道推送（SMTP + Webhook） ----------------


def _resolve_smtp_params(cfg: OpsAlertConfig) -> tuple[str, int, str, str, str, str] | None:
    host = cfg.smtp_host or settings.SMTP_HOST
    port = cfg.smtp_port if cfg.smtp_host else settings.SMTP_PORT
    user = cfg.smtp_user or settings.SMTP_USER
    password = _decrypt(cfg.smtp_password_encrypted) or settings.SMTP_PASSWORD
    to_email = cfg.notify_email or settings.NOTIFY_EMAIL
    sender = cfg.smtp_from or settings.SMTP_FROM or user
    if not (host and user and password and to_email):
        return None
    return host, port, user, password, sender, to_email


def _send_smtp_sync(
    params: tuple[str, int, str, str, str, str],
    subject: str,
    body: str,
) -> None:
    from email.header import Header
    from email.mime.text import MIMEText
    from email.utils import formataddr

    host, port, user, password, sender, to_email = params
    msg = MIMEText(body, "plain", "utf-8")
    msg["Subject"] = str(Header(subject, "utf-8"))
    msg["From"] = formataddr((str(Header(settings.APP_NAME, "utf-8")), sender))
    msg["To"] = to_email

    context = ssl.create_default_context()
    if port == 465:
        with smtplib.SMTP_SSL(host, port, timeout=15, context=context) as client:
            client.login(user, password)
            client.send_message(msg)
    else:
        with smtplib.SMTP(host, port, timeout=15) as client:
            client.starttls(context=context)
            client.login(user, password)
            client.send_message(msg)


def _send_webhook_sync(
    provider: str,
    url: str,
    secret: str,
    subject: str,
    body: str,
    level: str,
) -> None:
    target_url = url.strip()
    if not target_url.startswith(("http://", "https://")):
        raise ValueError("Webhook URL 必须以 http:// 或 https:// 开头")

    payload: dict[str, Any]
    if provider == "wecom":
        payload = {
            "msgtype": "markdown",
            "markdown": {"content": f"### {subject}\n{body}"},
        }
    elif provider == "dingtalk":
        if secret:
            timestamp = str(round(time.time() * 1000))
            sign_raw = f"{timestamp}\n{secret}".encode()
            hmac_code = hmac.new(
                secret.encode("utf-8"), sign_raw, digestmod=hashlib.sha256
            ).digest()
            sign = urllib.parse.quote_plus(base64.b64encode(hmac_code))
            sep = "&" if "?" in target_url else "?"
            target_url = f"{target_url}{sep}timestamp={timestamp}&sign={sign}"
        payload = {
            "msgtype": "markdown",
            "markdown": {"title": subject, "text": f"### {subject}\n\n{body}"},
        }
    elif provider == "bark":
        payload = {
            "title": subject,
            "body": body,
            "group": settings.APP_NAME,
        }
    elif provider == "telegram":
        payload = {
            "chat_id": secret,
            "text": f"{subject}\n\n{body}",
            "disable_web_page_preview": True,
        }
    else:
        payload = {
            "app": settings.APP_NAME,
            "level": level,
            "title": subject,
            "content": body,
            "timestamp": to_iso8601(utc_now_naive()),
        }

    data = json.dumps(payload, ensure_ascii=False).encode("utf-8")
    req = urllib.request.Request(
        target_url,
        data=data,
        headers={
            "Content-Type": "application/json; charset=utf-8",
            "User-Agent": f"{settings.APP_NAME}-ops-alert/1.0",
        },
        method="POST",
    )
    context = ssl.create_default_context()
    with urllib.request.urlopen(req, timeout=12, context=context) as resp:
        if resp.status < 200 or resp.status >= 300:
            raise RuntimeError(f"Webhook 返回异常状态码 HTTP {resp.status}")


def _in_quiet_hours(now_hour: int, start: int, end: int) -> bool:
    """判断当前本地小时是否落入静默窗口（支持跨午夜，如 23->7）。"""
    if start == end:
        return False
    if start < end:
        return start <= now_hour < end
    return now_hour >= start or now_hour < end


async def _record_alert_history(
    db: AsyncSession,
    *,
    alert_key: str,
    subject: str,
    level: str,
    status: str,
    channels: str,
    detail: str,
) -> None:
    with contextlib.suppress(Exception):
        db.add(
            OpsAlertHistory(
                alert_key=alert_key[:120],
                subject=subject[:255],
                level=level[:16],
                status=status[:16],
                channels=channels[:64],
                detail=detail[:2000],
                created_at=utc_now_naive(),
            )
        )
        await db.commit()


async def list_alert_history(
    db: AsyncSession,
    *,
    page: int = 1,
    page_size: int = 20,
) -> dict[str, Any]:
    page = max(1, page)
    page_size = max(1, min(100, page_size))
    total = int((await db.execute(select(func.count(OpsAlertHistory.id)))).scalar() or 0)
    rows = (
        (
            await db.execute(
                select(OpsAlertHistory)
                .order_by(desc(OpsAlertHistory.id))
                .offset((page - 1) * page_size)
                .limit(page_size)
            )
        )
        .scalars()
        .all()
    )
    items = [
        {
            "id": r.id,
            "alert_key": r.alert_key,
            "subject": r.subject,
            "level": r.level,
            "status": r.status,
            "channels": r.channels,
            "detail": r.detail,
            "created_at": to_iso8601(r.created_at),
        }
        for r in rows
    ]
    return {"items": items, "total": total, "page": page, "page_size": page_size}


async def send_alert(
    *,
    alert_key: str,
    subject: str,
    body: str,
    level: str = "warning",
    bypass_cooldown: bool = False,
    channel: str = "all",
    force_enabled: bool = False,
    is_recovery: bool = False,
) -> dict[str, Any]:
    """统一告警发送入口（带冷却抑制、免打扰时段与发送历史，永不抛异常影响主业务）。"""
    results: dict[str, Any] = {
        "sent": False,
        "skipped": False,
        "reason": None,
        "smtp": None,
        "webhook": None,
    }
    try:
        async with SessionLocal() as db:
            cfg = await get_or_create_alert_config(db)
            if not force_enabled and not cfg.enabled:
                results["skipped"] = True
                results["reason"] = "告警总开关未开启"
                return results

            now = utc_now_naive()
            # 免打扰时段（非 error 且非强制/恢复测试时静默抑制）
            if (
                not force_enabled
                and not bypass_cooldown
                and cfg.quiet_hours_enabled
                and level != "error"
            ):
                from datetime import UTC, datetime
                from zoneinfo import ZoneInfo, ZoneInfoNotFoundError

                try:
                    tz = ZoneInfo(settings.LOG_TIMEZONE)
                except ZoneInfoNotFoundError:
                    tz = UTC  # type: ignore[assignment]
                local_hour = datetime.now(tz).hour
                if _in_quiet_hours(local_hour, cfg.quiet_start_hour, cfg.quiet_end_hour):
                    reason = (
                        f"免打扰时段内已抑制（{cfg.quiet_start_hour:02d}:00–"
                        f"{cfg.quiet_end_hour:02d}:00）"
                    )
                    results["skipped"] = True
                    results["reason"] = reason
                    await _record_alert_history(
                        db,
                        alert_key=alert_key,
                        subject=subject,
                        level=level,
                        status="suppressed",
                        channels="",
                        detail=reason,
                    )
                    return results

            cooldown_key = f"alert_cooldown:{alert_key}"
            if not bypass_cooldown and cfg.cooldown_minutes > 0:
                prev = await get_kv_state(db, cooldown_key)
                if prev and isinstance(prev.get("sent_at"), str):
                    with contextlib.suppress(ValueError):
                        from datetime import datetime

                        prev_dt = datetime.fromisoformat(prev["sent_at"].replace("Z", ""))
                        if now - prev_dt < timedelta(minutes=cfg.cooldown_minutes):
                            results["skipped"] = True
                            results["reason"] = f"冷却中（{cfg.cooldown_minutes} 分钟内不重复告警）"
                            return results

            full_subject = f"[{settings.APP_NAME}] {subject}"
            any_ok = False
            used_channels: list[str] = []
            errors: list[str] = []

            if channel in {"all", "smtp"} and (
                cfg.smtp_enabled or (force_enabled and channel == "smtp")
            ):
                used_channels.append("smtp")
                params = _resolve_smtp_params(cfg)
                if params is None:
                    results["smtp"] = {"ok": False, "error": "SMTP 参数未完整配置"}
                    errors.append("smtp: 参数未完整配置")
                else:
                    try:
                        await asyncio.to_thread(_send_smtp_sync, params, full_subject, body)
                        results["smtp"] = {"ok": True, "error": None}
                        any_ok = True
                    except Exception as exc:
                        logger.warning("运维 SMTP 告警发送失败：{}", exc)
                        results["smtp"] = {"ok": False, "error": str(exc)}
                        errors.append(f"smtp: {exc}")

            if channel in {"all", "webhook"} and (
                cfg.webhook_enabled or (force_enabled and channel == "webhook")
            ):
                used_channels.append("webhook")
                webhook_url = _decrypt(cfg.webhook_url_encrypted)
                webhook_secret = _decrypt(cfg.webhook_secret_encrypted)
                if not webhook_url:
                    results["webhook"] = {"ok": False, "error": "Webhook URL 未配置"}
                    errors.append("webhook: URL 未配置")
                else:
                    try:
                        await asyncio.to_thread(
                            _send_webhook_sync,
                            cfg.webhook_provider,
                            webhook_url,
                            webhook_secret,
                            full_subject,
                            body,
                            level,
                        )
                        results["webhook"] = {"ok": True, "error": None}
                        any_ok = True
                    except Exception as exc:
                        logger.warning("运维 Webhook 告警发送失败：{}", exc)
                        results["webhook"] = {"ok": False, "error": str(exc)}
                        errors.append(f"webhook: {exc}")

            results["sent"] = any_ok
            if any_ok and not bypass_cooldown:
                await set_kv_state(db, cooldown_key, {"sent_at": now.isoformat() + "Z"})

            hist_status = ("recovered" if is_recovery else "sent") if any_ok else "failed"
            await _record_alert_history(
                db,
                alert_key=alert_key,
                subject=subject,
                level=level,
                status=hist_status,
                channels=",".join(used_channels),
                detail="; ".join(errors) if errors else "发送成功",
            )
            return results
    except Exception as exc:
        logger.warning("send_alert 执行异常（已吞并）：{}", exc)
        results["reason"] = str(exc)
        return results


# ---------------- 动态运行时参数（热生效） ----------------


async def get_runtime_settings_view(db: AsyncSession) -> dict[str, Any]:
    from app.core import runtime_settings as rs

    data = await rs.refresh_runtime_settings(db)
    return {
        "ai_enabled": data.get("ai_enabled"),
        "ai_base_url": data.get("ai_base_url") or "",
        "has_ai_api_key": bool(data.get("ai_api_key_encrypted")),
        "ai_model": data.get("ai_model") or "",
        "ai_timeout": data.get("ai_timeout"),
        "upload_max_size_mb": data.get("upload_max_size_mb"),
        "image_max_edge": data.get("image_max_edge"),
        "image_quality": data.get("image_quality"),
        "db_maintenance_interval_hours": data.get("db_maintenance_interval_hours"),
        "snapshot_retain_days": data.get("snapshot_retain_days"),
        "defaults": {
            "ai_enabled": settings.AI_ENABLED,
            "ai_base_url": settings.AI_BASE_URL or "",
            "has_ai_api_key": bool(settings.AI_API_KEY),
            "ai_model": settings.AI_MODEL or "",
            "ai_timeout": settings.AI_TIMEOUT,
            "upload_max_size_mb": settings.UPLOAD_MAX_SIZE_MB,
            "image_max_edge": settings.IMAGE_MAX_EDGE,
            "image_quality": settings.IMAGE_QUALITY,
            "db_maintenance_interval_hours": settings.DB_MAINTENANCE_INTERVAL_HOURS,
            "snapshot_retain_days": settings.SNAPSHOT_RETAIN_DAYS,
        },
    }


async def update_runtime_settings(
    db: AsyncSession,
    body: RuntimeSettingsUpdate,
    *,
    actor: str = "",
    ip: str = "",
) -> dict[str, Any]:
    from app.core import runtime_settings as rs

    existing = await get_kv_state(db, rs.KV_KEY) or {}
    next_data: dict[str, Any] = dict(existing)

    next_data["ai_enabled"] = body.ai_enabled
    next_data["ai_base_url"] = (body.ai_base_url or "").strip() or None
    next_data["ai_model"] = (body.ai_model or "").strip() or None
    next_data["ai_timeout"] = body.ai_timeout

    if body.clear_ai_api_key:
        next_data["ai_api_key_encrypted"] = None
    elif body.ai_api_key is not None and body.ai_api_key.strip():
        next_data["ai_api_key_encrypted"] = rs.encrypt_runtime_secret(body.ai_api_key.strip())

    next_data["upload_max_size_mb"] = body.upload_max_size_mb
    next_data["image_max_edge"] = body.image_max_edge
    next_data["image_quality"] = body.image_quality
    next_data["db_maintenance_interval_hours"] = body.db_maintenance_interval_hours
    next_data["snapshot_retain_days"] = body.snapshot_retain_days

    await set_kv_state(db, rs.KV_KEY, next_data)
    rs.set_runtime_cache(next_data)

    await record_audit(
        "ops",
        "runtime_settings_update",
        actor=actor,
        ip_address=ip,
        target="runtime_app_settings",
        detail=(
            f"ai_enabled={body.ai_enabled}, model={next_data['ai_model']}, "
            f"upload_max_mb={body.upload_max_size_mb}, img_edge={body.image_max_edge}, "
            f"img_q={body.image_quality}, maint_h={body.db_maintenance_interval_hours}, "
            f"snap_days={body.snapshot_retain_days}"
        ),
    )
    return await get_runtime_settings_view(db)


def _log_chunks(path: Path, size: int) -> Iterator[bytes]:
    # 固定下载范围，避免持续写入时下载无法结束。
    with path.open("rb") as stream:
        while size > 0:
            chunk = stream.read(min(size, 65536))
            if not chunk:
                break
            size -= len(chunk)
            yield chunk


def read_full_log_download(source: str) -> tuple[str, Iterator[bytes]]:
    if source not in LOG_SOURCE_FILES:
        source = "app"
    filename, _ = LOG_SOURCE_FILES[source]
    log_path = settings.log_dir / filename
    if log_path.is_file():
        return filename, _log_chunks(log_path, log_path.stat().st_size)
    if source == "app":
        text_body = "\n".join(get_recent_log_lines(600)) + "\n"
        return filename, iter([text_body.encode("utf-8")])
    return filename, iter(())


# ---------------- 运行日志只读查看 ----------------


def _tail_file_lines(path: Path, max_lines: int) -> list[str]:
    """高效读取文件末尾 N 行（最大扫描 2MB，避免大日志撑爆内存）。"""
    if not path.is_file():
        return []
    max_scan = 2 * 1024 * 1024
    size = path.stat().st_size
    with path.open("rb") as f:
        if size > max_scan:
            f.seek(size - max_scan)
            f.readline()  # 丢弃截断的首行
        raw = f.read().decode("utf-8", errors="replace")
    lines = raw.splitlines()
    return lines[-max_lines:]


_LOG_SEVERITY = re.compile(
    r"(?:^|\|\s*|\[|\dZ\s+|\d\s+)(ERROR|CRIT(?:ICAL)?|EMERG|ALERT|FATAL|WARN(?:ING)?|INFO|DEBUG|TRACE|NOTICE|SUCCESS)\b",
    re.I,
)
_ACCESS_STATUS = re.compile(r'\] "[^"]*" (\d{3}) ')
_SECRET_FIELD = re.compile(
    r"""(?i)(\b(?:[a-z_]*token|password|passwd|ticket|secret|api[_-]?key|otp|code|signature)["']?\s*[:=]\s*)(?:"[^"]*"|'[^']*'|[^\s&"'#;,]+)"""
)
_SECRET_HEADER = re.compile(r"""(?i)(\b(?:authorization|cookie|set-cookie)["']?\s*[:=]\s*).*""")
_ANSI = re.compile(r"\x1b\[[0-9;]*m")


def _log_preview(line: str) -> str:
    clean = _SECRET_HEADER.sub(r"\1[hidden]", _ANSI.sub("", line))
    return _SECRET_FIELD.sub(r"\1[hidden]", clean)


def _log_level(source: str, line: str) -> str:
    if source == "nginx_access":
        status = _ACCESS_STATUS.search(line)
        if status:
            return {"4": "WARNING", "5": "ERROR"}.get(status[1][0], "INFO")
        return "OTHER"
    match = _LOG_SEVERITY.search(line[:160])
    if not match:
        return "OTHER"
    tag = match[1].upper()
    if tag.startswith("WARN"):
        return "WARNING"
    if tag in {"INFO", "SUCCESS", "NOTICE"}:
        return "INFO"
    if tag in {"TRACE", "DEBUG"}:
        return "DEBUG"
    return "ERROR"


def read_runtime_logs(
    *,
    source: str = "app",
    lines: int = 200,
    keyword: str | None = None,
    level: str | None = None,
) -> dict[str, Any]:
    capped = max(10, min(1000, lines))
    if source not in LOG_SOURCE_FILES:
        source = "app"
    filename, label = LOG_SOURCE_FILES[source]
    log_path = settings.log_dir / filename

    file_exists = log_path.is_file()
    file_size = log_path.stat().st_size if file_exists else 0
    origin = "file"

    if file_exists:
        raw_lines = _tail_file_lines(log_path, capped * 3 if (keyword or level) else capped)
    elif source == "app":
        origin = "memory"
        raw_lines = get_recent_log_lines(capped * 3 if (keyword or level) else capped)
    else:
        origin = "missing"
        raw_lines = []

    raw_lines = [_log_preview(ln) for ln in raw_lines]
    if level and level.strip():
        lvl = level.strip().upper()
        raw_lines = [
            ln
            for ln in raw_lines
            if _log_level(source, ln) == ("WARNING" if lvl == "WARN" else lvl)
        ]
    if keyword and keyword.strip():
        kw = keyword.strip().lower()
        raw_lines = [ln for ln in raw_lines if kw in ln.lower()]

    final_lines = raw_lines[-capped:]
    sources_meta = []
    for key, (fname, title) in LOG_SOURCE_FILES.items():
        p = settings.log_dir / fname
        sources_meta.append(
            {
                "key": key,
                "label": title,
                "available": p.is_file() or key == "app",
                "size_bytes": p.stat().st_size if p.is_file() else 0,
            }
        )

    return {
        "source": source,
        "label": label,
        "origin": origin,
        "path": str(log_path),
        "file_size_bytes": file_size,
        "line_count": len(final_lines),
        "lines": final_lines,
        "levels": [_log_level(source, ln) for ln in final_lines],
        "sources": sources_meta,
    }
