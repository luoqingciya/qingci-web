"""认证模块路由（规划书第六章）。

P0 仅占位；实现在 P1「认证」阶段。
"""

from __future__ import annotations

from fastapi import APIRouter

router = APIRouter(prefix="/auth", tags=["auth"])

# P1 计划端点：
#   GET    /api/auth/setup/status      初始化状态（users 表是否为空）
#   POST   /api/auth/setup             创建单账号
#   POST   /api/auth/passkey/register/begin     Passkey 注册挑战
#   POST   /api/auth/passkey/register/finish    注册完成
#   POST   /api/auth/passkey/login/begin        登录挑战
#   POST   /api/auth/passkey/login/finish       登录完成
#   POST   /api/auth/totp/setup        绑定 TOTP
#   POST   /api/auth/totp/verify       校验 TOTP
#   POST   /api/auth/recovery/verify   使用恢复码
#   POST   /api/auth/recovery/regenerate 重新生成恢复码
#   POST   /api/auth/logout            登出
#   GET    /api/auth/me                当前会话信息
