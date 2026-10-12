"""上传模块路由（规划书 3.4）。

当前所有场景都要求已登录（博客封面/内嵌图、备案图标）。
``proctor_snapshot``（P7）需要按考试 token 鉴权而非会话，届时单独开一条路由。
"""

from __future__ import annotations

from typing import Annotated, Any

from fastapi import APIRouter, File, Form, UploadFile

from app.core.response import ok
from app.modules.auth.dependencies import CurrentUser
from app.modules.upload import service

router = APIRouter(prefix="/upload", tags=["upload"])


@router.post("", summary="统一上传入口（需登录）")
async def upload_file(
    user: CurrentUser,
    file: Annotated[UploadFile, File(description="待上传文件")],
    scene: Annotated[str, Form(description="上传场景，见规划书 3.4")],
) -> dict[str, Any]:
    return ok(await service.save_upload(scene=scene, upload=file))
