"""运维中心 ORM 模型：告警配置、操作审计日志与跨 worker 键值状态。"""

from __future__ import annotations

from datetime import datetime

from sqlalchemy import BigInteger, Boolean, DateTime, Integer, String, Text, text
from sqlalchemy.orm import Mapped, mapped_column

from app.core.database import Base


class OpsAlertConfig(Base):
    """全局告警与通知配置（单例行 id=1）。"""

    __tablename__ = "ops_alert_configs"

    id: Mapped[int] = mapped_column(Integer, primary_key=True)
    enabled: Mapped[bool] = mapped_column(
        Boolean, nullable=False, default=False, server_default=text("0")
    )

    # SMTP 通道（留空时回退环境变量 SMTP_*）
    smtp_enabled: Mapped[bool] = mapped_column(
        Boolean, nullable=False, default=False, server_default=text("0")
    )
    smtp_host: Mapped[str] = mapped_column(
        String(255), nullable=False, default="", server_default=text("''")
    )
    smtp_port: Mapped[int] = mapped_column(
        Integer, nullable=False, default=465, server_default=text("465")
    )
    smtp_user: Mapped[str] = mapped_column(
        String(255), nullable=False, default="", server_default=text("''")
    )
    smtp_password_encrypted: Mapped[str | None] = mapped_column(Text, nullable=True)
    smtp_from: Mapped[str] = mapped_column(
        String(255), nullable=False, default="", server_default=text("''")
    )
    notify_email: Mapped[str] = mapped_column(
        String(255), nullable=False, default="", server_default=text("''")
    )

    # Webhook 通道（generic / wecom / dingtalk / bark / telegram）
    webhook_enabled: Mapped[bool] = mapped_column(
        Boolean, nullable=False, default=False, server_default=text("0")
    )
    webhook_provider: Mapped[str] = mapped_column(
        String(32), nullable=False, default="generic", server_default=text("'generic'")
    )
    webhook_url_encrypted: Mapped[str | None] = mapped_column(Text, nullable=True)
    webhook_secret_encrypted: Mapped[str | None] = mapped_column(Text, nullable=True)

    # 告警规则与阈值
    alert_ssl_failure: Mapped[bool] = mapped_column(
        Boolean, nullable=False, default=True, server_default=text("1")
    )
    alert_ssl_expiring_days: Mapped[int] = mapped_column(
        Integer, nullable=False, default=14, server_default=text("14")
    )
    alert_backup_failure: Mapped[bool] = mapped_column(
        Boolean, nullable=False, default=True, server_default=text("1")
    )
    alert_resource_enabled: Mapped[bool] = mapped_column(
        Boolean, nullable=False, default=True, server_default=text("1")
    )
    disk_threshold_pct: Mapped[int] = mapped_column(
        Integer, nullable=False, default=85, server_default=text("85")
    )
    memory_threshold_pct: Mapped[int] = mapped_column(
        Integer, nullable=False, default=90, server_default=text("90")
    )
    todo_digest_enabled: Mapped[bool] = mapped_column(
        Boolean, nullable=False, default=False, server_default=text("0")
    )
    todo_digest_hour: Mapped[int] = mapped_column(
        Integer, nullable=False, default=8, server_default=text("8")
    )
    cooldown_minutes: Mapped[int] = mapped_column(
        Integer, nullable=False, default=60, server_default=text("60")
    )
    quiet_hours_enabled: Mapped[bool] = mapped_column(
        Boolean, nullable=False, default=False, server_default=text("0")
    )
    quiet_start_hour: Mapped[int] = mapped_column(
        Integer, nullable=False, default=0, server_default=text("0")
    )
    quiet_end_hour: Mapped[int] = mapped_column(
        Integer, nullable=False, default=7, server_default=text("7")
    )
    alert_login_new_device: Mapped[bool] = mapped_column(
        Boolean, nullable=False, default=True, server_default=text("1")
    )
    alert_recovery_enabled: Mapped[bool] = mapped_column(
        Boolean, nullable=False, default=True, server_default=text("1")
    )
    audit_retain_days: Mapped[int] = mapped_column(
        Integer, nullable=False, default=90, server_default=text("90")
    )
    updated_at: Mapped[datetime] = mapped_column(DateTime, nullable=False)


