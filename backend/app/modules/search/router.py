"""搜索模块路由（规划书第十二章）。

P0 仅占位；实现在 P8「搜索」阶段。
"""

from __future__ import annotations

from fastapi import APIRouter

router = APIRouter(prefix="/search", tags=["search"])

# P8 计划端点：
#   GET    /api/search          聚合搜索，?q=xxx&type=post|question
#   POST   /api/search/rebuild  全量重建索引（后台）
