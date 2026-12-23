"""域名 SSL 证书、DNS 账户与 ACME 账户 API 路由（全部需要管理员登录）。"""

from __future__ import annotations

from typing import Annotated, Any

from fastapi import APIRouter, Query, Request
from fastapi.responses import Response

from app.core.response import ok
from app.modules.auth.dependencies import CurrentUser, DbSession
from app.modules.ops.service import record_audit
from app.modules.ssl import service
from app.modules.ssl.schemas import (
    AcmeAccountCreate,
    AcmeAccountUpdate,
    CertificateCreate,
    CertificateIssueRequest,
    CertificateUpdate,
    CertificateUpload,
    DnsAccountCreate,
    DnsAccountUpdate,
    ProxyRuleCreate,
    ProxyRuleUpdate,
    SslRuntimeConfigUpdate,
)

router = APIRouter(prefix="/ssl", tags=["ssl"])


def _client_ip(request: Request) -> str:
    fwd = request.headers.get("x-real-ip") or request.headers.get("x-forwarded-for") or ""
    if fwd:
        return fwd.split(",")[0].strip()
    return request.client.host if request.client else ""


@router.get("/overview", summary="获取 SSL 证书、DNS 账户、ACME 账户及服务商元信息")
async def get_overview(user: CurrentUser, db: DbSession) -> dict[str, Any]:
    return ok(await service.get_overview(db))


# ---------------- DNS 账户 ----------------


@router.get("/dns-accounts", summary="列出所有 DNS 账户")
async def list_dns_accounts(user: CurrentUser, db: DbSession) -> dict[str, Any]:
    return ok([item.model_dump() for item in await service.list_dns_accounts(db)])


@router.post("/dns-accounts", summary="创建 DNS 账户")
async def create_dns_account(
    body: DnsAccountCreate,
    request: Request,
    user: CurrentUser,
    db: DbSession,
) -> dict[str, Any]:
    out = await service.create_dns_account(db, body)
    await record_audit(
        "ssl",
        "dns_account_create",
        actor=user.username,
        ip_address=_client_ip(request),
        target=out.name,
        detail=f"provider={out.provider}",
    )
    return ok(out.model_dump())


@router.put("/dns-accounts/{account_id}", summary="更新 DNS 账户")
async def update_dns_account(
    account_id: int,
    body: DnsAccountUpdate,
    user: CurrentUser,
    db: DbSession,
) -> dict[str, Any]:
    return ok((await service.update_dns_account(db, account_id, body)).model_dump())


@router.delete("/dns-accounts/{account_id}", summary="删除 DNS 账户")
async def delete_dns_account(
    account_id: int,
    request: Request,
    user: CurrentUser,
    db: DbSession,
) -> dict[str, Any]:
    res = await service.delete_dns_account(db, account_id)
    await record_audit(
        "ssl",
        "dns_account_delete",
        level="warning",
        actor=user.username,
        ip_address=_client_ip(request),
        target=f"dns_account:{account_id}",
        detail="删除 DNS 账户",
    )
    return ok(res)


@router.post("/dns-accounts/{account_id}/verify", summary="测试验证 DNS 账户连通性")
async def verify_dns_account(
    account_id: int,
    user: CurrentUser,
    db: DbSession,
) -> dict[str, Any]:
    return ok(await service.verify_dns_account(db, account_id))


# ---------------- ACME 账户 ----------------


@router.get("/acme-accounts", summary="列出所有 ACME 账户")
async def list_acme_accounts(user: CurrentUser, db: DbSession) -> dict[str, Any]:
    return ok([item.model_dump() for item in await service.list_acme_accounts(db)])


@router.post("/acme-accounts", summary="创建 ACME 账户")
async def create_acme_account(
    body: AcmeAccountCreate,
    user: CurrentUser,
    db: DbSession,
) -> dict[str, Any]:
    return ok((await service.create_acme_account(db, body)).model_dump())


