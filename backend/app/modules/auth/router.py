"""认证模块路由（规划书第六章）。

分层：路由只做参数声明与响应组装，业务逻辑全部在 ``service`` 层。

统一响应格式（规划书 3.1）：成功 ``ok(data)``，失败由 ``BizError`` 抛出后统一转换，
因此本文件不出现 try/except。
"""

from __future__ import annotations

from typing import Any

from fastapi import APIRouter, Depends, Request, Response, status

from app.core.config import settings
from app.core.response import ok
from app.modules.auth import ip_guard, service
from app.modules.auth.cookies import clear_session_cookie, set_session_cookie
from app.modules.auth.dependencies import CurrentUser, DbSession, SessionToken
from app.modules.auth.schemas import (
    CredentialDeleteRequest,
    CredentialRenameRequest,
    PasskeyLoginFinishRequest,
    PasskeyRegisterBeginRequest,
    PasskeyRegisterFinishRequest,
    PasswordChangeRequest,
    PasswordLoginRequest,
    RecoveryVerifyRequest,
    SetupRequest,
    StepUpRequest,
    TotpConfirmRequest,
    TotpVerifyRequest,
)

router = APIRouter(prefix="/auth", tags=["auth"])


async def _limit_login(db: DbSession, request: Request) -> None:
    await ip_guard.rate_limit(db, request)


# ---------------- 初始化 ----------------


if not settings.QINGCI_RUST_ROUTES:

    @router.get("/setup/status", summary="查询初始化状态")
    async def setup_status(db: DbSession) -> dict[str, Any]:
        return ok(await service.get_setup_status(db))


@router.post(
    "/setup",
    status_code=status.HTTP_201_CREATED,
    summary="创建单账号（仅 users 为空时可用）",
)
async def setup(
    body: SetupRequest, response: Response, request: Request, db: DbSession
) -> dict[str, Any]:
    user = await service.create_initial_user(
        db,
        username=body.username,
        display_name=body.display_name,
        password=body.password,
        setup_token=body.setup_token,
    )
    # 初始化者即所有者，直接签发会话，便于紧接着注册第一枚 Passkey
    token = await service.create_session(db, user, request=request)
    set_session_cookie(response, token)
    return ok(
        {
            "id": user.id,
            "username": user.username,
            "display_name": user.display_name,
            # 第一步走完只完成「账号密码」，还必须注册 Passkey（见 6.1 的硬要求）
            "next_step": "register_passkey",
        }
    )


# ---------------- Passkey 注册（需登录） ----------------


@router.post("/passkey/register/begin", summary="开始注册 Passkey")
async def passkey_register_begin(
    user: CurrentUser, db: DbSession, body: PasskeyRegisterBeginRequest | None = None
) -> dict[str, Any]:
    options, state = await service.begin_passkey_registration(
        db,
        user,
        password=body.password if body else None,
        totp_code=body.totp_code if body else None,
    )
    return ok({"publicKey": options, "state": state})


@router.post("/passkey/register/finish", summary="完成注册 Passkey")
async def passkey_register_finish(
    body: PasskeyRegisterFinishRequest, user: CurrentUser, db: DbSession
) -> dict[str, Any]:
    result = await service.finish_passkey_registration(
        db, credential=body.credential, state=body.state, device_name=body.device_name
    )
    return ok(result)


@router.get("/passkey/credentials", summary="列出已注册的 Passkey")
async def passkey_credentials(user: CurrentUser, db: DbSession) -> dict[str, Any]:
    return ok(await service.list_passkeys(db, user))


@router.patch("/passkey/credentials/{credential_id}", summary="重命名 Passkey 设备")
async def passkey_rename(
    credential_id: str, body: CredentialRenameRequest, user: CurrentUser, db: DbSession
) -> dict[str, Any]:
    await service.rename_passkey(db, user, credential_id, body.name)
    return ok(None)


@router.delete("/passkey/credentials/{credential_id}", summary="删除 Passkey 设备")
async def passkey_delete(
    credential_id: str,
    user: CurrentUser,
    db: DbSession,
    body: CredentialDeleteRequest | None = None,
) -> dict[str, Any]:
    await service.delete_passkey(
        db,
        user,
        credential_id,
        password=body.password if body else None,
        totp_code=body.totp_code if body else None,
    )
    return ok(None)


