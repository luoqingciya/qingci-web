"""上传模块路由（规划书 3.4）。

P0 仅占位；实现在 P3「博客」阶段（首个使用场景为封面图）。
"""

from __future__ import annotations

from fastapi import APIRouter

router = APIRouter(prefix="/upload", tags=["upload"])

# 计划端点：
#   POST   /api/upload                统一上传入口，multipart/form-data：file + scene
#
# scene 取值：blog_cover / blog_image / share_image / beian_icon / exam_import / proctor_snapshot
