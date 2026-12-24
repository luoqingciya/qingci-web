"""运维中心请求与响应 Pydantic 模型。"""

from __future__ import annotations

from typing import Literal

from pydantic import BaseModel, Field

WebhookProvider = Literal["generic", "wecom", "dingtalk", "bark", "telegram"]
LogSource = Literal["app", "gateway", "nginx_error", "nginx_access"]
AuditLevel = Literal["info", "warning", "error"]


class OpsAlertConfigOut(BaseModel):
    enabled: bool
    smtp_enabled: bool
    smtp_host: str
    smtp_port: int
    smtp_user: str
    has_smtp_password: bool
    smtp_from: str
    notify_email: str
    env_smtp_ready: bool

    webhook_enabled: bool
    webhook_provider: str
    has_webhook_url: bool
    has_webhook_secret: bool

    alert_ssl_failure: bool
    alert_ssl_expiring_days: int
    alert_backup_failure: bool
    alert_resource_enabled: bool
    disk_threshold_pct: int
    memory_threshold_pct: int
    todo_digest_enabled: bool
    todo_digest_hour: int
    cooldown_minutes: int
    quiet_hours_enabled: bool
    quiet_start_hour: int
    quiet_end_hour: int
    alert_login_new_device: bool
    alert_recovery_enabled: bool
    audit_retain_days: int
    updated_at: str | None


class OpsAlertConfigUpdate(BaseModel):
    enabled: bool = False
    smtp_enabled: bool = False
    smtp_host: str = Field("", max_length=255)
    smtp_port: int = Field(465, ge=1, le=65535)
    smtp_user: str = Field("", max_length=255)
    smtp_password: str | None = Field(None, max_length=512)
    smtp_from: str = Field("", max_length=255)
    notify_email: str = Field("", max_length=255)

    webhook_enabled: bool = False
    webhook_provider: WebhookProvider = "generic"
    webhook_url: str | None = Field(None, max_length=2000)
    webhook_secret: str | None = Field(None, max_length=512)

    alert_ssl_failure: bool = True
    alert_ssl_expiring_days: int = Field(14, ge=1, le=90)
    alert_backup_failure: bool = True
    alert_resource_enabled: bool = True
    disk_threshold_pct: int = Field(85, ge=50, le=99)
    memory_threshold_pct: int = Field(90, ge=50, le=99)
    todo_digest_enabled: bool = False
    todo_digest_hour: int = Field(8, ge=0, le=23)
    cooldown_minutes: int = Field(60, ge=5, le=1440)
    quiet_hours_enabled: bool = False
    quiet_start_hour: int = Field(0, ge=0, le=23)
    quiet_end_hour: int = Field(7, ge=0, le=23)
    alert_login_new_device: bool = True
    alert_recovery_enabled: bool = True
    audit_retain_days: int = Field(90, ge=7, le=3650)


class OpsUnbanRequest(BaseModel):
    ip: str = Field(..., min_length=2, max_length=64)
    kind: Literal["auto", "manual"]


class OpsIpBanRequest(BaseModel):
    reason: str = Field("", max_length=120)
    ip: str = Field(..., min_length=2, max_length=64)


class RuntimeSettingsUpdate(BaseModel):
    ai_enabled: bool | None = None
    ai_base_url: str | None = Field(default=None, max_length=500)
    ai_api_key: str | None = Field(default=None, max_length=500)
    clear_ai_api_key: bool = False
    ai_model: str | None = Field(default=None, max_length=120)
    ai_timeout: float | None = Field(default=None, ge=5.0, le=180.0)

    upload_max_size_mb: int | None = Field(default=None, ge=1, le=200)
    image_max_edge: int | None = Field(default=None, ge=320, le=4096)
    image_quality: int | None = Field(default=None, ge=40, le=95)

    db_maintenance_interval_hours: int | None = Field(default=None, ge=0, le=168)
    snapshot_retain_days: int | None = Field(default=None, ge=1, le=365)


class OpsAlertTestRequest(BaseModel):
    channel: Literal["all", "smtp", "webhook"] = "all"


class OpsAuditLogOut(BaseModel):
    id: int
    module: str
    action: str
    level: str
    actor: str
    ip_address: str
    target: str
    detail: str
    created_at: str | None
