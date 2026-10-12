"""首页模块路由（规划书 7.3）。

P0 仅占位；实现在 P2「首页与站点设置」阶段。
"""

from __future__ import annotations

from fastapi import APIRouter

router = APIRouter(prefix="/home", tags=["home"])

# P2 计划端点：
#   GET  /api/home/config   获取站点配置（公开）
#   PUT  /api/home/config   更新站点配置（后台）
#   GET  /api/home/about    关于内容（公开）
