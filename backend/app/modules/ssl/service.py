"""域名 SSL 证书、DNS 账户与 ACME 账户核心服务。

设计要点：
- 所有 DNS API 凭据、ACME 账户私钥、EAB HMAC Key 与证书私钥均使用 ``FERNET_KEY``
  加密入库，接口响应绝不回显明文（仅返回公开字段、已配置密钥字段名与掩码预览）；
- ACME v2 协议、DNS-01 记录增删、DoH 传播探测、CSR/密钥生成及 X.509 解析全部下沉到
  Rust 原生扩展 ``qingci_accel``；
- 证书落盘采用同目录临时文件 + ``os.replace`` 原子替换，私钥固定权限 ``0600``；
- 签发/续签通过 MySQL ``GET_LOCK('qingci_ssl_cert_{id}', 0)`` 保证多 worker 互斥。
"""

from __future__ import annotations

import asyncio
import json
import os
import re
import shlex
import subprocess
import tempfile
from datetime import datetime
from pathlib import Path
from typing import Any

from cryptography.fernet import Fernet, InvalidToken
from loguru import logger
from sqlalchemy import func, select, text
from sqlalchemy.ext.asyncio import AsyncSession

from app.core import accel
from app.core.config import settings
from app.core.database import SessionLocal, engine
from app.core.errors import BizError, ErrorCode
from app.core.utils import to_iso8601, utc_now_naive
from app.modules.ssl.models import AcmeAccount, DnsAccount, SslCertificate
from app.modules.ssl.schemas import (
    AcmeAccountCreate,
    AcmeAccountOut,
    AcmeAccountUpdate,
    CertificateCreate,
    CertificateIssueRequest,
    CertificateOut,
    CertificateUpdate,
    CertificateUpload,
    DnsAccountCreate,
    DnsAccountOut,
    DnsAccountUpdate,
)

# ---------------- 服务商与 CA 元数据 ----------------

DNS_PROVIDERS: dict[str, dict[str, Any]] = {
    "huawei": {
        "code": "huawei",
        "label": "华为云 DNS",
        "description": "使用 AK/SK（SDK-HMAC-SHA256）管理华为云公网域名解析",
        "fields": [
            {
                "key": "access_key",
                "label": "Access Key (AK)",
                "secret": True,
                "required": True,
                "placeholder": "输入华为云 IAM Access Key ID",
            },
            {
                "key": "secret_key",
                "label": "Secret Key (SK)",
                "secret": True,
                "required": True,
                "placeholder": "输入华为云 IAM Secret Access Key",
            },
            {
                "key": "region",
                "label": "区域（Region）",
                "secret": False,
                "required": False,
                "default": "cn-north-4",
                "placeholder": "例如 cn-north-4 / ap-southeast-1",
            },
            {
                "key": "endpoint",
                "label": "自定义 Endpoint（可选）",
                "secret": False,
                "required": False,
                "placeholder": "留空默认 https://dns.{region}.myhuaweicloud.com",
            },
        ],
    },
    "webhook": {
        "code": "webhook",
        "label": "自定义 Webhook",
        "description": "向任意 HTTP(S) 服务发送 verify / present / cleanup JSON 回调",
        "fields": [
            {
                "key": "endpoint_url",
                "label": "回调 URL",
                "secret": False,
                "required": True,
                "placeholder": "https://dns-hook.example.com/acme",
            },
            {
                "key": "auth_header",
                "label": "鉴权请求头名称",
                "secret": False,
                "required": False,
                "default": "Authorization",
                "placeholder": "默认 Authorization",
            },
            {
                "key": "auth_token",
                "label": "鉴权请求头值（可选）",
                "secret": True,
                "required": False,
                "placeholder": "例如 Bearer your-token",
            },
            {
                "key": "hmac_secret",
                "label": "HMAC 签名密钥（可选）",
                "secret": True,
                "required": False,
                "placeholder": "配置后附带 X-Webhook-Signature: sha256=...",
            },
            {
                "key": "timeout_secs",
                "label": "超时时间（秒）",
                "secret": False,
                "required": False,
                "default": "30",
                "placeholder": "5–120，默认 30",
            },
        ],
    },
    "cloudflare": {
        "code": "cloudflare",
        "label": "Cloudflare",
        "description": "使用 API Token（需具备 Zone:DNS:Edit 权限）管理 Cloudflare 解析",
        "fields": [
            {
                "key": "api_token",
                "label": "API Token",
                "secret": True,
                "required": True,
                "placeholder": "输入具有 DNS 编辑权限的 API Token",
            },
            {
                "key": "zone_id",
                "label": "Zone ID（可选）",
                "secret": False,
                "required": False,
                "placeholder": "留空将按域名自动查找",
            },
        ],
    },
    "aliyun": {
        "code": "aliyun",
        "label": "阿里云 DNS",
        "description": "使用 AccessKey ID / Secret（Alidns OpenAPI RPC v1）",
        "fields": [
            {
                "key": "access_key_id",
                "label": "AccessKey ID",
                "secret": True,
                "required": True,
                "placeholder": "输入阿里云 AccessKey ID",
            },
            {
                "key": "access_key_secret",
                "label": "AccessKey Secret",
                "secret": True,
                "required": True,
                "placeholder": "输入阿里云 AccessKey Secret",
            },
        ],
    },
    "dnspod": {
        "code": "dnspod",
        "label": "腾讯云 DNSPod",
        "description": "使用腾讯云 SecretId / SecretKey（TC3-HMAC-SHA256）",
        "fields": [
            {
                "key": "secret_id",
                "label": "SecretId",
                "secret": True,
                "required": True,
                "placeholder": "输入腾讯云 SecretId",
            },
            {
                "key": "secret_key",
                "label": "SecretKey",
                "secret": True,
                "required": True,
                "placeholder": "输入腾讯云 SecretKey",
            },
        ],
    },
}

ACME_PROVIDERS: dict[str, dict[str, Any]] = {
    "letsencrypt": {
        "code": "letsencrypt",
        "label": "Let's Encrypt（正式）",
        "directory_url": "https://acme-v02.api.letsencrypt.org/directory",
        "requires_eab": False,
    },
    "letsencrypt_staging": {
        "code": "letsencrypt_staging",
        "label": "Let's Encrypt（测试 Staging）",
        "directory_url": "https://acme-staging-v02.api.letsencrypt.org/directory",
        "requires_eab": False,
    },
    "zerossl": {
        "code": "zerossl",
        "label": "ZeroSSL",
        "directory_url": "https://acme.zerossl.com/v2/DV90",
        "requires_eab": True,
    },
    "google_trust": {
        "code": "google_trust",
        "label": "Google Trust Services",
        "directory_url": "https://dv.acme-v02.api.pki.goog/directory",
        "requires_eab": True,
    },
    "custom": {
        "code": "custom",
        "label": "自定义 ACME Directory",
        "directory_url": "",
        "requires_eab": False,
    },
}

_DOMAIN_LABEL_RE = re.compile(r"^[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?$")
_SUBDIR_RE = re.compile(r"^[a-zA-Z0-9._-]+$")
_MAX_LOG_CHARS = 64000


# ---------------- 加解密与掩码 ----------------


def _fernet() -> Fernet:
    return Fernet(settings.FERNET_KEY.encode("utf-8"))


def encrypt_secret(plaintext: str | None) -> str | None:
    if not plaintext:
        return None
    return _fernet().encrypt(plaintext.encode("utf-8")).decode("ascii")


def decrypt_secret(ciphertext: str | None, *, label: str = "凭据") -> str:
    if not ciphertext:
        return ""
    try:
        return _fernet().decrypt(ciphertext.encode("ascii")).decode("utf-8")
    except InvalidToken as exc:
        raise BizError(ErrorCode.INTERNAL_ERROR, f"{label}无法解密，请检查 FERNET_KEY") from exc


def _mask_secret(value: str) -> str:
    if not value:
        return ""
    if len(value) <= 6:
        return "****"
    return f"{value[:2]}****{value[-2:]}"


def _format_dt(dt: datetime | None) -> str | None:
    return to_iso8601(dt) if dt is not None else None


def _parse_iso_to_naive_utc(raw: str | None) -> datetime | None:
    if not raw:
        return None
    norm = raw.replace("Z", "+00:00")
    dt = datetime.fromisoformat(norm)
    if dt.tzinfo is not None:
        return dt.replace(tzinfo=None)
    return dt


# ---------------- 域名与路径校验 ----------------


def normalize_and_validate_domains(domains: list[str]) -> list[str]:
    result: list[str] = []
    seen: set[str] = set()
    for raw in domains:
        d = raw.strip().lower().rstrip(".")
        if not d:
            continue
        check_part = d[2:] if d.startswith("*.") else d
        if "*" in check_part or len(check_part) > 253 or "." not in check_part:
            raise BizError(ErrorCode.PARAM_INVALID, f"域名格式无效: {raw}")
        labels = check_part.split(".")
        if not all(_DOMAIN_LABEL_RE.match(lbl) for lbl in labels):
            raise BizError(ErrorCode.PARAM_INVALID, f"域名格式无效: {raw}")
        if d not in seen:
            seen.add(d)
            result.append(d)
    if not result:
        raise BizError(ErrorCode.PARAM_INVALID, "至少需要填写一个有效域名")
    if len(result) > 20:
        raise BizError(ErrorCode.PARAM_INVALID, "单张证书最多支持 20 个域名")
    return result


