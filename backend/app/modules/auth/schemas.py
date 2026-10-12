"""认证模块请求模型。"""

from __future__ import annotations

from typing import Any

from pydantic import BaseModel, Field

from app.modules.auth.password import MAX_PASSWORD_LENGTH

# 用户名：仅字母数字与 _ . -，避免后续用于 URL / 文件名时的转义问题
USERNAME_PATTERN = r"^[A-Za-z0-9_.-]+$"


class SetupRequest(BaseModel):
    username: str = Field(min_length=3, max_length=64, pattern=USERNAME_PATTERN)
    display_name: str = Field(min_length=1, max_length=64)
    # 强度规则放在 service 的 validate_password_strength 里，不写进 Field：
    # 那里能返回「为什么不行」的具体原因，而 pydantic 只会给一串英文约束描述。
    # 这里只挡长度上界，避免超长输入白跑一次 bcrypt。
    password: str = Field(min_length=1, max_length=MAX_PASSWORD_LENGTH)


class PasswordLoginRequest(BaseModel):
    """密码登录。单账号体系，不需要用户名。"""

    password: str = Field(min_length=1, max_length=MAX_PASSWORD_LENGTH)


class PasswordChangeRequest(BaseModel):
    """修改密码。

    已设密码的账号必须证明身份：给 ``current_password`` 或（已绑 TOTP 时）
    给 ``totp_code``。未设密码的账号（历史账号）可直接设置——会话本身已经
    证明了身份，再要求一个不存在的旧密码是死循环。
    """

    new_password: str = Field(min_length=1, max_length=MAX_PASSWORD_LENGTH)
    current_password: str | None = Field(default=None, max_length=MAX_PASSWORD_LENGTH)
    totp_code: str | None = Field(default=None, min_length=6, max_length=8)


class PasskeyRegisterFinishRequest(BaseModel):
    credential: dict[str, Any] = Field(description="浏览器 navigator.credentials.create 的结果")
    state: str = Field(min_length=1, description="register/begin 返回的挑战句柄")
    device_name: str = Field(default="", max_length=64, description="设备别名")


class PasskeyLoginFinishRequest(BaseModel):
    credential: dict[str, Any] = Field(description="浏览器 navigator.credentials.get 的结果")
    state: str = Field(min_length=1, description="login/begin 返回的挑战句柄")


class CredentialRenameRequest(BaseModel):
    name: str = Field(min_length=1, max_length=64)


class TotpConfirmRequest(BaseModel):
    code: str = Field(min_length=6, max_length=8, description="验证器 App 中的 6 位动态码")


class TotpVerifyRequest(BaseModel):
    pending_token: str = Field(min_length=1, description="login/finish 返回的第二因子令牌")
    code: str = Field(min_length=6, max_length=8)


class RecoveryVerifyRequest(BaseModel):
    pending_token: str = Field(min_length=1)
    code: str = Field(min_length=4, max_length=32, description="形如 XXXX-XXXX 的恢复码")
