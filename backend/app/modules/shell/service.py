"""远程终端（WebSSH）业务逻辑：主机书签 CRUD、凭据加解密与 Rust 网关一次性加密票据签发。"""

from __future__ import annotations

import base64
import hashlib
import json
import os
import secrets
import time
from typing import Any

from cryptography.fernet import Fernet, InvalidToken
from cryptography.hazmat.primitives.ciphers.aead import AESGCM
from sqlalchemy import select
from sqlalchemy.ext.asyncio import AsyncSession

from app.core.config import settings
from app.core.errors import BizError, ErrorCode
from app.core.utils import utc_now_naive
from app.modules.shell.models import ShellSnippet, SshHost
from app.modules.shell.schemas import (
    ShellSnippetCreate,
    ShellSnippetOut,
    ShellSnippetUpdate,
    SshHostCreate,
    SshHostOut,
    SshHostUpdate,
    SshTicketRequest,
)

TICKET_KEY_PURPOSE = ":webssh-ticket-v1"
TICKET_TTL_SECONDS = 30


def _fernet() -> Fernet:
    return Fernet(settings.FERNET_KEY.encode("utf-8"))


def _ticket_aes_key() -> bytes:
    """与 Rust 网关 `qingci-webssh` 完全一致的 32 字节 AES-256-GCM 派生密钥。"""
    return hashlib.sha256(f"{settings.SECRET_KEY}{TICKET_KEY_PURPOSE}".encode()).digest()


def encrypt_secret(plaintext: str | None) -> str | None:
    """用 FERNET_KEY 加密凭据；空值返回 None。"""
    if not plaintext:
        return None
    return _fernet().encrypt(plaintext.encode("utf-8")).decode("ascii")


def decrypt_secret(ciphertext: str | None) -> str | None:
    """解密凭据；未存储返回 None，密钥不匹配抛内部错误。"""
    if not ciphertext:
        return None
    try:
        return _fernet().decrypt(ciphertext.encode("ascii")).decode("utf-8")
    except InvalidToken as exc:
        raise BizError(ErrorCode.INTERNAL_ERROR, "SSH 凭据无法解密，请检查 FERNET_KEY") from exc


def encrypt_ticket(payload: dict[str, Any]) -> str:
    """将连接参数用 AES-256-GCM 加密并编码为 URL-safe Base64（无填充）。"""
    nonce = os.urandom(12)
    raw = json.dumps(payload, separators=(",", ":"), ensure_ascii=False).encode("utf-8")
    ciphertext = AESGCM(_ticket_aes_key()).encrypt(nonce, raw, None)
    return base64.urlsafe_b64encode(nonce + ciphertext).rstrip(b"=").decode("ascii")


def _to_out(item: SshHost) -> SshHostOut:
    return SshHostOut(
        id=item.id,
        name=item.name,
        group_name=item.group_name or "默认",
        host=item.host,
        port=item.port,
        username=item.username,
        auth_type=item.auth_type,
        has_secret=bool(item.secret_encrypted),
        has_passphrase=bool(item.passphrase_encrypted),
        host_key_fingerprint=item.host_key_fingerprint,
        jump_host_id=item.jump_host_id,
        created_at=item.created_at,
        updated_at=item.updated_at,
    )


async def list_hosts(db: AsyncSession) -> list[SshHostOut]:
    stmt = select(SshHost).order_by(SshHost.updated_at.desc(), SshHost.id.desc())
    rows = (await db.execute(stmt)).scalars().all()
    return [_to_out(row) for row in rows]


async def get_host_model(db: AsyncSession, host_id: int) -> SshHost:
    item = await db.get(SshHost, host_id)
    if item is None:
        raise BizError(ErrorCode.RESOURCE_NOT_FOUND, "SSH 主机不存在")
    return item


async def _validate_jump_host(
    db: AsyncSession,
    jump_host_id: int | None,
    *,
    self_id: int | None = None,
) -> SshHost | None:
    if jump_host_id is None:
        return None
    if self_id is not None and jump_host_id == self_id:
        raise BizError(ErrorCode.PARAM_INVALID, "不能将主机自身设为跳板机")
    jump = await db.get(SshHost, jump_host_id)
    if jump is None:
        raise BizError(ErrorCode.RESOURCE_NOT_FOUND, "指定的跳板机不存在")
    if jump.jump_host_id is not None:
        raise BizError(ErrorCode.PARAM_INVALID, "不支持多级嵌套跳板机，请选择直连主机作为跳板机")
    return jump