def default_deploy_subdir(primary_domain: str) -> str:
    d = primary_domain.strip().lower().rstrip(".")
    if d.startswith("*."):
        d = "wildcard." + d[2:]
    safe = re.sub(r"[^a-zA-Z0-9._-]", "_", d)
    return safe[:120] or "default"


def validate_deploy_subdir(subdir: str | None, primary_domain: str) -> str:
    if subdir is None or not subdir.strip():
        return default_deploy_subdir(primary_domain)
    cleaned = subdir.strip()
    if cleaned in {".", ".."} or not _SUBDIR_RE.match(cleaned) or ".." in cleaned:
        raise BizError(
            ErrorCode.PARAM_INVALID,
            "部署子目录仅允许字母、数字、点、短横线和下划线，且不得包含路径跳转",
        )
    return cleaned


def _cert_deploy_dir(subdir: str) -> Path:
    root = settings.cert_path.resolve()
    target = (root / subdir).resolve()
    if not target.is_relative_to(root) or target == root:
        raise BizError(ErrorCode.CERT_DEPLOY_FAILED, "证书部署路径越界")
    return target


def _write_atomic(path: Path, content: bytes, mode: int) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    fd, tmp_name = tempfile.mkstemp(dir=str(path.parent), prefix=f".{path.name}.")
    tmp_path = Path(tmp_name)
    try:
        with os.fdopen(fd, "wb") as fh:
            fh.write(content)
            fh.flush()
            os.fsync(fh.fileno())
        os.chmod(tmp_path, mode)
        os.replace(tmp_path, path)
    except Exception:
        if tmp_path.exists():
            tmp_path.unlink(missing_ok=True)
        raise


def _append_log(existing: str | None, addition: str) -> str:
    combined = f"{existing}\n{addition}".strip() if existing else addition.strip()
    if len(combined) > _MAX_LOG_CHARS:
        combined = combined[-_MAX_LOG_CHARS:]
    return combined


# ---------------- Provider 凭据规整 ----------------


def _sanitize_dns_credentials(
    provider: str,
    incoming: dict[str, Any],
    existing: dict[str, str] | None = None,
) -> dict[str, str]:
    meta = DNS_PROVIDERS.get(provider)
    if meta is None:
        raise BizError(ErrorCode.PARAM_INVALID, f"不支持的 DNS 服务商: {provider}")
    merged: dict[str, str] = dict(existing or {})
    for field in meta["fields"]:
        key = field["key"]
        if key in incoming and incoming[key] is not None:
            val = str(incoming[key]).strip()
            if field["secret"]:
                # 编辑时留空视为保留原密钥
                if val:
                    merged[key] = val
            else:
                merged[key] = val
        elif key not in merged and field.get("default"):
            merged[key] = str(field["default"])

    for field in meta["fields"]:
        key = field["key"]
        if field["required"] and not merged.get(key, "").strip():
            raise BizError(
                ErrorCode.PARAM_INVALID, f"{meta['label']} 缺少必填字段：{field['label']}"
            )

    if provider == "webhook":
        url = merged.get("endpoint_url", "")
        if not (url.startswith("https://") or url.startswith("http://")):
            raise BizError(
                ErrorCode.PARAM_INVALID, "Webhook 回调 URL 必须以 http:// 或 https:// 开头"
            )
        timeout_raw = merged.get("timeout_secs", "30")
        try:
            timeout_int = max(5, min(120, int(timeout_raw)))
        except ValueError as exc:
            raise BizError(ErrorCode.PARAM_INVALID, "Webhook 超时时间必须为整数秒") from exc
        merged["timeout_secs"] = str(timeout_int)

    return merged


def _serialize_dns_account(row: DnsAccount, ref_count: int = 0) -> DnsAccountOut:
    meta = DNS_PROVIDERS.get(row.provider, {"label": row.provider, "fields": []})
    try:
        creds = json.loads(decrypt_secret(row.credentials_encrypted, label="DNS 账户凭据"))
    except Exception:
        creds = {}

    public_fields: dict[str, str] = {}
    configured_secrets: list[str] = []
    masked_secrets: dict[str, str] = {}
    for field in meta["fields"]:
        key = field["key"]
        val = str(creds.get(key, "") or "")
        if field["secret"]:
            if val:
                configured_secrets.append(key)
                masked_secrets[key] = _mask_secret(val)
        else:
            public_fields[key] = val

    return DnsAccountOut(
        id=row.id,
        name=row.name,
        provider=row.provider,
        provider_label=meta["label"],
        public_fields=public_fields,
        configured_secret_fields=configured_secrets,
        masked_secrets=masked_secrets,
        remark=row.remark,
        ref_count=ref_count,
        last_verified_at=_format_dt(row.last_verified_at),
        last_verify_error=row.last_verify_error,
        created_at=_format_dt(row.created_at) or "",
        updated_at=_format_dt(row.updated_at) or "",
    )


def _serialize_acme_account(row: AcmeAccount, ref_count: int = 0) -> AcmeAccountOut:
    meta = ACME_PROVIDERS.get(row.ca_provider, {"label": row.ca_provider})
    return AcmeAccountOut(
        id=row.id,
        name=row.name,
        ca_provider=row.ca_provider,
        ca_label=meta["label"],
        directory_url=row.directory_url,
        email=row.email,
        account_url=row.account_url,
        has_account_key=bool(row.account_key_encrypted),
        eab_kid=row.eab_kid,
        has_eab_hmac=bool(row.eab_hmac_encrypted),
        ref_count=ref_count,
        created_at=_format_dt(row.created_at) or "",
        updated_at=_format_dt(row.updated_at) or "",
    )


def _compute_cert_status_and_days(row: SslCertificate) -> tuple[str, int | None]:
    if row.not_after is None:
        return row.status, None
    now = utc_now_naive()
    days = (row.not_after - now).days
    if row.status == "issuing":
        return "issuing", days
    if row.not_after <= now:
        return "expired", days
    if days <= int(row.renew_before_days or 30):
        return "expiring", days
    return "active", days


def _serialize_cert(
    row: SslCertificate,
    dns_map: dict[int, DnsAccount],
    acme_map: dict[int, AcmeAccount],
) -> CertificateOut:
    try:
        domains = json.loads(row.domains_json)
        if not isinstance(domains, list):
            domains = [row.primary_domain]
    except json.JSONDecodeError:
        domains = [row.primary_domain]

    dns_acc = dns_map.get(row.dns_account_id) if row.dns_account_id else None
    acme_acc = acme_map.get(row.acme_account_id) if row.acme_account_id else None
    status, days_remaining = _compute_cert_status_and_days(row)
    deploy_full = _cert_deploy_dir(row.deploy_subdir)

    return CertificateOut(
        id=row.id,
        name=row.name,
        primary_domain=row.primary_domain,
        domains=[str(d) for d in domains],
        source=row.source,
        key_type=row.key_type,
        status=status,
        dns_account_id=row.dns_account_id,
        dns_account_name=dns_acc.name if dns_acc else None,
        dns_provider=dns_acc.provider if dns_acc else None,
        acme_account_id=row.acme_account_id,
        acme_account_name=acme_acc.name if acme_acc else None,
        auto_renew=row.auto_renew,
        renew_before_days=row.renew_before_days,
        auto_deploy=row.auto_deploy,
        deploy_subdir=row.deploy_subdir,
        deploy_path=str(deploy_full),
        trigger_reload=row.trigger_reload,
        issuer=row.issuer,
        serial_number=row.serial_number,
        fingerprint_sha256=row.fingerprint_sha256,
        not_before=_format_dt(row.not_before),
        not_after=_format_dt(row.not_after),
        days_remaining=days_remaining,
        has_certificate=bool(row.fullchain_pem and row.privkey_encrypted),
        last_issued_at=_format_dt(row.last_issued_at),
        last_deployed_at=_format_dt(row.last_deployed_at),
        last_error=row.last_error,
        last_log=row.last_log,
        created_at=_format_dt(row.created_at) or "",
        updated_at=_format_dt(row.updated_at) or "",
    )


# ---------------- 概览 ----------------


