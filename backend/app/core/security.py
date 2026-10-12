"""安全工具。

P0 仅提供与框架无关的基础工具；Passkey / TOTP / 会话签发的完整实现属 P1 认证阶段。
"""

from __future__ import annotations

import hashlib
import secrets

# 会话 Cookie 名称
SESSION_COOKIE_NAME = "qingci_session"


def sha256_hex(value: str) -> str:
    """SHA-256 十六进制摘要。会话 token 以该形式入库（规划书 6.4）。"""
    return hashlib.sha256(value.encode("utf-8")).hexdigest()


def generate_token(length: int = 32) -> str:
    """生成 URL 安全的随机 token。"""
    return secrets.token_urlsafe(length)
