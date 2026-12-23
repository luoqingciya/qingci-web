"""个人 Web 服务平台数据库模型（由 Alembic 统一管理表结构，Rust 网关直接读写）。"""

from __future__ import annotations

from datetime import datetime

from sqlalchemy import (
    BigInteger,
    Boolean,
    DateTime,
    ForeignKey,
    Integer,
    String,
    Text,
    text,
)
from sqlalchemy.orm import Mapped, mapped_column

from app.core.database import Base


class PlatformStaticSite(Base):
    """托管的静态网站站点配置（文件持久化在 SITES_DIR/<slug>/）。"""

    __tablename__ = "platform_static_sites"

    id: Mapped[int] = mapped_column(BigInteger, primary_key=True, autoincrement=True)
    name: Mapped[str] = mapped_column(String(80), nullable=False)
    slug: Mapped[str] = mapped_column(String(64), nullable=False, unique=True)
    domain: Mapped[str | None] = mapped_column(String(255), nullable=True, unique=True)
    mount_mode: Mapped[str] = mapped_column(
        String(16), nullable=False, default="both", server_default=text("'both'")
    )
    enabled: Mapped[bool] = mapped_column(
        Boolean, nullable=False, default=True, server_default=text("1")
    )
    spa_fallback: Mapped[bool] = mapped_column(
        Boolean, nullable=False, default=True, server_default=text("1")
    )
    autoindex: Mapped[bool] = mapped_column(
        Boolean, nullable=False, default=False, server_default=text("0")
    )
    require_auth: Mapped[bool] = mapped_column(
        Boolean, nullable=False, default=False, server_default=text("0")
    )
    index_file: Mapped[str] = mapped_column(
        String(64), nullable=False, default="index.html", server_default=text("'index.html'")
    )
    cache_assets: Mapped[bool] = mapped_column(
        Boolean, nullable=False, default=True, server_default=text("1")
    )
    file_count: Mapped[int] = mapped_column(
        Integer, nullable=False, default=0, server_default=text("0")
    )
    total_bytes: Mapped[int] = mapped_column(
        BigInteger, nullable=False, default=0, server_default=text("0")
    )
    last_deployed_at: Mapped[datetime | None] = mapped_column(DateTime, nullable=True)
    remark: Mapped[str] = mapped_column(
        String(255), nullable=False, default="", server_default=text("''")
    )
    created_at: Mapped[datetime] = mapped_column(DateTime, nullable=False)
    updated_at: Mapped[datetime] = mapped_column(DateTime, nullable=False)


class PlatformRedirect(Base):
    """自定义 301 / 302 路径与域名重定向规则。"""

    __tablename__ = "platform_redirects"

    id: Mapped[int] = mapped_column(BigInteger, primary_key=True, autoincrement=True)
    name: Mapped[str] = mapped_column(String(80), nullable=False)
    domain: Mapped[str] = mapped_column(
        String(255), nullable=False, default="", server_default=text("''")
    )
    source_path: Mapped[str] = mapped_column(String(255), nullable=False)
    target_url: Mapped[str] = mapped_column(String(1000), nullable=False)
    status_code: Mapped[int] = mapped_column(
        Integer, nullable=False, default=302, server_default=text("302")
    )
    enabled: Mapped[bool] = mapped_column(
        Boolean, nullable=False, default=True, server_default=text("1")
    )
    hits: Mapped[int] = mapped_column(
        BigInteger, nullable=False, default=0, server_default=text("0")
    )
    remark: Mapped[str] = mapped_column(
        String(255), nullable=False, default="", server_default=text("''")
    )
    created_at: Mapped[datetime] = mapped_column(DateTime, nullable=False)
    updated_at: Mapped[datetime] = mapped_column(DateTime, nullable=False)


