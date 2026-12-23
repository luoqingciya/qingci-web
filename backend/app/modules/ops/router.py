"""运维中心 API 路由（全部需要后台管理员登录）。"""

from __future__ import annotations

from typing import Annotated, Any

from fastapi import APIRouter, Query, Request
from fastapi.responses import Response

from app.core.response import ok
from app.modules.auth.dependencies import CurrentUser, DbSession
from app.modules.ops import service
from app.modules.ops.schemas import (
    LogSource,
    OpsAlertConfigUpdate,
    OpsAlertTestRequest,
    OpsIpBanRequest,
    RuntimeSettingsUpdate,
)

router = APIRouter(prefix="/ops", tags=["ops"])


def _client_ip(request: Request) -> str:
    fwd = request.headers.get("x-real-ip") or request.headers.get("x-forwarded-for") or ""
    if fwd:
        return fwd.split(",")[0].strip()
    return request.client.host if request.client else ""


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
async def get_runtime_logs(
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
    return Response(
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
            actor=user.username,
            client_ip=_client_ip(request),
        )
    )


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
