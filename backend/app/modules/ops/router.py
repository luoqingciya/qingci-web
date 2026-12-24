"""运维中心 API 路由（全部需要后台管理员登录）。"""

from __future__ import annotations

from ipaddress import ip_address
from math import ceil
from typing import Annotated, Any

from fastapi import APIRouter, Query, Request
from fastapi.responses import Response, StreamingResponse
from sqlalchemy import delete, select

from app.core.errors import BizError, ErrorCode
from app.core.response import ok
from app.core.utils import to_iso8601, utc_now_naive
from app.modules.auth import ip_guard
from app.modules.auth.dependencies import CurrentUser, DbSession
from app.modules.auth.models import LoginIpWindow
from app.modules.ops import service
from app.modules.ops.schemas import (
    LogSource,
    OpsAlertConfigUpdate,
    OpsAlertTestRequest,
    OpsIpBanRequest,
    OpsUnbanRequest,
    RuntimeSettingsUpdate,
)

router = APIRouter(prefix="/ops", tags=["ops"])


def _client_ip(request: Request) -> str:
    return ip_guard.client_address(request) or ""


@router.get("/alerts/config", summary="获取告警通知配置（SMTP + Webhook + 阈值）")
async def get_alert_config(user: CurrentUser, db: DbSession) -> dict[str, Any]:
    cfg = await service.get_or_create_alert_config(db)
    return ok(service.serialize_alert_config(cfg).model_dump())


@router.put("/alerts/config", summary="更新告警通知配置")
async def update_alert_config(
    body: OpsAlertConfigUpdate,
    request: Request,
    user: CurrentUser,
    db: DbSession,
) -> dict[str, Any]:
    out = await service.update_alert_config(db, body, actor=user.username, ip=_client_ip(request))
    return ok(out.model_dump())


@router.post("/alerts/test", summary="发送测试告警验证通知通道")
async def test_alert_channel(
    body: OpsAlertTestRequest,
    request: Request,
    user: CurrentUser,
) -> dict[str, Any]:
    res = await service.send_alert(
        alert_key="manual_test",
        subject="运维告警通道测试",
        body=(
            f"这是一条由管理员 {user.username} 触发的测试消息。\n"
            "如果你收到此消息，说明告警通知通道配置正常。"
        ),
        level="info",
        bypass_cooldown=True,
        channel=body.channel,
        force_enabled=True,
    )
    await service.record_audit(
        "ops",
        "alert_test",
        actor=user.username,
        ip_address=_client_ip(request),
        target=body.channel,
        detail=f"sent={res.get('sent')}",
    )
    return ok(res)


@router.get("/logs", summary="只读查看应用/网关/Nginx 最近运行日志")
def get_runtime_logs(
    user: CurrentUser,
    source: Annotated[LogSource, Query(description="日志来源")] = "app",
    lines: Annotated[int, Query(ge=10, le=1000)] = 200,
    keyword: Annotated[str | None, Query(max_length=120)] = None,
    level: Annotated[str | None, Query(max_length=16)] = None,
) -> dict[str, Any]:
    return ok(
        service.read_runtime_logs(
            source=source,
            lines=lines,
            keyword=keyword,
            level=level,
        )
    )


@router.get("/alerts/history", summary="分页查询告警发送与抑制历史")
async def get_alert_history(
    user: CurrentUser,
    db: DbSession,
    page: Annotated[int, Query(ge=1)] = 1,
    page_size: Annotated[int, Query(ge=1, le=100)] = 20,
) -> dict[str, Any]:
    return ok(await service.list_alert_history(db, page=page, page_size=page_size))


@router.get("/logs/download", summary="下载完整运行日志文件")
async def download_runtime_log(
    user: CurrentUser,
    source: Annotated[LogSource, Query(description="日志来源")] = "app",
) -> Response:
    filename, content = service.read_full_log_download(source)
    return StreamingResponse(
        content=content,
        media_type="text/plain; charset=utf-8",
        headers={
            "Content-Disposition": f'attachment; filename="{filename}"',
            "Cache-Control": "no-store",
        },
    )


@router.post("/ip-ban", summary="一键将指定 IP/CIDR 加入 Nginx 黑名单")
async def ban_ip_address(
    body: OpsIpBanRequest,
    request: Request,
    user: CurrentUser,
    db: DbSession,
) -> dict[str, Any]:
    from app.modules.ssl.service import ban_ip_address as ssl_ban_ip

    return ok(
        await ssl_ban_ip(
            db,
            body.ip,
            reason=body.reason,
            actor=user.username,
            client_ip=_client_ip(request),
        )
    )