class PlatformPortalItem(Base):
    """个人服务导航门户卡片（公开 / 仅管理员可见）。"""

    __tablename__ = "platform_portal_items"

    id: Mapped[int] = mapped_column(BigInteger, primary_key=True, autoincrement=True)
    name: Mapped[str] = mapped_column(String(80), nullable=False)
    description: Mapped[str] = mapped_column(
        String(255), nullable=False, default="", server_default=text("''")
    )
    url: Mapped[str] = mapped_column(String(1000), nullable=False)
    icon: Mapped[str] = mapped_column(
        String(32), nullable=False, default="globe", server_default=text("'globe'")
    )
    category: Mapped[str] = mapped_column(
        String(40), nullable=False, default="常用服务", server_default=text("'常用服务'")
    )
    visibility: Mapped[str] = mapped_column(
        String(16), nullable=False, default="public", server_default=text("'public'")
    )
    open_in_new_tab: Mapped[bool] = mapped_column(
        Boolean, nullable=False, default=True, server_default=text("1")
    )
    health_check_url: Mapped[str] = mapped_column(
        String(500), nullable=False, default="", server_default=text("''")
    )
    health_status: Mapped[str] = mapped_column(
        String(16), nullable=False, default="unknown", server_default=text("'unknown'")
    )
    health_latency_ms: Mapped[int | None] = mapped_column(Integer, nullable=True)
    last_checked_at: Mapped[datetime | None] = mapped_column(DateTime, nullable=True)
    sort_order: Mapped[int] = mapped_column(
        Integer, nullable=False, default=0, server_default=text("0")
    )
    enabled: Mapped[bool] = mapped_column(
        Boolean, nullable=False, default=True, server_default=text("1")
    )
    created_at: Mapped[datetime] = mapped_column(DateTime, nullable=False)
    updated_at: Mapped[datetime] = mapped_column(DateTime, nullable=False)


class PlatformShortLink(Base):
    """自有域名短链接（由 Rust 网关 /go/{code} 毫秒级跳转）。"""

    __tablename__ = "platform_short_links"

    id: Mapped[int] = mapped_column(BigInteger, primary_key=True, autoincrement=True)
    code: Mapped[str] = mapped_column(String(32), nullable=False, unique=True)
    target_url: Mapped[str] = mapped_column(String(2000), nullable=False)
    title: Mapped[str] = mapped_column(
        String(120), nullable=False, default="", server_default=text("''")
    )
    clicks: Mapped[int] = mapped_column(
        BigInteger, nullable=False, default=0, server_default=text("0")
    )
    max_clicks: Mapped[int | None] = mapped_column(Integer, nullable=True)
    expires_at: Mapped[datetime | None] = mapped_column(DateTime, nullable=True, index=True)
    enabled: Mapped[bool] = mapped_column(
        Boolean, nullable=False, default=True, server_default=text("1")
    )
    created_at: Mapped[datetime] = mapped_column(DateTime, nullable=False)
    updated_at: Mapped[datetime] = mapped_column(DateTime, nullable=False)


class PlatformPaste(Base):
    """加密跨设备剪贴板 / Pastebin（AES-256-GCM 密文存储，支持阅后即焚与访问密码）。"""

    __tablename__ = "platform_pastes"

    id: Mapped[int] = mapped_column(BigInteger, primary_key=True, autoincrement=True)
    slug: Mapped[str] = mapped_column(String(32), nullable=False, unique=True)
    title: Mapped[str] = mapped_column(
        String(120), nullable=False, default="", server_default=text("''")
    )
    language: Mapped[str] = mapped_column(
        String(32), nullable=False, default="text", server_default=text("'text'")
    )
    content_encrypted: Mapped[str] = mapped_column(Text, nullable=False)
    password_hash: Mapped[str | None] = mapped_column(String(128), nullable=True)
    burn_after_read: Mapped[bool] = mapped_column(
        Boolean, nullable=False, default=False, server_default=text("0")
    )
    max_views: Mapped[int | None] = mapped_column(Integer, nullable=True)
    views: Mapped[int] = mapped_column(Integer, nullable=False, default=0, server_default=text("0"))
    expires_at: Mapped[datetime | None] = mapped_column(DateTime, nullable=True, index=True)
    created_at: Mapped[datetime] = mapped_column(DateTime, nullable=False)