async def get_overview(db: AsyncSession) -> dict[str, Any]:
    certs = await list_certificates(db)
    dns_accounts = await list_dns_accounts(db)
    acme_accounts = await list_acme_accounts(db)
    summary = {
        "total": len(certs),
        "active": sum(1 for c in certs if c.status == "active"),
        "expiring_soon": sum(1 for c in certs if c.status == "expiring"),
        "expired": sum(1 for c in certs if c.status == "expired"),
        "failed": sum(1 for c in certs if c.status == "failed"),
        "pending": sum(1 for c in certs if c.status == "pending"),
    }
    return {
        "summary": summary,
        "cert_dir": str(settings.cert_path),
        "reload_hook_configured": bool(settings.CERT_RELOAD_CMD.strip()),
        "dns_providers": list(DNS_PROVIDERS.values()),
        "acme_providers": list(ACME_PROVIDERS.values()),
        "certificates": [c.model_dump() for c in certs],
        "dns_accounts": [d.model_dump() for d in dns_accounts],
        "acme_accounts": [a.model_dump() for a in acme_accounts],
    }


# ---------------- DNS 账户 CRUD ----------------


async def list_dns_accounts(db: AsyncSession) -> list[DnsAccountOut]:
    rows = (await db.execute(select(DnsAccount).order_by(DnsAccount.id.asc()))).scalars().all()
    counts = dict(
        (
            await db.execute(
                select(SslCertificate.dns_account_id, func.count(SslCertificate.id))
                .where(SslCertificate.dns_account_id.is_not(None))
                .group_by(SslCertificate.dns_account_id)
            )
        ).all()
    )
    return [_serialize_dns_account(r, int(counts.get(r.id, 0))) for r in rows]


async def create_dns_account(db: AsyncSession, body: DnsAccountCreate) -> DnsAccountOut:
    name = body.name.strip()
    exists = (
        await db.execute(select(DnsAccount.id).where(DnsAccount.name == name))
    ).scalar_one_or_none()
    if exists is not None:
        raise BizError(ErrorCode.PARAM_INVALID, f"DNS 账户名称「{name}」已存在")

    creds = _sanitize_dns_credentials(body.provider, body.credentials)
    enc = encrypt_secret(json.dumps(creds, ensure_ascii=False))
    assert enc is not None
    now = utc_now_naive()
    row = DnsAccount(
        name=name,
        provider=body.provider,
        credentials_encrypted=enc,
        remark=body.remark.strip(),
        created_at=now,
        updated_at=now,
    )
    db.add(row)
    await db.commit()
    await db.refresh(row)
    return _serialize_dns_account(row, 0)


async def update_dns_account(
    db: AsyncSession, account_id: int, body: DnsAccountUpdate
) -> DnsAccountOut:
    row = (
        await db.execute(select(DnsAccount).where(DnsAccount.id == account_id))
    ).scalar_one_or_none()
    if row is None:
        raise BizError(ErrorCode.DNS_ACCOUNT_NOT_FOUND)

    if body.name is not None:
        new_name = body.name.strip()
        if new_name != row.name:
            dup = (
                await db.execute(
                    select(DnsAccount.id).where(
                        DnsAccount.name == new_name, DnsAccount.id != account_id
                    )
                )
            ).scalar_one_or_none()
            if dup is not None:
                raise BizError(ErrorCode.PARAM_INVALID, f"DNS 账户名称「{new_name}」已存在")
            row.name = new_name

    target_provider = body.provider or row.provider
    if body.credentials is not None or target_provider != row.provider:
        existing_creds: dict[str, str] = {}
        if target_provider == row.provider:
            existing_creds = json.loads(
                decrypt_secret(row.credentials_encrypted, label="DNS 账户凭据")
            )
        merged = _sanitize_dns_credentials(target_provider, body.credentials or {}, existing_creds)
        enc = encrypt_secret(json.dumps(merged, ensure_ascii=False))
        assert enc is not None
        row.provider = target_provider
        row.credentials_encrypted = enc

    if body.remark is not None:
        row.remark = body.remark.strip()
    row.updated_at = utc_now_naive()
    await db.commit()
    await db.refresh(row)
    ref_count = (
        await db.execute(
            select(func.count(SslCertificate.id)).where(SslCertificate.dns_account_id == row.id)
        )
    ).scalar() or 0
    return _serialize_dns_account(row, int(ref_count))


async def delete_dns_account(db: AsyncSession, account_id: int) -> dict[str, Any]:
    row = (
        await db.execute(select(DnsAccount).where(DnsAccount.id == account_id))
    ).scalar_one_or_none()
    if row is None:
        raise BizError(ErrorCode.DNS_ACCOUNT_NOT_FOUND)
    ref_count = (
        await db.execute(
            select(func.count(SslCertificate.id)).where(SslCertificate.dns_account_id == row.id)
        )
    ).scalar() or 0
    if ref_count > 0:
        raise BizError(ErrorCode.DNS_ACCOUNT_IN_USE)
    await db.delete(row)
    await db.commit()
    return {"deleted_id": account_id}


async def verify_dns_account(db: AsyncSession, account_id: int) -> dict[str, Any]:
    row = (
        await db.execute(select(DnsAccount).where(DnsAccount.id == account_id))
    ).scalar_one_or_none()
    if row is None:
        raise BizError(ErrorCode.DNS_ACCOUNT_NOT_FOUND)

    creds_json = decrypt_secret(row.credentials_encrypted, label="DNS 账户凭据")
    raw_res = await asyncio.to_thread(accel.dns_verify_account_json, row.provider, creds_json)
    result: dict[str, Any] = json.loads(raw_res)

    now = utc_now_naive()
    row.last_verified_at = now
    row.updated_at = now
    if result.get("ok"):
        row.last_verify_error = None
        await db.commit()
        return {
            "ok": True,
            "message": str(result.get("message") or "验证成功"),
            "verified_at": _format_dt(now),
        }

    err_msg = str(result.get("message") or "DNS 账户验证失败")
    row.last_verify_error = err_msg[:1000]
    await db.commit()
    raise BizError(ErrorCode.DNS_ACCOUNT_VERIFY_FAILED, err_msg)


# ---------------- ACME 账户 CRUD ----------------


async def list_acme_accounts(db: AsyncSession) -> list[AcmeAccountOut]:
    rows = (await db.execute(select(AcmeAccount).order_by(AcmeAccount.id.asc()))).scalars().all()
    counts = dict(
        (
            await db.execute(
                select(SslCertificate.acme_account_id, func.count(SslCertificate.id))
                .where(SslCertificate.acme_account_id.is_not(None))
                .group_by(SslCertificate.acme_account_id)
            )
        ).all()
    )
    return [_serialize_acme_account(r, int(counts.get(r.id, 0))) for r in rows]


def _resolve_directory_url(ca_provider: str, custom_url: str | None) -> str:
    meta = ACME_PROVIDERS.get(ca_provider)
    if meta is None:
        raise BizError(ErrorCode.PARAM_INVALID, f"不支持的 CA 提供商: {ca_provider}")
    url = (custom_url or "").strip() or str(meta["directory_url"])
    if not (url.startswith("https://") or url.startswith("http://")):
        raise BizError(
            ErrorCode.PARAM_INVALID, "ACME Directory URL 必须以 http:// 或 https:// 开头"
        )
    return url


async def create_acme_account(db: AsyncSession, body: AcmeAccountCreate) -> AcmeAccountOut:
    name = body.name.strip()
    exists = (
        await db.execute(select(AcmeAccount.id).where(AcmeAccount.name == name))
    ).scalar_one_or_none()
    if exists is not None:
        raise BizError(ErrorCode.PARAM_INVALID, f"ACME 账户名称「{name}」已存在")

    directory_url = _resolve_directory_url(body.ca_provider, body.directory_url)
    account_key_pem = await asyncio.to_thread(accel.acme_generate_account_key_pem)
    now = utc_now_naive()
    row = AcmeAccount(
        name=name,
        ca_provider=body.ca_provider,
        directory_url=directory_url,
        email=body.email.strip(),
        account_key_encrypted=encrypt_secret(account_key_pem),
        eab_kid=body.eab_kid.strip() if body.eab_kid and body.eab_kid.strip() else None,
        eab_hmac_encrypted=(
            encrypt_secret(body.eab_hmac_key.strip())
            if body.eab_hmac_key and body.eab_hmac_key.strip()
            else None
        ),
        created_at=now,
        updated_at=now,
    )
    db.add(row)
    await db.commit()
    await db.refresh(row)
    return _serialize_acme_account(row, 0)


async def update_acme_account(
    db: AsyncSession, account_id: int, body: AcmeAccountUpdate
) -> AcmeAccountOut:
    row = (
        await db.execute(select(AcmeAccount).where(AcmeAccount.id == account_id))
    ).scalar_one_or_none()
    if row is None:
        raise BizError(ErrorCode.ACME_ACCOUNT_NOT_FOUND)

    if body.name is not None:
        new_name = body.name.strip()
        if new_name != row.name:
            dup = (
                await db.execute(
                    select(AcmeAccount.id).where(
                        AcmeAccount.name == new_name, AcmeAccount.id != account_id
                    )
                )
            ).scalar_one_or_none()
            if dup is not None:
                raise BizError(ErrorCode.PARAM_INVALID, f"ACME 账户名称「{new_name}」已存在")
            row.name = new_name
    if body.email is not None:
        row.email = body.email.strip()
    if body.directory_url is not None:
        row.directory_url = _resolve_directory_url(row.ca_provider, body.directory_url)
    if body.eab_kid is not None:
        row.eab_kid = body.eab_kid.strip() or None
    if body.eab_hmac_key is not None and body.eab_hmac_key.strip():
        row.eab_hmac_encrypted = encrypt_secret(body.eab_hmac_key.strip())

    row.updated_at = utc_now_naive()
    await db.commit()
    await db.refresh(row)
    ref_count = (
        await db.execute(
            select(func.count(SslCertificate.id)).where(SslCertificate.acme_account_id == row.id)
        )
    ).scalar() or 0
    return _serialize_acme_account(row, int(ref_count))