@router.put("/acme-accounts/{account_id}", summary="更新 ACME 账户")
async def update_acme_account(
    account_id: int,
    body: AcmeAccountUpdate,
    user: CurrentUser,
    db: DbSession,
) -> dict[str, Any]:
    return ok((await service.update_acme_account(db, account_id, body)).model_dump())


@router.delete("/acme-accounts/{account_id}", summary="删除 ACME 账户")
async def delete_acme_account(
    account_id: int,
    user: CurrentUser,
    db: DbSession,
) -> dict[str, Any]:
    return ok(await service.delete_acme_account(db, account_id))


# ---------------- 证书 ----------------


@router.get("/certificates", summary="列出所有域名证书")
async def list_certificates(user: CurrentUser, db: DbSession) -> dict[str, Any]:
    return ok([item.model_dump() for item in await service.list_certificates(db)])


@router.post("/certificates", summary="新增 ACME 证书配置（可选立即签发）")
async def create_certificate(
    body: CertificateCreate,
    user: CurrentUser,
    db: DbSession,
) -> dict[str, Any]:
    return ok((await service.create_certificate(db, body)).model_dump())


@router.post("/certificates/upload", summary="手动上传 PEM 证书与私钥")
async def upload_certificate(
    body: CertificateUpload,
    request: Request,
    user: CurrentUser,
    db: DbSession,
) -> dict[str, Any]:
    out = await service.upload_certificate(db, body)
    await record_audit(
        "ssl",
        "cert_upload",
        actor=user.username,
        ip_address=_client_ip(request),
        target=out.primary_domain,
        detail=f"cert_id={out.id} name={out.name}",
    )
    return ok(out.model_dump())


@router.put("/certificates/{cert_id}", summary="更新证书配置")
async def update_certificate(
    cert_id: int,
    body: CertificateUpdate,
    request: Request,
    user: CurrentUser,
    db: DbSession,
) -> dict[str, Any]:
    out = await service.update_certificate(db, cert_id, body)
    if body.source == "acme" and out.source == "acme":
        await record_audit(
            "ssl",
            "cert_convert_acme",
            actor=user.username,
            ip_address=_client_ip(request),
            target=out.primary_domain,
            detail=(
                f"cert_id={out.id} dns_account_id={out.dns_account_id} "
                f"acme_account_id={out.acme_account_id}"
            ),
        )
    return ok(out.model_dump())


@router.delete("/certificates/{cert_id}", summary="删除证书记录")
async def delete_certificate(
    cert_id: int,
    request: Request,
    user: CurrentUser,
    db: DbSession,
) -> dict[str, Any]:
    res = await service.delete_certificate(db, cert_id)
    await record_audit(
        "ssl",
        "cert_delete",
        level="warning",
        actor=user.username,
        ip_address=_client_ip(request),
        target=f"cert:{cert_id}",
        detail="删除证书记录",
    )
    return ok(res)


@router.post("/certificates/{cert_id}/issue", summary="立即发起 ACME DNS-01 签发或续签")
async def issue_certificate(
    cert_id: int,
    request: Request,
    user: CurrentUser,
    body: CertificateIssueRequest | None = None,
) -> dict[str, Any]:
    out = await service.issue_certificate(cert_id, body, trigger="manual")
    await record_audit(
        "ssl",
        "cert_issue",
        actor=user.username,
        ip_address=_client_ip(request),
        target=out.primary_domain,
        detail=f"cert_id={out.id} status={out.status}",
    )
    return ok(out.model_dump())


@router.post("/certificates/{cert_id}/deploy", summary="原子落盘部署证书并按需触发重载钩子")
async def deploy_certificate(
    cert_id: int,
    user: CurrentUser,
    db: DbSession,
) -> dict[str, Any]:
    return ok(await service.deploy_certificate(db, cert_id))


