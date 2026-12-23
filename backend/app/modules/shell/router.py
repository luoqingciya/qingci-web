"""远程终端（WebSSH）管理路由：常用主机 CRUD、TOFU 指纹管理与 Rust 网关一次性票据签发。

WebSocket 终端数据面由独立 Rust 进程 ``qingci-webssh``（默认监听 8001）直接承接，
FastAPI 只负责后台鉴权、凭据加解密与签发 30 秒一次性 AES-256-GCM 票据。
"""

from __future__ import annotations

from typing import Any

from fastapi import APIRouter, Request

from app.core.response import ok
from app.modules.auth.dependencies import CurrentUser, DbSession
from app.modules.ops.service import record_audit
from app.modules.shell import service
from app.modules.shell.schemas import (
    ShellSnippetCreate,
    ShellSnippetUpdate,
    SshFingerprintPin,
    SshHostCreate,
    SshHostUpdate,
    SshTicketRequest,
)

router = APIRouter(prefix="/shell", tags=["shell"])


@router.get("/hosts", summary="SSH 常用主机列表")
async def list_hosts(user: CurrentUser, db: DbSession) -> dict[str, Any]:
    items = await service.list_hosts(db)
    return ok([item.model_dump(mode="json") for item in items])


@router.post("/hosts", status_code=201, summary="新增 SSH 主机书签")
async def create_host(
    body: SshHostCreate,
    user: CurrentUser,
    db: DbSession,
) -> dict[str, Any]:
    item = await service.create_host(db, body)
    return ok(item.model_dump(mode="json"))


@router.put("/hosts/{host_id}", summary="更新 SSH 主机书签")
async def update_host(
    host_id: int,
    body: SshHostUpdate,
    user: CurrentUser,
    db: DbSession,
) -> dict[str, Any]:
    item = await service.update_host(db, host_id, body)
    return ok(item.model_dump(mode="json"))


@router.delete("/hosts/{host_id}", summary="删除 SSH 主机书签")
async def delete_host(
    host_id: int,
    user: CurrentUser,
    db: DbSession,
) -> dict[str, Any]:
    await service.delete_host(db, host_id)
    return ok(None)


@router.post("/hosts/{host_id}/fingerprint", summary="固定主机 SSH 公钥指纹（TOFU）")
async def pin_fingerprint(
    host_id: int,
    body: SshFingerprintPin,
    user: CurrentUser,
    db: DbSession,
) -> dict[str, Any]:
    item = await service.pin_fingerprint(db, host_id, body.fingerprint)
    return ok(item.model_dump(mode="json"))


@router.delete("/hosts/{host_id}/fingerprint", summary="重置已固定的主机 SSH 公钥指纹")
async def clear_fingerprint(
    host_id: int,
    user: CurrentUser,
    db: DbSession,
) -> dict[str, Any]:
    item = await service.clear_fingerprint(db, host_id)
    return ok(item.model_dump(mode="json"))


@router.post("/ticket", summary="签发 Rust WebSSH 一次性连接票据")
async def issue_ticket(
    body: SshTicketRequest,
    request: Request,
    user: CurrentUser,
    db: DbSession,
) -> dict[str, Any]:
    res = await service.issue_ticket(db, body)
    ip = (
        request.headers.get("x-real-ip")
        or (request.headers.get("x-forwarded-for") or "").split(",")[0].strip()
        or (request.client.host if request.client else "")
    )
    target = (
        f"host_id={body.host_id}"
        if body.host_id is not None
        else f"{body.username or 'root'}@{body.host or ''}:{body.port or 22}"
    )
    await record_audit(
        "shell",
        "ssh_ticket_issue",
        actor=user.username,
        ip_address=ip,
        target=target,
        detail="签发 WebSSH 一次性连接票据",
    )
    return ok(res)


@router.get("/snippets", summary="列出已保存的快捷命令片段")
async def list_snippets(user: CurrentUser, db: DbSession) -> dict[str, Any]:
    items = await service.list_snippets(db)
    return ok([item.model_dump(mode="json") for item in items])


@router.post("/snippets", status_code=201, summary="新增快捷命令片段")
async def create_snippet(
    body: ShellSnippetCreate,
    user: CurrentUser,
    db: DbSession,
) -> dict[str, Any]:
    item = await service.create_snippet(db, body)
    return ok(item.model_dump(mode="json"))


@router.put("/snippets/{snippet_id}", summary="更新快捷命令片段")
async def update_snippet(
    snippet_id: int,
    body: ShellSnippetUpdate,
    user: CurrentUser,
    db: DbSession,
) -> dict[str, Any]:
    item = await service.update_snippet(db, snippet_id, body)
    return ok(item.model_dump(mode="json"))


@router.delete("/snippets/{snippet_id}", summary="删除快捷命令片段")
async def delete_snippet(
    snippet_id: int,
    user: CurrentUser,
    db: DbSession,
) -> dict[str, Any]:
    await service.delete_snippet(db, snippet_id)
    return ok(None)
