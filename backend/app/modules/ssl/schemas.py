"""域名 SSL 证书、DNS 账户与 ACME 账户请求/响应模型。"""

from __future__ import annotations

from typing import Any, Literal

from pydantic import BaseModel, Field

DnsProviderCode = Literal["huawei", "webhook", "cloudflare", "aliyun", "dnspod"]
AcmeProviderCode = Literal[
    "letsencrypt", "letsencrypt_staging", "zerossl", "google_trust", "custom"
]
CertKeyType = Literal["ec256", "ec384"]
CertSource = Literal["acme", "manual"]


class DnsAccountCreate(BaseModel):
    name: str = Field(..., min_length=1, max_length=80)
    provider: DnsProviderCode
    credentials: dict[str, Any] = Field(default_factory=dict)
    remark: str = Field(default="", max_length=255)


class DnsAccountUpdate(BaseModel):
    name: str | None = Field(default=None, min_length=1, max_length=80)
    provider: DnsProviderCode | None = None
    credentials: dict[str, Any] | None = None
    remark: str | None = Field(default=None, max_length=255)


class DnsAccountOut(BaseModel):
    id: int
    name: str
    provider: str
    provider_label: str
    public_fields: dict[str, str]
    configured_secret_fields: list[str]
    masked_secrets: dict[str, str]
    remark: str
    ref_count: int = 0
    last_verified_at: str | None
    last_verify_error: str | None
    created_at: str
    updated_at: str


class AcmeAccountCreate(BaseModel):
    name: str = Field(..., min_length=1, max_length=80)
    ca_provider: AcmeProviderCode
    directory_url: str | None = Field(default=None, max_length=500)
    email: str = Field(default="", max_length=190)
    eab_kid: str | None = Field(default=None, max_length=255)
    eab_hmac_key: str | None = Field(default=None, max_length=512)


class AcmeAccountUpdate(BaseModel):
    name: str | None = Field(default=None, min_length=1, max_length=80)
    email: str | None = Field(default=None, max_length=190)
    directory_url: str | None = Field(default=None, max_length=500)
    eab_kid: str | None = Field(default=None, max_length=255)
    eab_hmac_key: str | None = Field(default=None, max_length=512)


class AcmeAccountOut(BaseModel):
    id: int
    name: str
    ca_provider: str
    ca_label: str
    directory_url: str
    email: str
    account_url: str | None
    has_account_key: bool
    eab_kid: str | None
    has_eab_hmac: bool
    ref_count: int = 0
    created_at: str
    updated_at: str


class CertificateCreate(BaseModel):
    name: str = Field(..., min_length=1, max_length=120)
    domains: list[str] = Field(..., min_length=1, max_length=20)
    key_type: CertKeyType = "ec256"
    dns_account_id: int
    acme_account_id: int
    auto_renew: bool = True
    renew_before_days: int = Field(default=30, ge=1, le=89)
    auto_deploy: bool = True
    deploy_subdir: str | None = Field(default=None, max_length=128)
    trigger_reload: bool = True
    issue_immediately: bool = False


class CertificateUpload(BaseModel):
    name: str = Field(..., min_length=1, max_length=120)
    fullchain_pem: str = Field(..., min_length=32)
    privkey_pem: str = Field(..., min_length=32)
    auto_deploy: bool = True
    deploy_subdir: str | None = Field(default=None, max_length=128)
    trigger_reload: bool = True


class CertificateUpdate(BaseModel):
    name: str | None = Field(default=None, min_length=1, max_length=120)
    source: CertSource | None = None
    domains: list[str] | None = Field(default=None, min_length=1, max_length=20)
    key_type: CertKeyType | None = None
    dns_account_id: int | None = None
    acme_account_id: int | None = None
    auto_renew: bool | None = None
    renew_before_days: int | None = Field(default=None, ge=1, le=89)
    auto_deploy: bool | None = None
    deploy_subdir: str | None = Field(default=None, max_length=128)
    trigger_reload: bool | None = None


class CertificateOut(BaseModel):
    id: int
    name: str
    primary_domain: str
    domains: list[str]
    source: str
    key_type: str
    status: str
    dns_account_id: int | None
    dns_account_name: str | None
    dns_provider: str | None
    acme_account_id: int | None
    acme_account_name: str | None
    auto_renew: bool
    renew_before_days: int
    auto_deploy: bool
    deploy_subdir: str
    deploy_path: str
    trigger_reload: bool
    issuer: str | None
    serial_number: str | None
    fingerprint_sha256: str | None
    not_before: str | None
    not_after: str | None
    days_remaining: int | None
    has_certificate: bool
    last_issued_at: str | None
    last_deployed_at: str | None
    last_error: str | None
    last_log: str | None
    created_at: str
    updated_at: str


class CertificateIssueRequest(BaseModel):
    propagation_wait_secs: int = Field(default=60, ge=5, le=300)
    propagation_check_doh: bool = True


class SslRuntimeConfigUpdate(BaseModel):
    site_domain: str = Field(..., min_length=1, max_length=255)
    force_https: bool = False
    block_ip_direct: bool = False
    enable_hsts: bool = False
    client_max_body_mb: int = Field(default=20, ge=1, le=1024)
    ip_blacklist: list[str] = Field(default_factory=list)


class ProxyRuleCreate(BaseModel):
    name: str = Field(..., min_length=1, max_length=80)
    domain: str = Field(..., min_length=1, max_length=253)
    upstream_url: str = Field(..., min_length=1, max_length=500)
    enabled: bool = True
    websocket: bool = True
    client_max_body_mb: int = Field(default=50, ge=1, le=2048)
    require_auth: bool = False
    health_check_path: str = Field(default="", max_length=120)
    remark: str = Field(default="", max_length=255)


class ProxyRuleUpdate(BaseModel):
    name: str | None = Field(default=None, min_length=1, max_length=80)
    domain: str | None = Field(default=None, min_length=1, max_length=253)
    upstream_url: str | None = Field(default=None, min_length=1, max_length=500)
    enabled: bool | None = None
    websocket: bool | None = None
    client_max_body_mb: int | None = Field(default=None, ge=1, le=2048)
    require_auth: bool | None = None
    health_check_path: str | None = Field(default=None, max_length=120)
    remark: str | None = Field(default=None, max_length=255)


class ProxyRuleOut(BaseModel):
    id: int
    name: str
    domain: str
    upstream_url: str
    enabled: bool
    websocket: bool
    client_max_body_mb: int
    require_auth: bool = False
    health_check_path: str = ""
    health_status: str = "unknown"
    health_latency_ms: int | None = None
    last_checked_at: str | None = None
    remark: str
    created_at: str
    updated_at: str