async def delete_acme_account(db: AsyncSession, account_id: int) -> dict[str, Any]:
    row = (
        await db.execute(select(AcmeAccount).where(AcmeAccount.id == account_id))
    ).scalar_one_or_none()
    if row is None:
        raise BizError(ErrorCode.ACME_ACCOUNT_NOT_FOUND)
    ref_count = (
        await db.execute(
            select(func.count(SslCertificate.id)).where(SslCertificate.acme_account_id == row.id)
        )
    ).scalar() or 0
    if ref_count > 0:
        raise BizError(ErrorCode.ACME_ACCOUNT_IN_USE)
    await db.delete(row)
    await db.commit()
    return {"deleted_id": account_id}


# ---------------- 证书 CRUD / 上传 / 部署 / 签发 ----------------


async def _load_relation_maps(
    db: AsyncSession,
) -> tuple[dict[int, DnsAccount], dict[int, AcmeAccount]]:
    dns_rows = (await db.execute(select(DnsAccount))).scalars().all()
    acme_rows = (await db.execute(select(AcmeAccount))).scalars().all()
    return ({r.id: r for r in dns_rows}, {r.id: r for r in acme_rows})


async def list_certificates(db: AsyncSession) -> list[CertificateOut]:
    rows = (
        (await db.execute(select(SslCertificate).order_by(SslCertificate.id.desc())))
        .scalars()
        .all()
    )
    dns_map, acme_map = await _load_relation_maps(db)
    return [_serialize_cert(r, dns_map, acme_map) for r in rows]


async def create_certificate(db: AsyncSession, body: CertificateCreate) -> CertificateOut:
    domains = normalize_and_validate_domains(body.domains)
    dns_acc = (
        await db.execute(select(DnsAccount).where(DnsAccount.id == body.dns_account_id))
    ).scalar_one_or_none()
    if dns_acc is None:
        raise BizError(ErrorCode.DNS_ACCOUNT_NOT_FOUND)
    acme_acc = (
        await db.execute(select(AcmeAccount).where(AcmeAccount.id == body.acme_account_id))
    ).scalar_one_or_none()
    if acme_acc is None:
        raise BizError(ErrorCode.ACME_ACCOUNT_NOT_FOUND)

    primary = domains[0]
    subdir = validate_deploy_subdir(body.deploy_subdir, primary)
    now = utc_now_naive()
    row = SslCertificate(
        name=body.name.strip(),
        primary_domain=primary,
        domains_json=json.dumps(domains, ensure_ascii=False),
        source="acme",
        key_type=body.key_type,
        status="pending",
        dns_account_id=dns_acc.id,
        acme_account_id=acme_acc.id,
        auto_renew=body.auto_renew,
        renew_before_days=body.renew_before_days,
        auto_deploy=body.auto_deploy,
        deploy_subdir=subdir,
        trigger_reload=body.trigger_reload,
        created_at=now,
        updated_at=now,
    )
    db.add(row)
    await db.commit()
    await db.refresh(row)

    if body.issue_immediately:
        return await issue_certificate(row.id, CertificateIssueRequest())

    return _serialize_cert(row, {dns_acc.id: dns_acc}, {acme_acc.id: acme_acc})


async def upload_certificate(db: AsyncSession, body: CertificateUpload) -> CertificateOut:
    try:
        info_raw = await asyncio.to_thread(
            accel.cert_validate_pair_json, body.fullchain_pem, body.privkey_pem
        )
        info: dict[str, Any] = json.loads(info_raw)
    except ValueError as exc:
        raise BizError(ErrorCode.CERT_INVALID_PEM, str(exc)) from exc

    domains = info.get("domains") or []
    primary = str(domains[0] if domains else info.get("subject_cn") or "manual.local")
    subdir = validate_deploy_subdir(body.deploy_subdir, primary)
    issuer = str(info.get("issuer_org") or info.get("issuer_cn") or "")
    not_before = _parse_iso_to_naive_utc(info.get("not_before"))
    not_after = _parse_iso_to_naive_utc(info.get("not_after"))
    now = utc_now_naive()
    status = "expired" if (not_after and not_after <= now) else "active"

    row = SslCertificate(
        name=body.name.strip(),
        primary_domain=primary,
        domains_json=json.dumps(domains or [primary], ensure_ascii=False),
        source="manual",
        key_type=str(info.get("key_algorithm") or "manual")[:16],
        status=status,
        auto_renew=False,
        renew_before_days=30,
        auto_deploy=body.auto_deploy,
        deploy_subdir=subdir,
        trigger_reload=body.trigger_reload,
        issuer=issuer[:255] or None,
        serial_number=str(info.get("serial_hex") or "")[:128] or None,
        fingerprint_sha256=str(info.get("fingerprint_sha256") or "")[:128] or None,
        not_before=not_before,
        not_after=not_after,
        fullchain_pem=body.fullchain_pem.strip() + "\n",
        privkey_encrypted=encrypt_secret(body.privkey_pem.strip() + "\n"),
        last_issued_at=now,
        last_log=f"[{to_iso8601(now)}] 手动上传证书成功（{len(domains)} 个域名）",
        created_at=now,
        updated_at=now,
    )
    db.add(row)
    await db.commit()
    await db.refresh(row)

    if body.auto_deploy:
        await _deploy_row(db, row)

    dns_map, acme_map = await _load_relation_maps(db)
    return _serialize_cert(row, dns_map, acme_map)


async def update_certificate(
    db: AsyncSession, cert_id: int, body: CertificateUpdate
) -> CertificateOut:
    row = (
        await db.execute(select(SslCertificate).where(SslCertificate.id == cert_id))
    ).scalar_one_or_none()
    if row is None:
        raise BizError(ErrorCode.CERT_NOT_FOUND)

    prev_source = row.source

    if body.name is not None:
        row.name = body.name.strip()
    if body.domains is not None:
        domains = normalize_and_validate_domains(body.domains)
        row.primary_domain = domains[0]
        row.domains_json = json.dumps(domains, ensure_ascii=False)
    if body.key_type is not None:
        row.key_type = body.key_type
    if body.dns_account_id is not None:
        dns_acc = (
            await db.execute(select(DnsAccount.id).where(DnsAccount.id == body.dns_account_id))
        ).scalar_one_or_none()
        if dns_acc is None:
            raise BizError(ErrorCode.DNS_ACCOUNT_NOT_FOUND)
        row.dns_account_id = body.dns_account_id
    if body.acme_account_id is not None:
        acme_acc = (
            await db.execute(select(AcmeAccount.id).where(AcmeAccount.id == body.acme_account_id))
        ).scalar_one_or_none()
        if acme_acc is None:
            raise BizError(ErrorCode.ACME_ACCOUNT_NOT_FOUND)
        row.acme_account_id = body.acme_account_id
    if body.auto_renew is not None:
        row.auto_renew = body.auto_renew
    if body.renew_before_days is not None:
        row.renew_before_days = body.renew_before_days
    if body.auto_deploy is not None:
        row.auto_deploy = body.auto_deploy
    if body.deploy_subdir is not None:
        row.deploy_subdir = validate_deploy_subdir(body.deploy_subdir, row.primary_domain)
    if body.trigger_reload is not None:
        row.trigger_reload = body.trigger_reload

    now = utc_now_naive()
    if body.source == "acme":
        if not row.dns_account_id or not row.acme_account_id:
            raise BizError(
                ErrorCode.PARAM_INVALID,
                "转为 ACME 自动续签前，请先关联 DNS 账户与 ACME 账户",
            )
        norm_domains = normalize_and_validate_domains(json.loads(row.domains_json))
        row.primary_domain = norm_domains[0]
        row.domains_json = json.dumps(norm_domains, ensure_ascii=False)
        if row.key_type not in {"ec256", "ec384"}:
            row.key_type = "ec256"
        row.source = "acme"
        if prev_source != "acme":
            if body.auto_renew is None:
                row.auto_renew = True
            row.last_log = _append_log(
                row.last_log,
                f"[{to_iso8601(now)}] 已从手动上传转为 ACME 自动托管（到期前 {row.renew_before_days} 天自动续签）",
            )
    elif body.source == "manual":
        row.source = "manual"
        row.auto_renew = False

    row.updated_at = now
    await db.commit()
    await db.refresh(row)
    dns_map, acme_map = await _load_relation_maps(db)
    return _serialize_cert(row, dns_map, acme_map)