@router.get("/login-protection", summary="读取登录限流、自动封禁规则与生效中的封禁")
async def login_protection(user: CurrentUser, db: DbSession) -> dict[str, Any]:
    from app.core.config import settings
    from app.modules.ssl.service import _load_nginx_advanced

    now = utc_now_naive()
    rows = (
        await db.scalars(
            select(LoginIpWindow)
            .where(LoginIpWindow.blocked_at.is_not(None), LoginIpWindow.expires_at > now)
            .order_by(LoginIpWindow.expires_at)
        )
    ).all()
    bans = [
        {
            "kind": "auto",
            "ip": r.ip_address,
            "reason": r.reason or "登录验证失败",
            "blocked_at": to_iso8601(r.blocked_at),
            "until": to_iso8601(r.expires_at),
            "remaining": ceil((r.expires_at - now).total_seconds()),
        }
        for r in rows
    ]
    adv = await _load_nginx_advanced(db)
    for ip in adv["ip_blacklist"]:
        note = adv.get("ip_notes", {}).get(ip, {})
        bans.append(
            {
                "kind": "manual",
                "ip": ip,
                "reason": note.get("reason") or "管理员手动加入 Nginx 黑名单",
                "blocked_at": note.get("at"),
                "until": None,
                "remaining": None,
            }
        )
    return ok(
        {
            "rules": (await ip_guard.policy(db)).model_dump(),
            "bans": bans,
            "reload_enabled": bool(settings.CERT_RELOAD_CMD.strip()),
        }
    )


@router.put("/login-protection", summary="更新登录保护规则")
async def update_login_protection(
    body: ip_guard.Policy, request: Request, user: CurrentUser, db: DbSession
) -> dict[str, Any]:
    if set(body.model_fields_set) != set(ip_guard.Policy.model_fields):
        raise BizError(ErrorCode.PARAM_INVALID, "请提交完整的登录保护规则")
    await ip_guard.save_policy(db, body)
    await service.record_audit(
        "ops",
        "login_policy_update",
        actor=user.username,
        ip_address=_client_ip(request),
        detail=body.model_dump_json(),
    )
    return ok(body.model_dump())


@router.post("/ip-unban", summary="解除指定类型的 IP 封禁")
async def unban(
    body: OpsUnbanRequest, request: Request, user: CurrentUser, db: DbSession
) -> dict[str, Any]:
    if body.kind == "manual":
        from app.modules.ssl.service import ban_ip_address

        return ok(
            await ban_ip_address(
                db, body.ip, actor=user.username, client_ip=_client_ip(request), remove=True
            )
        )
    try:
        ip = str(ip_address(body.ip))
    except ValueError as exc:
        raise BizError(ErrorCode.PARAM_INVALID, "地址格式错误") from exc
    from app.core.database import affected_rows

    removed = await db.execute(
        delete(LoginIpWindow).where(
            LoginIpWindow.ip_address == ip, LoginIpWindow.blocked_at.is_not(None)
        )
    )
    if not affected_rows(removed):
        raise BizError(ErrorCode.RESOURCE_NOT_FOUND, "临时封禁已解除或不存在")
    await db.commit()
    await service.record_audit(
        "ops",
        "login_ip_unban",
        actor=user.username,
        ip_address=_client_ip(request),
        target=ip,
        detail="手动解除登录临时封禁",
    )
    return ok({"ip": ip})


@router.get("/runtime-settings", summary="读取动态运行时参数（AI / 图片上传 / 自动维护）")
async def get_runtime_settings(
    user: CurrentUser,
    db: DbSession,
) -> dict[str, Any]:
    return ok(await service.get_runtime_settings_view(db))


@router.put("/runtime-settings", summary="更新动态运行时参数（热生效，无需重启容器）")
async def update_runtime_settings(
    body: RuntimeSettingsUpdate,
    request: Request,
    user: CurrentUser,
    db: DbSession,
) -> dict[str, Any]:
    return ok(
        await service.update_runtime_settings(
            db,
            body,
            actor=user.username,
            ip=_client_ip(request),
        )
    )


@router.get("/audit", summary="分页查询后台运维与安全操作审计日志")
async def list_audit_logs(
    user: CurrentUser,
    db: DbSession,
    module: Annotated[str | None, Query(max_length=32)] = None,
    level: Annotated[str | None, Query(max_length=16)] = None,
    keyword: Annotated[str | None, Query(max_length=120)] = None,
    page: Annotated[int, Query(ge=1)] = 1,
    page_size: Annotated[int, Query(ge=1, le=100)] = 30,
) -> dict[str, Any]:
    return ok(
        await service.list_audit_logs(
            db,
            module=module,
            level=level,
            keyword=keyword,
            page=page,
            page_size=page_size,
        )
    )
