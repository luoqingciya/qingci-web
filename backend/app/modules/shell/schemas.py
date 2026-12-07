"""远程终端（WebSSH）请求与响应模型。"""

from __future__ import annotations

from datetime import datetime
from typing import Literal

from pydantic import BaseModel, Field, field_validator

AuthType = Literal["password", "key"]


def _clean_text(value: str) -> str:
    return value.strip()


class SshHostCreate(BaseModel):
    """新建 SSH 主机书签。"""

    name: str = Field(..., min_length=1, max_length=100)
    host: str = Field(..., min_length=1, max_length=255)
    port: int = Field(22, ge=1, le=65535)
    username: str = Field("root", min_length=1, max_length=100)
    auth_type: AuthType = "password"
    secret: str | None = Field(None, max_length=16384)
    passphrase: str | None = Field(None, max_length=512)
    jump_host_id: int | None = None

    @field_validator("name", "host", "username")
    @classmethod
    def _strip_required(cls, value: str) -> str:
        cleaned = _clean_text(value)
        if not cleaned:
            raise ValueError("不能为空")
        return cleaned


class SshHostUpdate(BaseModel):
    """更新 SSH 主机书签。secret/passphrase 传 None 表示保持原值，传空串表示清除。"""

    name: str | None = Field(None, min_length=1, max_length=100)
    host: str | None = Field(None, min_length=1, max_length=255)
    port: int | None = Field(None, ge=1, le=65535)
    username: str | None = Field(None, min_length=1, max_length=100)
    auth_type: AuthType | None = None
    secret: str | None = Field(None, max_length=16384)
    passphrase: str | None = Field(None, max_length=512)
    jump_host_id: int | None = None

    @field_validator("name", "host", "username")
    @classmethod
    def _strip_optional(cls, value: str | None) -> str | None:
        if value is None:
            return None
        cleaned = _clean_text(value)
        if not cleaned:
            raise ValueError("不能为空")
        return cleaned


class SshHostOut(BaseModel):
    """主机书签响应（不包含明文凭据）。"""

    id: int
    name: str
    host: str
    port: int
    username: str
    auth_type: str
    has_secret: bool
    has_passphrase: bool
    host_key_fingerprint: str | None
    jump_host_id: int | None
    created_at: datetime
    updated_at: datetime


class SshTicketRequest(BaseModel):
    """签发 Rust WebSSH 一次性连接票据的请求。"""

    host_id: int | None = None
    jump_host_id: int | None = None
    host: str | None = Field(None, max_length=255)
    port: int | None = Field(None, ge=1, le=65535)
    username: str | None = Field(None, max_length=100)
    auth_type: AuthType | None = None
    password: str | None = Field(None, max_length=4096)
    private_key: str | None = Field(None, max_length=16384)
    passphrase: str | None = Field(None, max_length=512)
    cols: int = Field(100, ge=20, le=400)
    rows: int = Field(30, ge=5, le=200)


class SshFingerprintPin(BaseModel):
    """TOFU 首次信任后固定目标主机公钥指纹（SHA256:...）。"""

    fingerprint: str = Field(..., min_length=8, max_length=128)