async def delete_certificate(db: AsyncSession, cert_id: int) -> dict[str, Any]:
    row = (
        await db.execute(select(SslCertificate).where(SslCertificate.id == cert_id))
    ).scalar_one_or_none()
    if row is None:
        raise BizError(ErrorCode.CERT_NOT_FOUND)
    await db.delete(row)
    await db.commit()
    return {"deleted_id": cert_id}


def _run_reload_cmd_sync(cmd_str: str) -> tuple[bool, str]:
    try:
        args = shlex.split(cmd_str)
        if not args:
            return True, ""
        proc = subprocess.run(
            args,
            capture_output=True,
            text=True,
            timeout=15,
            shell=False,
            check=False,
        )
        out = ((proc.stdout or "") + "\n" + (proc.stderr or "")).strip()
        if proc.returncode == 0:
            return True, f"重载命令执行成功 ({cmd_str})" + (f": {out}" if out else "")
        return False, f"重载命令退出码 {proc.returncode} ({cmd_str}): {out}"
    except Exception as exc:
        return False, f"重载命令执行失败 ({cmd_str}): {exc}"


async def _deploy_row(db: AsyncSession, row: SslCertificate) -> tuple[Path, str]:
    if not row.fullchain_pem or not row.privkey_encrypted:
        raise BizError(ErrorCode.CERT_DEPLOY_FAILED, "当前记录尚无可用证书内容，请先签发或上传")
    privkey_pem = decrypt_secret(row.privkey_encrypted, label="证书私钥")
    target_dir = _cert_deploy_dir(row.deploy_subdir)

    try:
        await asyncio.to_thread(
            _write_atomic,
            target_dir / "fullchain.pem",
            row.fullchain_pem.encode("utf-8"),
            0o644,
        )
        await asyncio.to_thread(
            _write_atomic,
            target_dir / "privkey.pem",
            privkey_pem.encode("utf-8"),
            0o600,
        )
    except OSError as exc:
        raise BizError(ErrorCode.CERT_DEPLOY_FAILED, f"证书写入磁盘失败: {exc}") from exc

    now = utc_now_naive()
    msg = f"[{to_iso8601(now)}] 证书已原子落盘至 {target_dir}"
    reload_cmd = settings.CERT_RELOAD_CMD.strip()
    if row.trigger_reload and reload_cmd:
        ok_reload, reload_msg = await asyncio.to_thread(_run_reload_cmd_sync, reload_cmd)
        msg = f"{msg}\n[{to_iso8601(now)}] {reload_msg}"
        if not ok_reload:
            row.last_log = _append_log(row.last_log, msg)
            row.last_error = reload_msg
            row.updated_at = now
            await db.commit()
            raise BizError(ErrorCode.CERT_DEPLOY_FAILED, reload_msg)

    row.last_deployed_at = now
    row.last_log = _append_log(row.last_log, msg)
    row.updated_at = now
    await db.commit()
    return target_dir, msg


async def deploy_certificate(db: AsyncSession, cert_id: int) -> dict[str, Any]:
    row = (
        await db.execute(select(SslCertificate).where(SslCertificate.id == cert_id))
    ).scalar_one_or_none()
    if row is None:
        raise BizError(ErrorCode.CERT_NOT_FOUND)
    target_dir, msg = await _deploy_row(db, row)
    dns_map, acme_map = await _load_relation_maps(db)
    return {
        "deploy_path": str(target_dir),
        "message": msg,
        "certificate": _serialize_cert(row, dns_map, acme_map).model_dump(),
    }


async def issue_certificate(
    cert_id: int,
    options: CertificateIssueRequest | None = None,
    *,
    trigger: str = "manual",
) -> CertificateOut:
    req_opts = options or CertificateIssueRequest()
    lock_name = f"qingci_ssl_cert_{cert_id}"

    async with engine.connect() as lock_conn:
        got_lock = (
            await lock_conn.execute(
                text("SELECT GET_LOCK(:name, 0)"),
                {"name": lock_name},
            )
        ).scalar()
        if got_lock != 1:
            raise BizError(ErrorCode.CERT_BUSY)

        try:
            async with SessionLocal() as db:
                row = (
                    await db.execute(select(SslCertificate).where(SslCertificate.id == cert_id))
                ).scalar_one_or_none()
                if row is None:
                    raise BizError(ErrorCode.CERT_NOT_FOUND)
                if row.source != "acme":
                    raise BizError(ErrorCode.PARAM_INVALID, "手动上传的证书不支持 ACME 签发或续签")
                if not row.dns_account_id or not row.acme_account_id:
                    raise BizError(ErrorCode.PARAM_INVALID, "请先为该证书关联 DNS 账户与 ACME 账户")

                dns_acc = (
                    await db.execute(select(DnsAccount).where(DnsAccount.id == row.dns_account_id))
                ).scalar_one_or_none()
                acme_acc = (
                    await db.execute(
                        select(AcmeAccount).where(AcmeAccount.id == row.acme_account_id)
                    )
                ).scalar_one_or_none()
                if dns_acc is None:
                    raise BizError(ErrorCode.DNS_ACCOUNT_NOT_FOUND)
                if acme_acc is None:
                    raise BizError(ErrorCode.ACME_ACCOUNT_NOT_FOUND)

                domains = json.loads(row.domains_json)
                dns_creds_json = decrypt_secret(dns_acc.credentials_encrypted, label="DNS 账户凭据")
                acme_key_pem = (
                    decrypt_secret(acme_acc.account_key_encrypted, label="ACME 账户私钥")
                    if acme_acc.account_key_encrypted
                    else None
                )
                eab_hmac_key = (
                    decrypt_secret(acme_acc.eab_hmac_encrypted, label="EAB HMAC Key")
                    if acme_acc.eab_hmac_encrypted
                    else None
                )

                row.status = "issuing"
                row.updated_at = utc_now_naive()
                await db.commit()

                payload = {
                    "directory_url": acme_acc.directory_url,
                    "email": acme_acc.email,
                    "account_key_pem": acme_key_pem,
                    "eab_kid": acme_acc.eab_kid,
                    "eab_hmac_key": eab_hmac_key,
                    "domains": domains,
                    "key_type": row.key_type if row.key_type in {"ec256", "ec384"} else "ec256",
                    "dns_provider": dns_acc.provider,
                    "dns_credentials_json": dns_creds_json,
                    "propagation_wait_secs": req_opts.propagation_wait_secs,
                    "propagation_check_doh": req_opts.propagation_check_doh,
                }

                logger.info(
                    "开始 ACME 证书签发 | cert_id={} domain={} trigger={}",
                    cert_id,
                    row.primary_domain,
                    trigger,
                )
                raw_res = await asyncio.to_thread(
                    accel.acme_issue_certificate_json, json.dumps(payload, ensure_ascii=False)
                )
                result: dict[str, Any] = json.loads(raw_res)
                logs_text = "\n".join(str(line) for line in result.get("logs", []))
                now = utc_now_naive()

                if not result.get("ok"):
                    err_msg = str(result.get("error") or "ACME 签发失败")
                    # 若已有未过期证书则保留原有效状态，否则标记 failed
                    row.status = (
                        "active"
                        if (row.not_after is not None and row.not_after > now)
                        else "failed"
                    )
                    row.last_error = err_msg[:2000]
                    row.last_log = _append_log(
                        f"=== 签发失败 ({trigger} @ {to_iso8601(now)}) ===", logs_text
                    )
                    row.updated_at = now
                    await db.commit()
                    raise BizError(ErrorCode.CERT_ISSUE_FAILED, err_msg)

                if result.get("account_key_pem") and not acme_acc.account_key_encrypted:
                    acme_acc.account_key_encrypted = encrypt_secret(str(result["account_key_pem"]))
                if result.get("account_url"):
                    acme_acc.account_url = str(result["account_url"])[:500]
                acme_acc.updated_at = now

                cert_info = result.get("cert_info") or {}
                row.fullchain_pem = str(result["fullchain_pem"])
                row.privkey_encrypted = encrypt_secret(str(result["privkey_pem"]))
                row.issuer = (
                    str(cert_info.get("issuer_org") or cert_info.get("issuer_cn") or "")[:255]
                    or None
                )
                row.serial_number = str(cert_info.get("serial_hex") or "")[:128] or None
                row.fingerprint_sha256 = (
                    str(cert_info.get("fingerprint_sha256") or "")[:128] or None
                )
                row.not_before = _parse_iso_to_naive_utc(cert_info.get("not_before"))
                row.not_after = _parse_iso_to_naive_utc(cert_info.get("not_after"))
                row.status = "active"
                row.last_issued_at = now
                row.last_error = None
                row.last_log = _append_log(
                    f"=== 签发成功 ({trigger} @ {to_iso8601(now)}) ===", logs_text
                )
                row.updated_at = now
                await db.commit()

                if row.auto_deploy:
                    try:
                        await _deploy_row(db, row)
                    except BizError as deploy_exc:
                        logger.warning(
                            "证书签发成功但自动落盘/重载失败 | cert_id={} err={}",
                            cert_id,
                            deploy_exc.message,
                        )

                await db.refresh(row)
                return _serialize_cert(row, {dns_acc.id: dns_acc}, {acme_acc.id: acme_acc})
        finally:
            await lock_conn.execute(text("SELECT RELEASE_LOCK(:name)"), {"name": lock_name})


