"""安全工具。

- 会话 token 只存 SHA-256 哈希入库（规划书 6.4）；
- 无状态签名令牌用于短期中间态凭证（如 Passkey 已通过、TOTP 待校验的挂起令牌）；
- ``derive_subkey`` 提供用途隔离的密钥派生，避免同一把 SECRET_KEY 被多用途复用。
"""

from __future__ import annotations

import base64
import hashlib
import hmac
import json
import secrets
import time
from typing import Any

# 会话 Cookie 名称
SESSION_COOKIE_NAME = "qingci_session"

# 无状态令牌默认有效期（秒）
DEFAULT_TOKEN_TTL = 300


def sha256_hex(value: str) -> str:
    """SHA-256 十六进制摘要。会话 token 以该形式入库（规划书 6.4）。"""
    return hashlib.sha256(value.encode("utf-8")).hexdigest()


def generate_token(length: int = 32) -> str:
    """生成 URL 安全的随机 token。"""
    return secrets.token_urlsafe(length)


def _b64url_encode(raw: bytes) -> str:
    return base64.urlsafe_b64encode(raw).rstrip(b"=").decode("ascii")


def _b64url_decode(value: str) -> bytes:
    padding = "=" * (-len(value) % 4)
    return base64.urlsafe_b64decode(value + padding)


def sign_payload(
    payload: dict[str, Any],
    secret: str,
    *,
    ttl_seconds: int = DEFAULT_TOKEN_TTL,
) -> str:
    """把 payload 序列化后 HMAC-SHA256 签名，返回 ``body.signature``。

    用于无状态、短期的中间态令牌，不落库、不依赖进程内存，
    因此多 worker 部署下依然有效。
    """
    body = {"exp": int(time.time()) + ttl_seconds, **payload}
    raw = json.dumps(body, separators=(",", ":"), sort_keys=True).encode("utf-8")
    signature = hmac.new(secret.encode("utf-8"), raw, hashlib.sha256).digest()
    return f"{_b64url_encode(raw)}.{_b64url_encode(signature)}"


def verify_payload(token: str, secret: str) -> dict[str, Any] | None:
    """校验签名与有效期。无效、被篡改或已过期时返回 ``None``。"""
    try:
        body_part, signature_part = token.split(".", 1)
        raw = _b64url_decode(body_part)
        signature = _b64url_decode(signature_part)
    except (ValueError, AttributeError):
        return None

    expected = hmac.new(secret.encode("utf-8"), raw, hashlib.sha256).digest()
    if not hmac.compare_digest(signature, expected):
        return None

    try:
        payload: dict[str, Any] = json.loads(raw)
    except json.JSONDecodeError:
        return None

    if int(payload.get("exp", 0)) < int(time.time()):
        return None
    return payload


def derive_subkey(secret: str, purpose: str) -> str:
    """由主密钥派生用途隔离的子密钥。

    避免同一把 ``SECRET_KEY`` 直接复用于多个用途（会话签名、Passkey 挑战签名、
    挂起令牌签名），且无需新增环境变量。
    """
    return hmac.new(secret.encode("utf-8"), purpose.encode("utf-8"), hashlib.sha256).hexdigest()
