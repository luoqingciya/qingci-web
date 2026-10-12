"""监控模块路由（规划书 11.5 / 11.6）。

拆成独立模块而不是塞进 ``router.py``：监控同时含「公开（凭 token）上报」与
「需登录（后台面板）」两组端点，且 P7b 还会继续往这里加统计与导出。

抓拍文件的访问刻意**不经** ``/uploads`` 静态目录，而是走
``GET /proctor/snapshots/{id}/file``：考生屏幕内容必须鉴权后才能看。
"""

from __future__ import annotations

from typing import Annotated, Any

from fastapi import APIRouter, File, Form, Request, UploadFile
from fastapi.responses import FileResponse

from app.core.response import ok
from app.core.utils import resolve_client_ip
from app.modules.auth.dependencies import CurrentUser, DbSession
from app.modules.exam import proctor_service
from app.modules.exam.proctor_schemas import ClientInfoRequest, ProctorEventsRequest

router = APIRouter(tags=["exam"])


def _client_ip(request: Request) -> str | None:
    """从代理头取真实 IP（规划书 11.6）。"""
    return resolve_client_ip(
        request.headers,
        request.client.host if request.client else None,
    )


# ---------------- 考生端上报（公开，凭 token） ----------------


@router.post("/take/{token}/client-info", summary="上报考试环境信息")
async def report_client_info(
    token: str,
    body: ClientInfoRequest,
    request: Request,
    db: DbSession,
) -> dict[str, Any]:
    return ok(
        await proctor_service.report_client_info(
            db,
            token,
            body,
            ip=_client_ip(request),
            user_agent=request.headers.get("user-agent"),
        )
    )


@router.post("/take/{token}/events", summary="批量上报监考事件（切屏 / 心跳）")
async def report_events(
    token: str,
    body: ProctorEventsRequest,
    request: Request,
    db: DbSession,
) -> dict[str, Any]:
    return ok(await proctor_service.report_events(db, token, body, ip=_client_ip(request)))


@router.post("/take/{token}/snapshot", status_code=201, summary="上传屏幕抓拍")
async def upload_snapshot(
    token: str,
    request: Request,
    db: DbSession,
    file: Annotated[UploadFile, File(description="抓拍图片（jpeg/png/webp）")],
    submission_token: Annotated[str, Form(description="答卷凭证")],
    reason: Annotated[str, Form(description="first / interval / tab_hidden")] = "interval",
) -> dict[str, Any]:
    return ok(
        await proctor_service.save_snapshot(
            db,
            token,
            file,
            submission_token=submission_token,
            ip=_client_ip(request),
            reason=reason,
        )
    )


# ---------------- 后台面板（需登录） ----------------


@router.get("/exams/{exam_id}/monitor", summary="实时监控面板数据")
async def get_monitor_overview(
    exam_id: int,
    user: CurrentUser,
    db: DbSession,
) -> dict[str, Any]:
    return ok(await proctor_service.get_monitor_overview(db, exam_id))


@router.get("/submissions/{submission_id}/snapshots", summary="某份答卷的抓拍列表")
async def list_submission_snapshots(
    submission_id: int,
    user: CurrentUser,
    db: DbSession,
) -> dict[str, Any]:
    return ok(await proctor_service.list_submission_snapshots(db, submission_id))


@router.get("/proctor/snapshots/{snapshot_id}/file", summary="取抓拍图片（需登录）")
async def get_snapshot_file(
    snapshot_id: int,
    user: CurrentUser,
    db: DbSession,
) -> FileResponse:
    path = await proctor_service.get_snapshot_file(db, snapshot_id)
    return FileResponse(
        path,
        media_type="image/webp",
        headers={"Cache-Control": "private, max-age=300"},
    )