# ---------------- Passkey 登录（公开） ----------------


@router.post(
    "/passkey/login/begin", dependencies=[Depends(_limit_login)], summary="开始 Passkey 登录"
)
async def passkey_login_begin(db: DbSession) -> dict[str, Any]:
    options, state = await service.begin_passkey_login(db)
    return ok({"publicKey": options, "state": state})


@router.post(
    "/passkey/login/finish", dependencies=[Depends(_limit_login)], summary="完成 Passkey 登录"
)
async def passkey_login_finish(
    body: PasskeyLoginFinishRequest,
    response: Response,
    request: Request,
    db: DbSession,
) -> dict[str, Any]:
    # Passkey 是完整的一条登录路径，不再追加 TOTP（见 service 的说明）
    user = await service.finish_passkey_login(db, credential=body.credential, state=body.state)
    token = await service.create_session(db, user, request=request)
    set_session_cookie(response, token)
    await service.notify_if_new_device_login(db, user, request=request, method="Passkey")
    return ok(
        {
            "status": "authenticated",
            "username": user.username,
            "display_name": user.display_name,
        }
    )


# ---------------- 密码登录（公开） ----------------


@router.post("/password/login", dependencies=[Depends(_limit_login)], summary="使用密码登录")
async def password_login(
    body: PasswordLoginRequest,
    response: Response,
    request: Request,
    db: DbSession,
) -> dict[str, Any]:
    from app.core.errors import BizError
    from app.modules.ops.service import record_audit

    client_ip = service.extract_client_ip(request) or ""
    try:
        async with ip_guard.guard(db, request):
            user, totp_required = await service.login_with_password(db, password=body.password)
    except BizError as exc:
        await record_audit(
            "auth",
            "password_login_failed",
            level="warning",
            ip_address=client_ip,
            target="admin",
            detail=exc.message,
        )
        raise
    if totp_required:
        # 不签发会话，改为下发短期第二因子令牌（与规划书 6.2 一致）
        return ok(
            {
                "status": "totp_required",
                "pending_token": await service.issue_pending_token(db, user.id),
                "methods": ["totp", "recovery_code"],
            }
        )
    token = await service.create_session(db, user, request=request)
    set_session_cookie(response, token)
    await record_audit(
        "auth",
        "password_login_success",
        level="info",
        actor=user.username,
        ip_address=client_ip,
        target="admin",
        detail="密码登录成功",
    )
    await service.notify_if_new_device_login(db, user, request=request, method="密码")
    return ok(
        {
            "status": "authenticated",
            "username": user.username,
            "display_name": user.display_name,
        }
    )


@router.post("/password/change", summary="修改密码（需登录）")
async def password_change(
    body: PasswordChangeRequest,
    response: Response,
    user: CurrentUser,
    db: DbSession,
    token: SessionToken = None,
) -> dict[str, Any]:
    revoked, new_token = await service.change_password(
        db,
        user,
        new_password=body.new_password,
        current_password=body.current_password,
        totp_code=body.totp_code,
        keep_session_token=token,
    )
    if new_token is not None:
        set_session_cookie(response, new_token)
    return ok({"sessions_revoked": revoked})


# ---------------- TOTP ----------------


@router.post("/totp/setup", summary="开始绑定 TOTP（需登录）")
async def totp_setup(user: CurrentUser, db: DbSession) -> dict[str, Any]:
    return ok(await service.begin_totp_setup(db, user))


@router.post("/totp/confirm", summary="确认绑定 TOTP，返回恢复码")
async def totp_confirm(
    body: TotpConfirmRequest, user: CurrentUser, db: DbSession
) -> dict[str, Any]:
    codes = await service.confirm_totp(db, user, body.code)
    return ok({"recovery_codes": codes, "recovery_codes_notice": "恢复码仅显示这一次，请立即保存"})


