"""认证模块请求模型。"""

from __future__ import annotations

from typing import Any

from pydantic import BaseModel, Field

# 用户名：仅字母数字与 _ . -，避免后续用于 URL / 文件名时的转义问题
USERNAME_PATTERN = r"^[A-Za-z0-9_.-]+$"


class SetupRequest(BaseModel):
    username: str = Field(min_length=3, max_length=64, pattern=USERNAME_PATTERN)
    display_name: str = Field(min_length=1, max_length=64)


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
