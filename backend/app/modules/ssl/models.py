"""域名 SSL 证书、DNS 账户与 ACME 账户 ORM 模型。

敏感字段（DNS API 凭据 JSON、ACME 账户私钥、EAB HMAC Key、证书私钥）均使用
``FERNET_KEY`` 加密入库，接口响应绝不回显明文。
"""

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
from sqlalchemy.dialects.mysql import MEDIUMTEXT
from sqlalchemy.orm import Mapped, mapped_column

from app.core.database import Base

_LongText = Text().with_variant(MEDIUMTEXT(), "mysql")


class DnsAccount(Base):
    """DNS 解析服务商账户（用于 ACME DNS-01 挑战自动添加/清理 TXT 记录）。"""

    __tablename__ = "ssl_dns_accounts"

    id: Mapped[int] = mapped_column(BigInteger, primary_key=True, autoincrement=True)
    name: Mapped[str] = mapped_column(String(80), nullable=False, unique=True, index=True)
    provider: Mapped[str] = mapped_column(String(32), nullable=False, index=True)
    credentials_encrypted: Mapped[str] = mapped_column(_LongText, nullable=False)
    remark: Mapped[str] = mapped_column(
        String(255), nullable=False, default="", server_default=text("''")
    )
    last_verified_at: Mapped[datetime | None] = mapped_column(DateTime, nullable=True)
    last_verify_error: Mapped[str | None] = mapped_column(Text, nullable=True)
    created_at: Mapped[datetime] = mapped_column(DateTime, nullable=False)
    updated_at: Mapped[datetime] = mapped_column(DateTime, nullable=False)


class AcmeAccount(Base):
    """ACME CA 账户（Let's Encrypt / ZeroSSL / GTS / 自定义 Directory）。"""

    __tablename__ = "ssl_acme_accounts"

    id: Mapped[int] = mapped_column(BigInteger, primary_key=True, autoincrement=True)
    name: Mapped[str] = mapped_column(String(80), nullable=False, unique=True, index=True)
    ca_provider: Mapped[str] = mapped_column(String(32), nullable=False, index=True)
    directory_url: Mapped[str] = mapped_column(String(500), nullable=False)
    email: Mapped[str] = mapped_column(
        String(190), nullable=False, default="", server_default=text("''")
    )
    account_url: Mapped[str | None] = mapped_column(String(500), nullable=True)
    account_key_encrypted: Mapped[str | None] = mapped_column(_LongText, nullable=True)
    eab_kid: Mapped[str | None] = mapped_column(String(255), nullable=True)
    eab_hmac_encrypted: Mapped[str | None] = mapped_column(Text, nullable=True)
    created_at: Mapped[datetime] = mapped_column(DateTime, nullable=False)
    updated_at: Mapped[datetime] = mapped_column(DateTime, nullable=False)


class SslCertificate(Base):
    """域名 SSL 证书记录（支持 ACME DNS-01 自动签发续签与手动上传 PEM）。"""

    __tablename__ = "ssl_certificates"

    id: Mapped[int] = mapped_column(BigInteger, primary_key=True, autoincrement=True)
    name: Mapped[str] = mapped_column(String(120), nullable=False)
    primary_domain: Mapped[str] = mapped_column(String(255), nullable=False, index=True)
    domains_json: Mapped[str] = mapped_column(Text, nullable=False)
    source: Mapped[str] = mapped_column(
        String(16), nullable=False, default="acme", server_default="acme"
    )  # acme | manual
    key_type: Mapped[str] = mapped_column(
        String(16), nullable=False, default="ec256", server_default="ec256"
    )  # ec256 | ec384
    status: Mapped[str] = mapped_column(
        String(16), nullable=False, default="pending", server_default="pending", index=True
    )  # pending | issuing | active | expiring | expired | failed
    dns_account_id: Mapped[int | None] = mapped_column(
        BigInteger, ForeignKey("ssl_dns_accounts.id", ondelete="RESTRICT"), nullable=True
    )
    acme_account_id: Mapped[int | None] = mapped_column(
        BigInteger, ForeignKey("ssl_acme_accounts.id", ondelete="RESTRICT"), nullable=True
    )
    auto_renew: Mapped[bool] = mapped_column(
        Boolean, nullable=False, default=True, server_default=text("1")
    )
    renew_before_days: Mapped[int] = mapped_column(
        Integer, nullable=False, default=30, server_default=text("30")
    )
    auto_deploy: Mapped[bool] = mapped_column(
        Boolean, nullable=False, default=True, server_default=text("1")
    )
    deploy_subdir: Mapped[str] = mapped_column(String(128), nullable=False)
    trigger_reload: Mapped[bool] = mapped_column(
        Boolean, nullable=False, default=True, server_default=text("1")
    )
    issuer: Mapped[str | None] = mapped_column(String(255), nullable=True)
    serial_number: Mapped[str | None] = mapped_column(String(128), nullable=True)
    fingerprint_sha256: Mapped[str | None] = mapped_column(String(128), nullable=True)
    not_before: Mapped[datetime | None] = mapped_column(DateTime, nullable=True)
    not_after: Mapped[datetime | None] = mapped_column(DateTime, nullable=True, index=True)
    fullchain_pem: Mapped[str | None] = mapped_column(_LongText, nullable=True)
    privkey_encrypted: Mapped[str | None] = mapped_column(_LongText, nullable=True)
    last_issued_at: Mapped[datetime | None] = mapped_column(DateTime, nullable=True)
    last_deployed_at: Mapped[datetime | None] = mapped_column(DateTime, nullable=True)
    last_error: Mapped[str | None] = mapped_column(Text, nullable=True)
    last_log: Mapped[str | None] = mapped_column(_LongText, nullable=True)
    created_at: Mapped[datetime] = mapped_column(DateTime, nullable=False)
    updated_at: Mapped[datetime] = mapped_column(DateTime, nullable=False)