@router.post("/totp/verify", dependencies=[Depends(_limit_login)], summary="登录时校验 TOTP")
async def totp_verify(
    body: TotpVerifyRequest, response: Response, request: Request, db: DbSession
) -> dict[str, Any]:
    async with ip_guard.guard(db, request):
        user = await service.verify_pending_totp(db, body.pending_token, body.code)
    token = await service.create_session(db, user, request=request)
    set_session_cookie(response, token)
    await service.notify_if_new_device_login(db, user, request=request, method="密码 + TOTP")
    return ok(
        {
            "status": "authenticated",
            "username": user.username,
            "display_name": user.display_name,
        }
    )


@router.post("/totp/disable", summary="解绑 TOTP 并作废恢复码（需登录 + 二次验证）")
async def totp_disable(
    user: CurrentUser, db: DbSession, body: StepUpRequest | None = None
) -> dict[str, Any]:
    await service.disable_totp(
        db,
        user,
        password=body.password if body else None,
        totp_code=body.totp_code if body else None,
    )
    return ok(None)


# ---------------- 恢复码 ----------------


@router.post("/recovery/verify", dependencies=[Depends(_limit_login)], summary="登录时使用恢复码")
async def recovery_verify(
    body: RecoveryVerifyRequest,
    response: Response,
    request: Request,
    db: DbSession,
) -> dict[str, Any]:
    async with ip_guard.guard(db, request):
        user = await service.verify_pending_recovery(db, body.pending_token, body.code)
    token = await service.create_session(db, user, request=request)
    set_session_cookie(response, token)
    await service.notify_if_new_device_login(db, user, request=request, method="恢复码")
    state = await service.get_account_state(db, user)
    return ok(
        {
            "status": "authenticated",
            "username": user.username,
            "display_name": user.display_name,
            "recovery_codes_remaining": state["recovery_codes_remaining"],
        }
    )


@router.post("/recovery/regenerate", summary="重新生成恢复码（需登录 + 二次验证）")
async def recovery_regenerate(
    user: CurrentUser, db: DbSession, body: StepUpRequest | None = None
) -> dict[str, Any]:
    codes = await service.regenerate_recovery_codes(
        db,
        user,
        password=body.password if body else None,
        totp_code=body.totp_code if body else None,
    )
    return ok({"recovery_codes": codes, "recovery_codes_notice": "恢复码仅显示这一次，请立即保存"})


# ---------------- 会话 ----------------


@router.get("/sessions", summary="列出已登录设备")
async def sessions(
    request: Request, user: CurrentUser, db: DbSession, token: SessionToken = None
) -> dict[str, Any]:
    items = await service.list_sessions(db, user, current_token=token)
    for item in items:
        if item["current"]:
            item["current_ip_address"] = service.extract_client_ip(request)
    return ok({"items": items})


@router.delete("/sessions/{session_id}", summary="撤销指定设备的登录")
async def revoke_device(
    session_id: int, user: CurrentUser, db: DbSession, token: SessionToken = None
) -> dict[str, Any]:
    await service.revoke_session_by_id(db, user, session_id, current_token=token)
    return ok(None)


@router.delete("/sessions", summary="一键下线除当前设备外的其他所有登录会话")
async def revoke_other_devices(
    request: Request, user: CurrentUser, db: DbSession, token: SessionToken = None
) -> dict[str, Any]:
    from app.modules.ops.service import record_audit

    revoked = await service.revoke_other_sessions(db, user, current_token=token)
    ip = service.extract_client_ip(request) or ""
    await record_audit(
        "auth",
        "sessions_revoke_others",
        level="warning",
        actor=user.username,
        ip_address=ip,
        target="sessions",
        detail=f"下线其他设备会话 {revoked} 个",
    )
    return ok({"revoked": revoked})


if not settings.QINGCI_RUST_ROUTES:

    @router.get("/me", summary="当前账号状态")
    async def me(user: CurrentUser, db: DbSession) -> dict[str, Any]:
        return ok(await service.get_account_state(db, user))

    @router.post("/logout", summary="登出")
    async def logout(
        response: Response, db: DbSession, token: SessionToken = None
    ) -> dict[str, Any]:
        # 幂等：未登录时也返回成功，仅清理 Cookie
        await service.revoke_session(db, token or "")
        clear_session_cookie(response)
        return ok(None)
