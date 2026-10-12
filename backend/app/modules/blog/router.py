"""博客模块路由（规划书第八章）。

P0 仅占位；实现在 P3「博客」阶段。
"""

from __future__ import annotations

from fastapi import APIRouter

router = APIRouter(prefix="/blog", tags=["blog"])

# P3 计划端点：
#   GET    /api/blog/posts              文章列表（分页、分类/标签过滤）
#   GET    /api/blog/posts/{slug}       文章详情
#   POST   /api/blog/posts              新建（后台）
#   PUT    /api/blog/posts/{id}         更新（后台）
#   DELETE /api/blog/posts/{id}         删除（后台）
#   POST   /api/blog/posts/{id}/publish 发布 / 转草稿
#   GET    /api/blog/categories         分类列表
#   GET    /api/blog/tags               标签列表
#   GET    /api/blog/archive            按年份归档
#   GET    /api/blog/feed               RSS