async def create_host(db: AsyncSession, data: SshHostCreate) -> SshHostOut:
    await _validate_jump_host(db, data.jump_host_id)
    now = utc_now_naive()
    item = SshHost(
        name=data.name,
        group_name=(data.group_name or "默认").strip() or "默认",
        host=data.host,
        port=data.port,
        username=data.username,
        auth_type=data.auth_type,
        secret_encrypted=encrypt_secret(data.secret),
        passphrase_encrypted=encrypt_secret(data.passphrase) if data.auth_type == "key" else None,
        jump_host_id=data.jump_host_id,
        created_at=now,
        updated_at=now,
    )
    db.add(item)
    await db.commit()
    await db.refresh(item)
    return _to_out(item)


async def update_host(db: AsyncSession, host_id: int, data: SshHostUpdate) -> SshHostOut:
    item = await get_host_model(db, host_id)
    endpoint_changed = False
    if data.name is not None:
        item.name = data.name
    if data.group_name is not None:
        item.group_name = data.group_name.strip() or "默认"
    if data.host is not None and data.host != item.host:
        item.host = data.host
        endpoint_changed = True
    if data.port is not None and data.port != item.port:
        item.port = data.port
        endpoint_changed = True
    if endpoint_changed:
        # 主机或端口变更时清除旧指纹，由下次连接重新 TOFU 记录
        item.host_key_fingerprint = None
    if data.username is not None:
        item.username = data.username
    if data.auth_type is not None:
        item.auth_type = data.auth_type
        if data.auth_type == "password":
            item.passphrase_encrypted = None
    if data.secret is not None:
        item.secret_encrypted = encrypt_secret(data.secret)
    if data.passphrase is not None:
        item.passphrase_encrypted = (
            encrypt_secret(data.passphrase) if item.auth_type == "key" else None
        )
    if "jump_host_id" in data.model_fields_set:
        await _validate_jump_host(db, data.jump_host_id, self_id=host_id)
        item.jump_host_id = data.jump_host_id
    item.updated_at = utc_now_naive()
    await db.commit()
    await db.refresh(item)
    return _to_out(item)


async def delete_host(db: AsyncSession, host_id: int) -> None:
    item = await get_host_model(db, host_id)
    await db.delete(item)
    await db.commit()


async def pin_fingerprint(db: AsyncSession, host_id: int, fingerprint: str) -> SshHostOut:
    """TOFU 首次信任后记录目标主机 SHA-256 指纹。"""
    item = await get_host_model(db, host_id)
    cleaned = fingerprint.strip()
    if not cleaned.startswith("SHA256:"):
        raise BizError(ErrorCode.PARAM_INVALID, "主机指纹格式须以 SHA256: 开头")
    if item.host_key_fingerprint and item.host_key_fingerprint != cleaned:
        raise BizError(ErrorCode.PARAM_INVALID, "已存在不同的主机指纹，请先手动重置后再信任")
    item.host_key_fingerprint = cleaned
    item.updated_at = utc_now_naive()
    await db.commit()
    await db.refresh(item)
    return _to_out(item)


async def clear_fingerprint(db: AsyncSession, host_id: int) -> SshHostOut:
    """清除已固定的主机指纹（目标服务器重装系统后使用）。"""
    item = await get_host_model(db, host_id)
    item.host_key_fingerprint = None
    item.updated_at = utc_now_naive()
    await db.commit()
    await db.refresh(item)
    return _to_out(item)