async def get_certificate_download(db: AsyncSession, cert_id: int, part: str) -> tuple[str, bytes]:
    row = (
        await db.execute(select(SslCertificate).where(SslCertificate.id == cert_id))
    ).scalar_one_or_none()
    if row is None:
        raise BizError(ErrorCode.CERT_NOT_FOUND)
    if not row.fullchain_pem or not row.privkey_encrypted:
        raise BizError(ErrorCode.CERT_NOT_FOUND, "当前记录尚无可用证书文件")

    safe_prefix = row.deploy_subdir
    if part == "fullchain":
        return f"{safe_prefix}-fullchain.pem", row.fullchain_pem.encode("utf-8")
    if part == "privkey":
        key_pem = decrypt_secret(row.privkey_encrypted, label="证书私钥")
        return f"{safe_prefix}-privkey.pem", key_pem.encode("utf-8")
    raise BizError(ErrorCode.PARAM_INVALID, "part 仅支持 fullchain 或 privkey")


async def get_nginx_snippet(db: AsyncSession, cert_id: int) -> dict[str, Any]:
    row = (
        await db.execute(select(SslCertificate).where(SslCertificate.id == cert_id))
    ).scalar_one_or_none()
    if row is None:
        raise BizError(ErrorCode.CERT_NOT_FOUND)

    domains = json.loads(row.domains_json)
    server_name = " ".join(domains)
    cert_path_container = f"/etc/nginx/certs/{row.deploy_subdir}/fullchain.pem"
    key_path_container = f"/etc/nginx/certs/{row.deploy_subdir}/privkey.pem"
    snippet = f"""server {{
    listen 443 ssl;
    listen [::]:443 ssl;
    http2 on;
    server_name {server_name};

    ssl_certificate     {cert_path_container};
    ssl_certificate_key {key_path_container};
    ssl_protocols       TLSv1.2 TLSv1.3;
    ssl_ciphers         HIGH:!aNULL:!MD5;
    ssl_session_cache   shared:SSL:10m;
    ssl_session_timeout 10m;

    # 反代或静态资源配置（复用 qingci-web 默认站点规则）
}}"""
    return {
        "subdir": row.deploy_subdir,
        "host_deploy_path": str(_cert_deploy_dir(row.deploy_subdir)),
        "nginx_cert_path": cert_path_container,
        "nginx_key_path": key_path_container,
        "snippet": snippet,
    }


# ---------------- 灾备恢复自动落盘 & All-in-One HTTPS / Nginx 热配置 ----------------


_RUNTIME_DOMAIN_RE = re.compile(r"^[a-zA-Z0-9._:-]{1,255}$")
_PROXY_DOMAIN_RE = re.compile(r"^[a-zA-Z0-9]([a-zA-Z0-9.-]{0,251}[a-zA-Z0-9])?$")
_NGINX_FORBIDDEN_CHARS_RE = re.compile(r"[\s;\"'{}|\\`$]")
NGINX_ADV_KV_KEY = "nginx_advanced_config"


def _runtime_override_file() -> Path:
    return settings.cert_path / ".runtime.env"


def _ip_blacklist_file() -> Path:
    return settings.cert_path / ".ip-blacklist.txt"


def _proxy_rules_file() -> Path:
    return settings.cert_path / ".proxy-rules.tsv"


def _read_runtime_override() -> dict[str, str]:
    path = _runtime_override_file()
    if not path.is_file():
        return {}
    result: dict[str, str] = {}
    try:
        for raw in path.read_text(encoding="utf-8").splitlines():
            line = raw.strip()
            if not line or line.startswith("#") or "=" not in line:
                continue
            k, v = line.split("=", 1)
            result[k.strip()] = v.strip().strip('"').strip("'")
    except OSError:
        return {}
    return result


def _check_new_ban(target: str, client_ip: str) -> None:
    import ipaddress

    try:
        own = ipaddress.ip_address(client_ip)
    except ValueError:
        own = None
    net = ipaddress.ip_network(target)
    if not net.prefixlen or (own and own in net):
        raise BizError(ErrorCode.PARAM_INVALID, "不能封禁全部地址或当前访问来源")


def _validate_ip_blacklist(entries: list[str]) -> list[str]:
    import ipaddress

    cleaned: list[str] = []
    seen: set[str] = set()
    for raw in entries:
        item = raw.strip()
        if not item:
            continue
        try:
            if "%" in item:
                raise ValueError
            net = ipaddress.ip_network(item, strict=False)
        except ValueError as exc:
            raise BizError(
                ErrorCode.PARAM_INVALID,
                f"IP 黑名单格式无效：{item}（仅支持 IPv4/IPv6 或 CIDR，如 1.2.3.4 或 10.0.0.0/8）",
            ) from exc
        norm = (
            str(net.network_address)
            if (net.version == 4 and net.prefixlen == 32)
            or (net.version == 6 and net.prefixlen == 128)
            else str(net)
        )
        if norm not in seen:
            seen.add(norm)
            cleaned.append(norm)
    return cleaned


def _validate_proxy_domain(domain: str) -> str:
    cleaned = domain.strip().lower()
    if not _PROXY_DOMAIN_RE.match(cleaned) or ".." in cleaned:
        raise BizError(
            ErrorCode.PARAM_INVALID,
            f"反向代理域名格式无效：{domain}（仅允许字母、数字、点与短横线）",
        )
    return cleaned


def _validate_proxy_upstream(upstream_url: str) -> str:
    from urllib.parse import urlparse

    cleaned = upstream_url.strip().rstrip("/")
    if not cleaned or _NGINX_FORBIDDEN_CHARS_RE.search(cleaned):
        raise BizError(ErrorCode.PARAM_INVALID, "上游地址包含非法字符或空白")
    parsed = urlparse(cleaned)
    if parsed.scheme not in {"http", "https"} or not parsed.netloc:
        raise BizError(
            ErrorCode.PARAM_INVALID,
            "上游地址必须为有效的 http:// 或 https:// URL（如 http://127.0.0.1:8080）",
        )
    return cleaned


async def _sync_nginx_runtime_artifacts(
    db: AsyncSession,
    *,
    site_domain: str,
    force_https: bool,
    block_ip_direct: bool,
    enable_hsts: bool,
    client_max_body_mb: int,
    ip_blacklist: list[str],
) -> None:
    from app.modules.ops.models import OpsProxyRule

    env_content = (
        f"SITE_DOMAIN={site_domain}\n"
        f"FORCE_HTTPS={'true' if force_https else 'false'}\n"
        f"BLOCK_IP_DIRECT={'true' if block_ip_direct else 'false'}\n"
        f"ENABLE_HSTS={'true' if enable_hsts else 'false'}\n"
        f"CLIENT_MAX_BODY_MB={int(client_max_body_mb)}\n"
    ).encode()
    bl_content = ("\n".join(ip_blacklist) + ("\n" if ip_blacklist else "")).encode()

    rules = (
        (
            await db.execute(
                select(OpsProxyRule)
                .where(OpsProxyRule.enabled.is_(True))
                .order_by(OpsProxyRule.id.asc())
            )
        )
        .scalars()
        .all()
    )
    proxy_lines = [
        (
            f"{r.domain}|{r.upstream_url}|{1 if r.websocket else 0}|"
            f"{int(r.client_max_body_mb)}|{1 if r.require_auth else 0}"
        )
        for r in rules
    ]
    proxy_content = ("\n".join(proxy_lines) + ("\n" if proxy_lines else "")).encode()

    try:
        await asyncio.to_thread(_write_atomic, _runtime_override_file(), env_content, 0o644)
        await asyncio.to_thread(_write_atomic, _ip_blacklist_file(), bl_content, 0o644)
        await asyncio.to_thread(_write_atomic, _proxy_rules_file(), proxy_content, 0o644)
    except OSError as exc:
        raise BizError(ErrorCode.CERT_DEPLOY_FAILED, f"写入 Nginx 运行时配置失败：{exc}") from exc