@router.get("/certificates/{cert_id}/download", summary="下载证书或私钥 PEM 文件")
async def download_certificate(
    cert_id: int,
    user: CurrentUser,
    db: DbSession,
    part: Annotated[str, Query(description="fullchain 或 privkey")] = "fullchain",
) -> Response:
    filename, content = await service.get_certificate_download(db, cert_id, part)
    return Response(
        content=content,
        media_type="application/x-pem-file",
        headers={
            "Content-Disposition": f'attachment; filename="{filename}"',
            "Cache-Control": "no-store",
        },
    )


@router.get("/certificates/{cert_id}/nginx-snippet", summary="生成 Nginx HTTPS 配置片段")
async def get_nginx_snippet(
    cert_id: int,
    user: CurrentUser,
    db: DbSession,
) -> dict[str, Any]:
    return ok(await service.get_nginx_snippet(db, cert_id))


@router.get("/runtime-config", summary="读取站点 HTTPS 强制跳转与域名运行时配置")
async def get_runtime_config(
    user: CurrentUser,
    db: DbSession,
) -> dict[str, Any]:
    return ok(await service.get_runtime_tls_config(db))


@router.put(
    "/runtime-config", summary="在线更新站点域名、HTTPS、防直连、HSTS 与 IP 黑名单并重载 Nginx"
)
async def update_runtime_config(
    body: SslRuntimeConfigUpdate,
    request: Request,
    user: CurrentUser,
    db: DbSession,
) -> dict[str, Any]:
    return ok(
        await service.update_runtime_tls_config(
            db,
            site_domain=body.site_domain,
            force_https=body.force_https,
            block_ip_direct=body.block_ip_direct,
            enable_hsts=body.enable_hsts,
            client_max_body_mb=body.client_max_body_mb,
            ip_blacklist=body.ip_blacklist,
            actor=user.username,
            ip=_client_ip(request),
        )
    )


# ---------------- 自定义反向代理规则 ----------------


@router.get("/proxy-rules", summary="列出自定义反向代理规则")
async def list_proxy_rules(user: CurrentUser, db: DbSession) -> dict[str, Any]:
    return ok(await service.list_proxy_rules(db))


@router.post("/proxy-rules", status_code=201, summary="新增反向代理规则并重载 Nginx")
async def create_proxy_rule(
    body: ProxyRuleCreate,
    request: Request,
    user: CurrentUser,
    db: DbSession,
) -> dict[str, Any]:
    return ok(
        await service.create_proxy_rule(
            db,
            name=body.name,
            domain=body.domain,
            upstream_url=body.upstream_url,
            enabled=body.enabled,
            websocket=body.websocket,
            client_max_body_mb=body.client_max_body_mb,
            require_auth=body.require_auth,
            health_check_path=body.health_check_path,
            remark=body.remark,
            actor=user.username,
            ip=_client_ip(request),
        )
    )


@router.put("/proxy-rules/{rule_id}", summary="更新反向代理规则并重载 Nginx")
async def update_proxy_rule(
    rule_id: int,
    body: ProxyRuleUpdate,
    request: Request,
    user: CurrentUser,
    db: DbSession,
) -> dict[str, Any]:
    return ok(
        await service.update_proxy_rule(
            db,
            rule_id,
            name=body.name,
            domain=body.domain,
            upstream_url=body.upstream_url,
            enabled=body.enabled,
            websocket=body.websocket,
            client_max_body_mb=body.client_max_body_mb,
            require_auth=body.require_auth,
            health_check_path=body.health_check_path,
            remark=body.remark,
            actor=user.username,
            ip=_client_ip(request),
        )
    )


@router.delete("/proxy-rules/{rule_id}", summary="删除反向代理规则并重载 Nginx")
async def delete_proxy_rule(
    rule_id: int,
    request: Request,
    user: CurrentUser,
    db: DbSession,
) -> dict[str, Any]:
    return ok(
        await service.delete_proxy_rule(
            db,
            rule_id,
            actor=user.username,
            ip=_client_ip(request),
        )
    )
