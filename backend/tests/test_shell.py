"""后台远程终端（WebSSH）模块测试：主机书签 CRUD、TOFU 指纹与 Rust 网关一次性加密票据。"""

from __future__ import annotations

import base64
import json

import pytest
from cryptography.hazmat.primitives.ciphers.aead import AESGCM
from fastapi.testclient import TestClient
from sqlalchemy.ext.asyncio import AsyncSession

from app.modules.shell import service as shell_service
from app.modules.shell.schemas import SshHostCreate, SshTicketRequest
from tests.auth_helpers import setup_account

HOSTS = "/api/shell/hosts"
TICKET = "/api/shell/ticket"


def test_hosts_and_ticket_require_auth(client: TestClient) -> None:
    client.cookies.clear()
    assert client.get(HOSTS).status_code == 401
    assert client.post(TICKET, json={"host": "10.0.0.1", "username": "root"}).status_code == 401


def test_host_crud_and_fingerprint_lifecycle(client: TestClient) -> None:
    setup_account(client)

    created = client.post(
        HOSTS,
        json={
            "name": "生产服务器",
            "host": "10.0.0.10",
            "port": 2222,
            "username": "deploy",
            "auth_type": "password",
            "secret": "super-secret-pass",
        },
    )
    assert created.status_code == 201, created.text
    item = created.json()["data"]
    assert item["name"] == "生产服务器"
    assert item["port"] == 2222
    assert item["has_secret"] is True
    assert item["host_key_fingerprint"] is None
    assert "secret" not in item

    host_id = item["id"]

    # TOFU 固定指纹
    pinned = client.post(
        f"{HOSTS}/{host_id}/fingerprint",
        json={"fingerprint": "SHA256:abcdef1234567890"},
    )
    assert pinned.status_code == 200
    assert pinned.json()["data"]["host_key_fingerprint"] == "SHA256:abcdef1234567890"

    # 更换主机地址自动清除旧指纹
    moved = client.put(f"{HOSTS}/{host_id}", json={"host": "10.0.0.11"})
    assert moved.status_code == 200
    assert moved.json()["data"]["host_key_fingerprint"] is None
    assert moved.json()["data"]["has_secret"] is True

    # 手动重置指纹接口可用
    client.post(f"{HOSTS}/{host_id}/fingerprint", json={"fingerprint": "SHA256:newfp987654321"})
    cleared = client.delete(f"{HOSTS}/{host_id}/fingerprint")
    assert cleared.status_code == 200
    assert cleared.json()["data"]["host_key_fingerprint"] is None

    # 删除主机
    assert client.delete(f"{HOSTS}/{host_id}").status_code == 200
    assert client.get(HOSTS).json()["data"] == []


@pytest.mark.asyncio
async def test_issue_ticket_encrypts_payload_for_rust_gateway(db: AsyncSession) -> None:
    saved = await shell_service.create_host(
        db,
        SshHostCreate(
            name="测试机",
            host="192.168.1.50",
            port=22,
            username="root",
            auth_type="password",
            secret="db-stored-pw",
        ),
    )
    await shell_service.pin_fingerprint(db, saved.id, "SHA256:pinned-fp-test")

    issued = await shell_service.issue_ticket(
        db,
        SshTicketRequest(host_id=saved.id, cols=120, rows=36),
    )
    assert issued["ws_path"] == "/api/shell/ws"
    assert issued["expires_in"] == shell_service.TICKET_TTL_SECONDS

    # 用与 Rust 网关一致的密钥与 AES-256-GCM 格式解密校验
    token = issued["ticket"]
    padded = token + "=" * (-len(token) % 4)
    raw = base64.urlsafe_b64decode(padded)
    nonce, ct = raw[:12], raw[12:]
    plaintext = AESGCM(shell_service._ticket_aes_key()).decrypt(nonce, ct, None)
    data = json.loads(plaintext.decode("utf-8"))

    assert data["host"] == "192.168.1.50"
    assert data["username"] == "root"
    assert data["password"] == "db-stored-pw"
    assert data["expected_fingerprint"] == "SHA256:pinned-fp-test"
    assert data["host_id"] == saved.id
    assert data["cols"] == 120
    assert data["rows"] == 36
    assert data["jti"]


def test_reject_legacy_routing_and_omit_ticket_field(client: TestClient) -> None:
    setup_account(client)
    payload = {"host": "host.example.org", "username": "deploy", "password": "test"}
    res = client.post(TICKET, json={**payload, "jump_host_id": 1})
    assert res.status_code in (400, 422)
    ticket = client.post(TICKET, json=payload).json()["data"]["ticket"]
    data = base64.urlsafe_b64decode(ticket + "===")
    decoded = json.loads(
        AESGCM(shell_service._ticket_aes_key()).decrypt(data[:12], data[12:], None)
    )
    assert "jump" not in decoded