async def _load_nginx_advanced(db: AsyncSession) -> dict[str, Any]:
    from app.modules.ops.service import get_kv_state

    adv = await get_kv_state(db, NGINX_ADV_KV_KEY)
    overrides = _read_runtime_override()
    if adv is None:
        return {
            "block_ip_direct": overrides.get("BLOCK_IP_DIRECT", "false").lower() == "true",
            "enable_hsts": overrides.get("ENABLE_HSTS", "false").lower() == "true",
            "client_max_body_mb": int(overrides.get("CLIENT_MAX_BODY_MB") or 20),
            "ip_blacklist": [],
        }
    return {
        "block_ip_direct": bool(adv.get("block_ip_direct", False)),
        "enable_hsts": bool(adv.get("enable_hsts", False)),
        "client_max_body_mb": int(adv.get("client_max_body_mb") or 20),
        "ip_blacklist": list(adv.get("ip_blacklist") or []),
        "ip_notes": adv.get("ip_notes") or {},
    }


async def get_runtime_tls_config(db: AsyncSession) -> dict[str, Any]:
    """读取当前站点域名、HTTPS 强制跳转、Nginx 高级控制与 Passkey 状态。"""
    overrides = _read_runtime_override()
    adv = await _load_nginx_advanced(db)
    site_domain = overrides.get("SITE_DOMAIN") or settings.SITE_DOMAIN
    force_raw = overrides.get("FORCE_HTTPS")
    if force_raw is not None:
        force_https = force_raw.lower() == "true"
    else:
        force_https = bool(settings.FORCE_HTTPS)

    rows = (await db.execute(select(SslCertificate))).scalars().all()
    now = utc_now_naive()
    active_certs = sum(
        1
        for r in rows
        if r.fullchain_pem and r.privkey_encrypted and (r.not_after is None or r.not_after > now)
    )

    rp_origin = settings.RP_ORIGIN
    rp_origin_mismatch = bool((force_https or active_certs > 0) and rp_origin.startswith("http://"))
    return {
        "site_domain": site_domain,
        "force_https": force_https,
        "block_ip_direct": adv["block_ip_direct"],
        "enable_hsts": adv["enable_hsts"],
        "client_max_body_mb": adv["client_max_body_mb"],
        "ip_blacklist": adv["ip_blacklist"],
        "active_certs_count": active_certs,
        "reload_hook_configured": bool(settings.CERT_RELOAD_CMD.strip()),
        "rp_origin": rp_origin,
        "rp_origin_mismatch": rp_origin_mismatch,
        "rp_origin_dynamic_active": bool(
            settings.FORCE_HTTPS or _runtime_override_file().is_file()
        ),
        "expected_https_origin": settings.rp_https_origin,
        "override_path": str(_runtime_override_file()),
    }


async def update_runtime_tls_config(
    db: AsyncSession,
    *,
    site_domain: str,
    force_https: bool,
    block_ip_direct: bool = False,
    enable_hsts: bool = False,
    client_max_body_mb: int = 20,
    ip_blacklist: list[str] | None = None,
    actor: str = "",
    ip: str = "",
) -> dict[str, Any]:
    cleaned_domain = site_domain.strip()
    if not _RUNTIME_DOMAIN_RE.match(cleaned_domain):
        raise BizError(
            ErrorCode.PARAM_INVALID, "站点域名格式无效，仅允许字母、数字、点、短横线与端口"
        )

    if force_https:
        rows = (await db.execute(select(SslCertificate))).scalars().all()
        now = utc_now_naive()
        has_valid = any(
            r.fullchain_pem and r.privkey_encrypted and (r.not_after is None or r.not_after > now)
            for r in rows
        )
        if not has_valid:
            raise BizError(
                ErrorCode.PARAM_INVALID,
                "当前尚无有效 SSL 证书，请先签发或上传证书后再开启强制 HTTPS 跳转",
            )

    prev_adv = await _load_nginx_advanced(db)
    validated_blacklist = (
        _validate_ip_blacklist(ip_blacklist)
        if ip_blacklist is not None
        else list(prev_adv["ip_blacklist"])
    )
    for item in set(validated_blacklist) - set(prev_adv["ip_blacklist"]):
        _check_new_ban(item, ip)
    clamped_mb = max(1, min(1024, int(client_max_body_mb)))

    from app.modules.ops.service import record_audit, set_kv_state

    await set_kv_state(
        db,
        NGINX_ADV_KV_KEY,
        {
            "block_ip_direct": bool(block_ip_direct),
            "enable_hsts": bool(enable_hsts),
            "client_max_body_mb": clamped_mb,
            "ip_blacklist": validated_blacklist,
            "ip_notes": {
                key: value
                for key, value in prev_adv.get("ip_notes", {}).items()
                if key in validated_blacklist
            },
        },
    )
    await _sync_nginx_runtime_artifacts(
        db,
        site_domain=cleaned_domain,
        force_https=force_https,
        block_ip_direct=bool(block_ip_direct),
        enable_hsts=bool(enable_hsts),
        client_max_body_mb=clamped_mb,
        ip_blacklist=validated_blacklist,
    )

    reload_msg = "未配置 Nginx 重载命令，配置已落盘"
    reload_cmd = settings.CERT_RELOAD_CMD.strip()
    if reload_cmd:
        ok_reload, reload_msg = await asyncio.to_thread(_run_reload_cmd_sync, reload_cmd)
        if not ok_reload:
            raise BizError(ErrorCode.CERT_DEPLOY_FAILED, reload_msg)

    await record_audit(
        "ssl",
        "runtime_tls_update",
        actor=actor,
        ip_address=ip,
        target=cleaned_domain,
        detail=(
            f"force_https={force_https}, block_ip={block_ip_direct}, "
            f"hsts={enable_hsts}, max_body={clamped_mb}m, "
            f"blacklist={len(validated_blacklist)}; {reload_msg}"
        ),
    )

    cfg = await get_runtime_tls_config(db)
    cfg["reload_message"] = reload_msg
    return cfg


async def ban_ip_address(
    db: AsyncSession,
    ip_str: str,
    *,
    actor: str = "",
    client_ip: str = "",
    reason: str = "",
    remove: bool = False,
) -> dict[str, Any]:
    """仅修改黑名单文件，避免将无关的站点配置覆盖掉。"""
    from sqlalchemy.dialects.mysql import insert

    from app.modules.ops.models import OpsKvState
    from app.modules.ops.service import record_audit

    normalized = _validate_ip_blacklist([ip_str])
    if not normalized:
        raise BizError(ErrorCode.PARAM_INVALID, "请提供有效的 IP 地址或 CIDR")
    target = normalized[0]
    if not remove:
        _check_new_ban(target, client_ip)
    initial = await _load_nginx_advanced(db)
    stmt = insert(OpsKvState).values(
        key=NGINX_ADV_KV_KEY, value_json=json.dumps(initial), updated_at=utc_now_naive()
    )
    await db.execute(stmt.on_duplicate_key_update(key=stmt.inserted.key))
    row = (
        await db.scalars(
            select(OpsKvState)
            .where(OpsKvState.key == NGINX_ADV_KV_KEY)
            .with_for_update()
            .execution_options(populate_existing=True)
        )
    ).one()
    data = json.loads(row.value_json)
    entries = list(data.get("ip_blacklist", []))
    already = target in entries
    if remove and not already:
        raise BizError(ErrorCode.RESOURCE_NOT_FOUND, "该黑名单条目已不存在")
    if not remove and already:
        await db.rollback()
        return {
            "ip": target,
            "already_banned": True,
            "total_banned": len(entries),
            "reload_message": "",
        }
    notes = data.setdefault("ip_notes", {})
    if remove:
        entries.remove(target)
        notes.pop(target, None)
    else:
        entries.append(target)
        notes[target] = {
            "reason": reason.strip() or "管理员手动封禁",
            "at": to_iso8601(utc_now_naive()),
        }
    data["ip_blacklist"] = entries
    path = _ip_blacklist_file()
    path.parent.mkdir(parents=True, exist_ok=True)
    previous = path.read_bytes() if path.exists() else b""
    cmd = settings.CERT_RELOAD_CMD.strip()
    msg = "已更新文件，需手动重载外部网关"
    try:
        row.value_json = json.dumps(data, ensure_ascii=False)
        row.updated_at = utc_now_naive()
        await db.flush()
        await asyncio.to_thread(
            _write_atomic, path, "".join(f"{entry}\n" for entry in entries).encode(), 0o644
        )
        if cmd:
            success, msg = await asyncio.to_thread(_run_reload_cmd_sync, cmd)
            if not success:
                raise BizError(ErrorCode.CERT_DEPLOY_FAILED, msg)
        await db.commit()
    except Exception:
        await asyncio.to_thread(_write_atomic, path, previous, 0o644)
        if cmd:
            await asyncio.to_thread(_run_reload_cmd_sync, cmd)
        await db.rollback()
        raise
    await record_audit(
        "ops",
        "ip_unban" if remove else "ip_ban",
        actor=actor,
        ip_address=client_ip,
        target=target,
        detail=reason or ("手动解除黑名单" if remove else "手动加入黑名单"),
    )
    return {
        "ip": target,
        "already_banned": already,
        "total_banned": len(entries),
        "reload_message": msg,
    }