class OpsAuditLog(Base):
    """后台关键运维与安全操作审计日志。"""

    __tablename__ = "ops_audit_logs"

    id: Mapped[int] = mapped_column(BigInteger, primary_key=True, autoincrement=True)
    module: Mapped[str] = mapped_column(String(32), nullable=False, index=True)
    action: Mapped[str] = mapped_column(String(64), nullable=False, index=True)
    level: Mapped[str] = mapped_column(
        String(16), nullable=False, default="info", server_default=text("'info'"), index=True
    )
    actor: Mapped[str] = mapped_column(
        String(100), nullable=False, default="", server_default=text("''")
    )
    ip_address: Mapped[str] = mapped_column(
        String(64), nullable=False, default="", server_default=text("''")
    )
    target: Mapped[str] = mapped_column(
        String(255), nullable=False, default="", server_default=text("''")
    )
    detail: Mapped[str] = mapped_column(Text, nullable=False)
    created_at: Mapped[datetime] = mapped_column(DateTime, nullable=False, index=True)


class OpsKvState(Base):
    """跨 worker 共享的轻量键值状态表（如上次数据库规整结果、告警冷却时间）。"""

    __tablename__ = "ops_kv_state"

    key: Mapped[str] = mapped_column(String(100), primary_key=True)
    value_json: Mapped[str] = mapped_column(Text, nullable=False)
    updated_at: Mapped[datetime] = mapped_column(DateTime, nullable=False)


class OpsAlertHistory(Base):
    """告警发送与抑制历史记录。"""

    __tablename__ = "ops_alert_history"

    id: Mapped[int] = mapped_column(BigInteger, primary_key=True, autoincrement=True)
    alert_key: Mapped[str] = mapped_column(String(120), nullable=False, index=True)
    subject: Mapped[str] = mapped_column(String(255), nullable=False)
    level: Mapped[str] = mapped_column(
        String(16), nullable=False, default="warning", server_default=text("'warning'")
    )
    status: Mapped[str] = mapped_column(String(16), nullable=False, index=True)
    channels: Mapped[str] = mapped_column(
        String(64), nullable=False, default="", server_default=text("''")
    )
    detail: Mapped[str] = mapped_column(Text, nullable=False)
    created_at: Mapped[datetime] = mapped_column(DateTime, nullable=False, index=True)


class OpsProxyRule(Base):
    """自定义反向代理站点规则（All-in-One Nginx 自动生成 server 块）。"""

    __tablename__ = "ops_proxy_rules"

    id: Mapped[int] = mapped_column(BigInteger, primary_key=True, autoincrement=True)
    name: Mapped[str] = mapped_column(String(80), nullable=False)
    domain: Mapped[str] = mapped_column(String(255), nullable=False, unique=True)
    upstream_url: Mapped[str] = mapped_column(String(500), nullable=False)
    enabled: Mapped[bool] = mapped_column(
        Boolean, nullable=False, default=True, server_default=text("1")
    )
    websocket: Mapped[bool] = mapped_column(
        Boolean, nullable=False, default=True, server_default=text("1")
    )
    client_max_body_mb: Mapped[int] = mapped_column(
        Integer, nullable=False, default=50, server_default=text("50")
    )
    require_auth: Mapped[bool] = mapped_column(
        Boolean, nullable=False, default=False, server_default=text("0")
    )
    health_check_path: Mapped[str] = mapped_column(
        String(120), nullable=False, default="", server_default=text("''")
    )
    health_status: Mapped[str] = mapped_column(
        String(16), nullable=False, default="unknown", server_default=text("'unknown'")
    )
    health_latency_ms: Mapped[int | None] = mapped_column(Integer, nullable=True)
    last_checked_at: Mapped[datetime | None] = mapped_column(DateTime, nullable=True)
    remark: Mapped[str] = mapped_column(
        String(255), nullable=False, default="", server_default=text("''")
    )
    created_at: Mapped[datetime] = mapped_column(DateTime, nullable=False)
    updated_at: Mapped[datetime] = mapped_column(DateTime, nullable=False)