class PlatformFileDrop(Base):
    """文件中转站 / 临时网盘分享记录（支持提取码、过期时间与下载次数限制）。"""

    __tablename__ = "platform_file_drops"

    id: Mapped[int] = mapped_column(BigInteger, primary_key=True, autoincrement=True)
    token: Mapped[str] = mapped_column(String(32), nullable=False, unique=True)
    filename: Mapped[str] = mapped_column(String(255), nullable=False)
    storage_relpath: Mapped[str] = mapped_column(String(500), nullable=False)
    content_type: Mapped[str] = mapped_column(
        String(120),
        nullable=False,
        default="application/octet-stream",
        server_default=text("'application/octet-stream'"),
    )
    size_bytes: Mapped[int] = mapped_column(BigInteger, nullable=False, default=0)
    sha256: Mapped[str] = mapped_column(String(64), nullable=False)
    password_hash: Mapped[str | None] = mapped_column(String(128), nullable=True)
    max_downloads: Mapped[int | None] = mapped_column(Integer, nullable=True)
    downloads: Mapped[int] = mapped_column(
        Integer, nullable=False, default=0, server_default=text("0")
    )
    expires_at: Mapped[datetime | None] = mapped_column(DateTime, nullable=True, index=True)
    remark: Mapped[str] = mapped_column(
        String(255), nullable=False, default="", server_default=text("''")
    )
    created_at: Mapped[datetime] = mapped_column(DateTime, nullable=False)


class PlatformCronJob(Base):
    """HTTP 定时任务 / Webhook 自动化作业。"""

    __tablename__ = "platform_cron_jobs"

    id: Mapped[int] = mapped_column(BigInteger, primary_key=True, autoincrement=True)
    name: Mapped[str] = mapped_column(String(80), nullable=False)
    enabled: Mapped[bool] = mapped_column(
        Boolean, nullable=False, default=True, server_default=text("1")
    )
    schedule_type: Mapped[str] = mapped_column(
        String(16), nullable=False, default="interval", server_default=text("'interval'")
    )
    interval_minutes: Mapped[int] = mapped_column(
        Integer, nullable=False, default=60, server_default=text("60")
    )
    daily_hour: Mapped[int] = mapped_column(
        Integer, nullable=False, default=8, server_default=text("8")
    )
    daily_minute: Mapped[int] = mapped_column(
        Integer, nullable=False, default=0, server_default=text("0")
    )
    method: Mapped[str] = mapped_column(
        String(10), nullable=False, default="GET", server_default=text("'GET'")
    )
    url: Mapped[str] = mapped_column(String(1000), nullable=False)
    headers_json: Mapped[str] = mapped_column(Text, nullable=False, default="{}")
    body: Mapped[str] = mapped_column(Text, nullable=False, default="")
    timeout_secs: Mapped[int] = mapped_column(
        Integer, nullable=False, default=15, server_default=text("15")
    )
    expected_status: Mapped[int] = mapped_column(
        Integer, nullable=False, default=200, server_default=text("200")
    )
    notify_on_failure: Mapped[bool] = mapped_column(
        Boolean, nullable=False, default=True, server_default=text("1")
    )
    last_run_at: Mapped[datetime | None] = mapped_column(DateTime, nullable=True)
    last_status: Mapped[str] = mapped_column(
        String(16), nullable=False, default="pending", server_default=text("'pending'")
    )
    last_http_code: Mapped[int | None] = mapped_column(Integer, nullable=True)
    last_duration_ms: Mapped[int | None] = mapped_column(Integer, nullable=True)
    last_error: Mapped[str] = mapped_column(
        String(500), nullable=False, default="", server_default=text("''")
    )
    created_at: Mapped[datetime] = mapped_column(DateTime, nullable=False)
    updated_at: Mapped[datetime] = mapped_column(DateTime, nullable=False)


class PlatformCronLog(Base):
    """HTTP 定时任务执行历史日志。"""

    __tablename__ = "platform_cron_logs"

    id: Mapped[int] = mapped_column(BigInteger, primary_key=True, autoincrement=True)
    job_id: Mapped[int] = mapped_column(
        BigInteger,
        ForeignKey("platform_cron_jobs.id", ondelete="CASCADE"),
        nullable=False,
        index=True,
    )
    trigger: Mapped[str] = mapped_column(
        String(16), nullable=False, default="schedule", server_default=text("'schedule'")
    )
    success: Mapped[bool] = mapped_column(Boolean, nullable=False)
    http_code: Mapped[int | None] = mapped_column(Integer, nullable=True)
    duration_ms: Mapped[int] = mapped_column(
        Integer, nullable=False, default=0, server_default=text("0")
    )
    response_snippet: Mapped[str] = mapped_column(
        String(500), nullable=False, default="", server_default=text("''")
    )
    error_message: Mapped[str] = mapped_column(
        String(500), nullable=False, default="", server_default=text("''")
    )
    created_at: Mapped[datetime] = mapped_column(DateTime, nullable=False, index=True)
