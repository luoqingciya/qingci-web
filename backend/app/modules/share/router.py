"""生活分享模块路由（规划书第九章）。

P0 仅占位；实现在 P4「分享」阶段。
"""

from __future__ import annotations

from fastapi import APIRouter

router = APIRouter(prefix="/share", tags=["share"])

# P4 计划端点：
#   GET    /api/share/shares            时间线（分页）
#   POST   /api/share/shares            发布动态（后台）
#   PUT    /api/share/shares/{id}       更新（后台）
#   DELETE /api/share/shares/{id}       删除（后台）
#   POST   /api/share/shares/{id}/to-post   分享转博客草稿（桥接）
