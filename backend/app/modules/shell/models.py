"""远程终端（WebSSH）主机书签 ORM 模型。

凭据（密码 / 私钥 / 私钥口令）均使用 ``FERNET_KEY`` 加密后入库，
接口只返回 ``has_secret`` 布尔标记，永不明文回传前端。
"""

from __future__ import annotations

from datetime import datetime

from sqlalchemy import BigInteger, DateTime, ForeignKey, Integer, String, Text, text
from sqlalchemy.orm import Mapped, mapped_column

from app.core.database import Base


class SshHost(Base):
    """常用 SSH 主机配置。"""

    __tablename__ = "ssh_hosts"

    id: Mapped[int] = mapped_column(BigInteger, primary_key=True, autoincrement=True)
    name: Mapped[str] = mapped_column(String(100), nullable=False)
    group_name: Mapped[str] = mapped_column(
        String(40), nullable=False, default="默认", server_default=text("'默认'")
    )
    host: Mapped[str] = mapped_column(String(255), nullable=False)
    port: Mapped[int] = mapped_column(
        Integer, nullable=False, default=22, server_default=text("22")
    )
    username: Mapped[str] = mapped_column(
        String(100), nullable=False, default="root", server_default="root"
    )
    auth_type: Mapped[str] = mapped_column(
        String(16), nullable=False, default="password", server_default="password"
    )
    secret_encrypted: Mapped[str | None] = mapped_column(Text, nullable=True)
    passphrase_encrypted: Mapped[str | None] = mapped_column(Text, nullable=True)
    host_key_fingerprint: Mapped[str | None] = mapped_column(String(128), nullable=True)
    jump_host_id: Mapped[int | None] = mapped_column(
        BigInteger,
        ForeignKey("ssh_hosts.id", ondelete="SET NULL"),
        nullable=True,
    )
    created_at: Mapped[datetime] = mapped_column(DateTime, nullable=False)
    updated_at: Mapped[datetime] = mapped_column(DateTime, nullable=False, index=True)


class ShellSnippet(Base):
    """远程终端常用快捷命令片段（持久化入库，支持跨设备同步与备份）。"""

    __tablename__ = "shell_snippets"

    id: Mapped[int] = mapped_column(BigInteger, primary_key=True, autoincrement=True)
    name: Mapped[str] = mapped_column(String(80), nullable=False)
    command: Mapped[str] = mapped_column(Text, nullable=False)
    category: Mapped[str] = mapped_column(
        String(40), nullable=False, default="自定义", server_default=text("'自定义'")
    )
    sort_order: Mapped[int] = mapped_column(
        Integer, nullable=False, default=0, server_default=text("0")
    )
    created_at: Mapped[datetime] = mapped_column(DateTime, nullable=False)
    updated_at: Mapped[datetime] = mapped_column(DateTime, nullable=False)