def _serialize_proxy_rule(row: Any) -> dict[str, Any]:
    return {
        "id": row.id,
        "name": row.name,
        "domain": row.domain,
        "upstream_url": row.upstream_url,
        "enabled": bool(row.enabled),
        "websocket": bool(row.websocket),
        "client_max_body_mb": int(row.client_max_body_mb),
        "require_auth": bool(getattr(row, "require_auth", False)),
        "health_check_path": str(getattr(row, "health_check_path", "") or ""),
        "health_status": str(getattr(row, "health_status", "unknown") or "unknown"),
        "health_latency_ms": getattr(row, "health_latency_ms", None),
        "last_checked_at": _format_dt(getattr(row, "last_checked_at", None)),
        "remark": row.remark,
        "created_at": _format_dt(row.created_at) or "",
        "updated_at": _format_dt(row.updated_at) or "",
    }


async def _resync_proxy_and_reload(db: AsyncSession) -> str:
    current = await get_runtime_tls_config(db)
    await _sync_nginx_runtime_artifacts(
        db,
        site_domain=str(current["site_domain"]),
        force_https=bool(current["force_https"]),
        block_ip_direct=bool(current["block_ip_direct"]),
        enable_hsts=bool(current["enable_hsts"]),
        client_max_body_mb=int(current["client_max_body_mb"]),
        ip_blacklist=list(current["ip_blacklist"]),
    )
    reload_cmd = settings.CERT_RELOAD_CMD.strip()
    if not reload_cmd:
        return "规则已保存（未配置 Nginx 重载命令）"
    ok_reload, reload_msg = await asyncio.to_thread(_run_reload_cmd_sync, reload_cmd)
    if not ok_reload:
        raise BizError(ErrorCode.CERT_DEPLOY_FAILED, reload_msg)
    return reload_msg


async def list_proxy_rules(db: AsyncSession) -> list[dict[str, Any]]:
    from app.modules.ops.models import OpsProxyRule

    rows = (await db.execute(select(OpsProxyRule).order_by(OpsProxyRule.id.asc()))).scalars().all()
    return [_serialize_proxy_rule(r) for r in rows]


async def create_proxy_rule(
    db: AsyncSession,
    *,
    name: str,
    domain: str,
    upstream_url: str,
    enabled: bool = True,
    websocket: bool = True,
    client_max_body_mb: int = 50,
    require_auth: bool = False,
    health_check_path: str = "",
    remark: str = "",
    actor: str = "",
    ip: str = "",
) -> dict[str, Any]:
    from app.modules.ops.models import OpsProxyRule
    from app.modules.ops.service import record_audit

    clean_domain = _validate_proxy_domain(domain)
    clean_upstream = _validate_proxy_upstream(upstream_url)
    dup = (
        await db.execute(select(OpsProxyRule.id).where(OpsProxyRule.domain == clean_domain))
    ).scalar_one_or_none()
    if dup is not None:
        raise BizError(ErrorCode.PARAM_INVALID, f"域名 {clean_domain} 已存在反代规则")

    clean_hc = health_check_path.strip()[:120]
    if clean_hc and not clean_hc.startswith("/"):
        clean_hc = f"/{clean_hc}"

    now = utc_now_naive()
    row = OpsProxyRule(
        name=name.strip(),
        domain=clean_domain,
        upstream_url=clean_upstream,
        enabled=bool(enabled),
        websocket=bool(websocket),
        client_max_body_mb=max(1, min(2048, int(client_max_body_mb))),
        require_auth=bool(require_auth),
        health_check_path=clean_hc,
        remark=remark.strip()[:255],
        created_at=now,
        updated_at=now,
    )
    db.add(row)
    await db.commit()
    await db.refresh(row)

    reload_msg = await _resync_proxy_and_reload(db)
    await record_audit(
        "ssl",
        "proxy_rule_create",
        actor=actor,
        ip_address=ip,
        target=clean_domain,
        detail=f"upstream={clean_upstream}, enabled={enabled}; {reload_msg}",
    )
    out = _serialize_proxy_rule(row)
    out["reload_message"] = reload_msg
    return out


async def update_proxy_rule(
    db: AsyncSession,
    rule_id: int,
    *,
    name: str | None = None,
    domain: str | None = None,
    upstream_url: str | None = None,
    enabled: bool | None = None,
    websocket: bool | None = None,
    client_max_body_mb: int | None = None,
    require_auth: bool | None = None,
    health_check_path: str | None = None,
    remark: str | None = None,
    actor: str = "",
    ip: str = "",
) -> dict[str, Any]:
    from app.modules.ops.models import OpsProxyRule
    from app.modules.ops.service import record_audit

    row = await db.get(OpsProxyRule, rule_id)
    if row is None:
        raise BizError(ErrorCode.RESOURCE_NOT_FOUND, "反向代理规则不存在")

    if name is not None:
        row.name = name.strip()
    if domain is not None:
        clean_domain = _validate_proxy_domain(domain)
        if clean_domain != row.domain:
            dup = (
                await db.execute(
                    select(OpsProxyRule.id).where(
                        OpsProxyRule.domain == clean_domain, OpsProxyRule.id != rule_id
                    )
                )
            ).scalar_one_or_none()
            if dup is not None:
                raise BizError(ErrorCode.PARAM_INVALID, f"域名 {clean_domain} 已被其他规则占用")
            row.domain = clean_domain
    if upstream_url is not None:
        row.upstream_url = _validate_proxy_upstream(upstream_url)
    if enabled is not None:
        row.enabled = bool(enabled)
    if websocket is not None:
        row.websocket = bool(websocket)
    if client_max_body_mb is not None:
        row.client_max_body_mb = max(1, min(2048, int(client_max_body_mb)))
    if require_auth is not None:
        row.require_auth = bool(require_auth)
    if health_check_path is not None:
        clean_hc = health_check_path.strip()[:120]
        if clean_hc and not clean_hc.startswith("/"):
            clean_hc = f"/{clean_hc}"
        row.health_check_path = clean_hc
    if remark is not None:
        row.remark = remark.strip()[:255]

    row.updated_at = utc_now_naive()
    await db.commit()
    await db.refresh(row)

    reload_msg = await _resync_proxy_and_reload(db)
    await record_audit(
        "ssl",
        "proxy_rule_update",
        actor=actor,
        ip_address=ip,
        target=row.domain,
        detail=f"upstream={row.upstream_url}, enabled={row.enabled}; {reload_msg}",
    )
    out = _serialize_proxy_rule(row)
    out["reload_message"] = reload_msg
    return out


async def delete_proxy_rule(
    db: AsyncSession,
    rule_id: int,
    *,
    actor: str = "",
    ip: str = "",
) -> dict[str, Any]:
    from app.modules.ops.models import OpsProxyRule
    from app.modules.ops.service import record_audit

    row = await db.get(OpsProxyRule, rule_id)
    if row is None:
        raise BizError(ErrorCode.RESOURCE_NOT_FOUND, "反向代理规则不存在")
    domain = row.domain
    await db.delete(row)
    await db.commit()

    reload_msg = await _resync_proxy_and_reload(db)
    await record_audit(
        "ssl",
        "proxy_rule_delete",
        level="warning",
        actor=actor,
        ip_address=ip,
        target=domain,
        detail=f"删除反代规则; {reload_msg}",
    )
    return {"deleted_id": rule_id, "domain": domain, "reload_message": reload_msg}


async def sync_active_certs_to_disk(db: AsyncSession) -> dict[str, Any]:
    """将数据库中所有有效 SSL 证书重新原子落盘至 CERT_DIR，并在最后触发一次重载钩子。

    用于 WebDAV 灾备恢复到新服务器后自动恢复 HTTPS 证书文件。
    """
    rows = (await db.execute(select(SslCertificate))).scalars().all()
    synced = 0
    failed = 0
    now = utc_now_naive()

    for row in rows:
        if not row.fullchain_pem or not row.privkey_encrypted:
            continue
        if row.not_after is not None and row.not_after <= now:
            continue
        try:
            privkey_pem = decrypt_secret(row.privkey_encrypted, label="证书私钥")
            target_dir = _cert_deploy_dir(row.deploy_subdir)
            await asyncio.to_thread(
                _write_atomic,
                target_dir / "fullchain.pem",
                row.fullchain_pem.encode("utf-8"),
                0o644,
            )
            await asyncio.to_thread(
                _write_atomic,
                target_dir / "privkey.pem",
                privkey_pem.encode("utf-8"),
                0o600,
            )
            row.last_deployed_at = now
            synced += 1
        except Exception as exc:
            failed += 1
            logger.warning("恢复后证书落盘失败 | cert_id={} err={}", row.id, exc)

    if synced:
        await db.commit()
        reload_cmd = settings.CERT_RELOAD_CMD.strip()
        if reload_cmd:
            ok_reload, reload_msg = await asyncio.to_thread(_run_reload_cmd_sync, reload_cmd)
            if not ok_reload:
                logger.warning("恢复证书落盘后重载钩子失败：{}", reload_msg)

    return {"synced": synced, "failed": failed}
