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
    SmallInteger,
    String,
    UniqueConstraint,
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
    # 「单账号站」用库级唯一约束钉死：所有行这一列都是 1，第二行插不进来。
    # 只靠应用层的「先 count 再 insert」在并发下必然漏。
    __table_args__ = (UniqueConstraint("singleton", name="uq_users_singleton"),)

    id: Mapped[int] = mapped_column(BigInteger, primary_key=True, autoincrement=True)
    #: 恒为 1，仅用于唯一约束（MySQL 没有「只允许一行」的语法糖）
    singleton: Mapped[int] = mapped_column(
        SmallInteger, nullable=False, default=1, server_default=text("1")
    )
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
    # 最近一次成功校验所用的时间片（TOTP 30 秒一格）。用于拒绝同一验证码的重放：
    # 没有它，截获一次动态码就能在 valid_window 的 90 秒内反复签发会话。
    last_used_timestep: Mapped[int | None] = mapped_column(BigInteger)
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


class PasskeyChallenge(Base):
    """WebAuthn 挑战的一次性消费记录。

    挑战本身由 ``StatelessChallengeStore`` 以签名令牌承载（跨 worker 可用），
    但签名令牌**无法标记已用**：该库的进程内去重只在单实例内有效，
    ``--workers 2`` 时截获的 ``{state, credential}`` 可以在另一个进程上重放，
    直到令牌过期（5 分钟）。同步型 Passkey（iCloud / Google / Windows Hello）
    的 ``sign_count`` 恒为 0，计数器检查也拦不住。

    因此这里落一行「已签发的句柄摘要」，``consume`` 用条件 UPDATE 原子置位——
    跨进程、跨重启都只有第一次能成功。
    """

    __tablename__ = "passkey_challenges"
    __table_args__ = (UniqueConstraint("challenge_hash", name="uq_passkey_challenges_hash"),)

    id: Mapped[int] = mapped_column(BigInteger, primary_key=True, autoincrement=True)
    #: 句柄（签名令牌）的 SHA-256 十六进制摘要；句柄本身很长，用定长摘要做唯一键
    challenge_hash: Mapped[str] = mapped_column(String(64), nullable=False)
    expires_at: Mapped[datetime] = mapped_column(DateTime, nullable=False, index=True)
    used: Mapped[bool] = mapped_column(
        Boolean, nullable=False, default=False, server_default=text("0")
    )
    created_at: Mapped[datetime] = mapped_column(DateTime, nullable=False)


class PendingSecondFactor(Base):
    """第二因子中间态令牌的一次性消费与防爆破记录。

    密码通过但尚未完成 2FA（TOTP 或恢复码）时签发 ``pending_token``。
    仅靠无状态 HMAC 令牌无法限制单个令牌的尝试次数或阻止成功后的重放，
    因此入库记录摘要、尝试次数与已用标记。
    """

    __tablename__ = "pending_2fa_tokens"

    id: Mapped[int] = mapped_column(BigInteger, primary_key=True, autoincrement=True)
    user_id: Mapped[int] = mapped_column(
        BigInteger, ForeignKey("users.id", ondelete="CASCADE"), nullable=False, index=True
    )
    token_hash: Mapped[str] = mapped_column(String(64), unique=True, nullable=False)
    attempts: Mapped[int] = mapped_column(
        Integer, nullable=False, default=0, server_default=text("0")
    )
    used: Mapped[bool] = mapped_column(
        Boolean, nullable=False, default=False, server_default=text("0")
    )
    expires_at: Mapped[datetime] = mapped_column(DateTime, nullable=False, index=True)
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
    # 过期清理与每次鉴权都按时间列过滤，缺索引会退化成全表扫描
    expires_at: Mapped[datetime] = mapped_column(DateTime, nullable=False, index=True)
    created_at: Mapped[datetime] = mapped_column(DateTime, nullable=False)
    # 设备信息：三者都可空，以兼容加字段之前就已存在的会话行
    user_agent: Mapped[str | None] = mapped_column(String(400))
    ip_address: Mapped[str | None] = mapped_column(String(64))
    last_seen_at: Mapped[datetime | None] = mapped_column(DateTime)


class LoginIpWindow(Base):
    """只记录失败的登录来源，不随业务备份一起迁移。"""

    __tablename__ = "login_ip_windows"

    ip_address: Mapped[str] = mapped_column(String(45), primary_key=True)
    failures: Mapped[int] = mapped_column(Integer, nullable=False)
    expires_at: Mapped[datetime] = mapped_column(DateTime, nullable=False, index=True)
    blocked_at: Mapped[datetime | None] = mapped_column(DateTime)
    reason: Mapped[str | None] = mapped_column(String(160))


class LoginRateBucket(Base):
    """跨 worker 共享的登录限流状态。"""

    __tablename__ = "login_rate_buckets"

    ip_address: Mapped[str] = mapped_column(String(45), primary_key=True)
    next_ms: Mapped[int] = mapped_column(BigInteger, nullable=False, index=True)
