"""认证模块 ORM 模型（规划书 5.1）。

设计说明：

- ``credential_id`` 必须用 ``VARBINARY(255)`` 而非 ``BLOB``：MySQL 对 BLOB/TEXT
  列的索引要求前缀长度，直接建 UNIQUE 索引会失败；
- ``sessions`` 只存 token 的 SHA-256 哈希，明文仅存在于客户端 Cookie；
- ``totp_secrets.secret_encrypted`` 用 Fernet 加密后入库；
- 不使用 ORM relationship：全异步场景下隐式懒加载会抛 ``MissingGreenlet``，
  关联数据一律显式查询。
"""

from __future__ import annotations

from datetime import datetime

from sqlalchemy import (
    BigInteger,
    Boolean,
    DateTime,
    ForeignKey,
    Integer,
    LargeBinary,
    String,
    text,
)
from sqlalchemy.dialects.mysql import VARBINARY
from sqlalchemy.orm import Mapped, mapped_column

from app.core.database import Base


class User(Base):
    """单账号体系的唯一账号。

    ``password_hash`` 可空：本项目的密码是「第一条腿」，但历史账号（以及
    刻意只用 Passkey 的场景）可能没有。为空时密码登录直接拒绝并提示改用
    Passkey —— 比在迁移里塞一个假哈希诚实得多。
    """

    __tablename__ = "users"

    id: Mapped[int] = mapped_column(BigInteger, primary_key=True, autoincrement=True)
    username: Mapped[str] = mapped_column(String(64), unique=True, nullable=False)
    display_name: Mapped[str] = mapped_column(String(64), nullable=False)
    password_hash: Mapped[str | None] = mapped_column(String(255))
    # 连续失败次数与锁定截止时间。放数据库而不是进程内存：
    # manager.sh 以 --workers 2 启动，进程内计数等于把爆破次数翻倍。
    # server_default 与迁移保持一致，否则 alembic check 会报模型与库有差异。
    failed_login_count: Mapped[int] = mapped_column(
        Integer, nullable=False, default=0, server_default=text("0")
    )
    locked_until: Mapped[datetime | None] = mapped_column(DateTime)
    password_changed_at: Mapped[datetime | None] = mapped_column(DateTime)
    created_at: Mapped[datetime] = mapped_column(DateTime, nullable=False)


class PasskeyCredential(Base):
    """已注册的 Passkey。

    字段为规划书 5.1 的超集：额外保存 WebAuthn 校验所需的
    ``aaguid`` / ``backup_*`` / ``is_discoverable`` / ``attestation_fmt`` /
    ``last_used_at``，否则这些信息会在注册校验后丢失。
    """

    __tablename__ = "passkey_credentials"

    id: Mapped[int] = mapped_column(BigInteger, primary_key=True, autoincrement=True)
    user_id: Mapped[int] = mapped_column(
        BigInteger, ForeignKey("users.id", ondelete="CASCADE"), nullable=False, index=True
    )
    credential_id: Mapped[bytes] = mapped_column(VARBINARY(255), unique=True, nullable=False)
    public_key: Mapped[bytes] = mapped_column(LargeBinary, nullable=False)
    sign_count: Mapped[int] = mapped_column(Integer, nullable=False, default=0)
    transports: Mapped[str | None] = mapped_column(String(255))
    name: Mapped[str] = mapped_column(String(64), nullable=False, default="")
    aaguid: Mapped[bytes | None] = mapped_column(LargeBinary(16))
    backup_eligible: Mapped[bool] = mapped_column(Boolean, nullable=False, default=False)
    backup_state: Mapped[bool] = mapped_column(Boolean, nullable=False, default=False)
    is_discoverable: Mapped[bool] = mapped_column(Boolean, nullable=False, default=False)
    attestation_fmt: Mapped[str | None] = mapped_column(String(32))
    created_at: Mapped[datetime] = mapped_column(DateTime, nullable=False)
    last_used_at: Mapped[datetime | None] = mapped_column(DateTime)


class TotpSecret(Base):
    """TOTP 绑定信息，secret 用 Fernet 加密后存储。"""

    __tablename__ = "totp_secrets"

    id: Mapped[int] = mapped_column(BigInteger, primary_key=True, autoincrement=True)
    user_id: Mapped[int] = mapped_column(
        BigInteger, ForeignKey("users.id", ondelete="CASCADE"), nullable=False, index=True
    )
    secret_encrypted: Mapped[bytes] = mapped_column(VARBINARY(255), nullable=False)
    confirmed: Mapped[bool] = mapped_column(Boolean, nullable=False, default=False)
    created_at: Mapped[datetime] = mapped_column(DateTime, nullable=False)


class RecoveryCode(Base):
    """恢复码，仅存 bcrypt 哈希，明文只在生成时返回一次。"""

    __tablename__ = "recovery_codes"

    id: Mapped[int] = mapped_column(BigInteger, primary_key=True, autoincrement=True)
    user_id: Mapped[int] = mapped_column(
        BigInteger, ForeignKey("users.id", ondelete="CASCADE"), nullable=False, index=True
    )
    code_hash: Mapped[str] = mapped_column(String(128), nullable=False)
    used: Mapped[bool] = mapped_column(Boolean, nullable=False, default=False)
    used_at: Mapped[datetime | None] = mapped_column(DateTime)
    created_at: Mapped[datetime] = mapped_column(DateTime, nullable=False)


class Session(Base):
    """登录会话。库内只存 token 的 SHA-256 哈希。

    带上设备信息（UA / IP）是为了在后台「安全设置」里能列出来辨认——单账号站也有
    多设备登录的场景（电脑 + 手机），需要能单独踢掉其中一台。
    """

    __tablename__ = "sessions"

    id: Mapped[int] = mapped_column(BigInteger, primary_key=True, autoincrement=True)
    user_id: Mapped[int] = mapped_column(
        BigInteger, ForeignKey("users.id", ondelete="CASCADE"), nullable=False, index=True
    )
    token_hash: Mapped[str] = mapped_column(String(128), unique=True, nullable=False)
    expires_at: Mapped[datetime] = mapped_column(DateTime, nullable=False)
    created_at: Mapped[datetime] = mapped_column(DateTime, nullable=False)
    # 设备信息：三者都可空，以兼容加字段之前就已存在的会话行
    user_agent: Mapped[str | None] = mapped_column(String(400))
    ip_address: Mapped[str | None] = mapped_column(String(64))
    last_seen_at: Mapped[datetime | None] = mapped_column(DateTime)