async def issue_ticket(db: AsyncSession, req: SshTicketRequest) -> dict[str, Any]:
    """解析连接参数并签发供 Rust 网关一次性消费的 AES-256-GCM 加密票据。"""
    saved: SshHost | None = None
    if req.host_id is not None:
        saved = await get_host_model(db, req.host_id)

    host = (req.host or (saved.host if saved else "")).strip()
    if not host:
        raise BizError(ErrorCode.PARAM_INVALID, "请填写主机地址")

    port = req.port if req.port is not None else (saved.port if saved else 22)
    username = (req.username or (saved.username if saved else "")).strip()
    if not username:
        raise BizError(ErrorCode.PARAM_INVALID, "请填写用户名")

    auth_type = req.auth_type or (saved.auth_type if saved else "password")

    password: str | None = None
    private_key: str | None = None
    passphrase: str | None = None

    if auth_type == "password":
        if req.password:
            password = req.password
        elif saved is not None and saved.auth_type == "password":
            password = decrypt_secret(saved.secret_encrypted)
    else:
        if req.private_key and req.private_key.strip():
            private_key = req.private_key
        elif saved is not None and saved.auth_type == "key":
            private_key = decrypt_secret(saved.secret_encrypted)

        if req.passphrase:
            passphrase = req.passphrase
        elif saved is not None and saved.auth_type == "key":
            passphrase = decrypt_secret(saved.passphrase_encrypted)

        if not private_key:
            raise BizError(ErrorCode.PARAM_INVALID, "请提供 SSH 私钥")

    # 解析可选的跳板机（请求显式传 jump_host_id 优先；未传字段时沿用书签配置的跳板机）
    effective_jump_id: int | None
    if "jump_host_id" in req.model_fields_set:
        effective_jump_id = req.jump_host_id
    else:
        effective_jump_id = saved.jump_host_id if saved is not None else None

    jump_payload: dict[str, Any] | None = None
    if effective_jump_id is not None:
        jump_host = await _validate_jump_host(
            db,
            effective_jump_id,
            self_id=saved.id if saved is not None else None,
        )
        assert jump_host is not None
        jump_secret = decrypt_secret(jump_host.secret_encrypted)
        if not jump_secret:
            raise BizError(
                ErrorCode.PARAM_INVALID,
                f"跳板机「{jump_host.name}」未保存登录凭据，请先为跳板机保存密码或私钥",
            )
        jump_payload = {
            "host": jump_host.host,
            "port": jump_host.port,
            "username": jump_host.username,
            "auth_type": jump_host.auth_type,
            "password": jump_secret if jump_host.auth_type == "password" else None,
            "private_key": jump_secret if jump_host.auth_type == "key" else None,
            "passphrase": (
                decrypt_secret(jump_host.passphrase_encrypted)
                if jump_host.auth_type == "key"
                else None
            ),
            "expected_fingerprint": jump_host.host_key_fingerprint,
        }

    # 仅当目标与已保存书签的 host:port 一致时，附带其已固定的 TOFU 指纹
    expected_fingerprint: str | None = None
    pin_host_id: int | None = None
    if saved is not None and saved.host == host and saved.port == port:
        expected_fingerprint = saved.host_key_fingerprint
        pin_host_id = saved.id

    payload = {
        "jti": secrets.token_urlsafe(16),
        "exp": int(time.time()) + TICKET_TTL_SECONDS,
        "host": host,
        "port": port,
        "username": username,
        "auth_type": auth_type,
        "password": password,
        "private_key": private_key,
        "passphrase": passphrase,
        "expected_fingerprint": expected_fingerprint,
        "host_id": pin_host_id,
        "jump": jump_payload,
        "cols": req.cols,
        "rows": req.rows,
    }
    return {
        "ticket": encrypt_ticket(payload),
        "ws_path": "/api/shell/ws",
        "expires_in": TICKET_TTL_SECONDS,
    }


# ---------------- 快捷命令片段（数据库持久化） ----------------


def _snippet_to_out(item: ShellSnippet) -> ShellSnippetOut:
    return ShellSnippetOut(
        id=item.id,
        name=item.name,
        command=item.command,
        category=item.category,
        sort_order=item.sort_order,
        created_at=item.created_at,
        updated_at=item.updated_at,
    )


async def list_snippets(db: AsyncSession) -> list[ShellSnippetOut]:
    stmt = select(ShellSnippet).order_by(ShellSnippet.sort_order.asc(), ShellSnippet.id.asc())
    rows = (await db.execute(stmt)).scalars().all()
    return [_snippet_to_out(row) for row in rows]


async def create_snippet(db: AsyncSession, body: ShellSnippetCreate) -> ShellSnippetOut:
    now = utc_now_naive()
    row = ShellSnippet(
        name=body.name,
        command=body.command,
        category=body.category,
        sort_order=body.sort_order,
        created_at=now,
        updated_at=now,
    )
    db.add(row)
    await db.commit()
    await db.refresh(row)
    return _snippet_to_out(row)


async def update_snippet(
    db: AsyncSession, snippet_id: int, body: ShellSnippetUpdate
) -> ShellSnippetOut:
    row = await db.get(ShellSnippet, snippet_id)
    if row is None:
        raise BizError(ErrorCode.RESOURCE_NOT_FOUND, "快捷命令不存在")
    if body.name is not None:
        cleaned = body.name.strip()
        if not cleaned:
            raise BizError(ErrorCode.PARAM_INVALID, "名称不能为空")
        row.name = cleaned
    if body.command is not None:
        cleaned = body.command.strip()
        if not cleaned:
            raise BizError(ErrorCode.PARAM_INVALID, "命令不能为空")
        row.command = cleaned
    if body.category is not None:
        cleaned = body.category.strip()
        if cleaned:
            row.category = cleaned
    if body.sort_order is not None:
        row.sort_order = body.sort_order
    row.updated_at = utc_now_naive()
    await db.commit()
    await db.refresh(row)
    return _snippet_to_out(row)


async def delete_snippet(db: AsyncSession, snippet_id: int) -> None:
    row = await db.get(ShellSnippet, snippet_id)
    if row is None:
        raise BizError(ErrorCode.RESOURCE_NOT_FOUND, "快捷命令不存在")
    await db.delete(row)
    await db.commit()
