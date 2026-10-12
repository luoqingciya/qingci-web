"""统计分析路由（规划书 11.7）。

与监控路由分开：监控是「考试进行中」的实时数据，统计是「考完之后」的分析结果，
两者的生命周期与访问时机不同。导出（11.8）也归到这里。
"""

from __future__ import annotations

from typing import Any

from fastapi import APIRouter

from app.core.response import ok
from app.modules.auth.dependencies import CurrentUser, DbSession
from app.modules.exam import stats_service

router = APIRouter(tags=["exam"])


@router.get("/exams/{exam_id}/stats", summary="单场考试统计分析")
async def get_exam_statistics(
    exam_id: int,
    user: CurrentUser,
    db: DbSession,
) -> dict[str, Any]:
    return ok(await stats_service.get_exam_statistics(db, exam_id))


@router.get("/exams/{exam_id}/report/{submission_id}", summary="单考生成绩报告")
async def get_student_report(
    exam_id: int,
    submission_id: int,
    user: CurrentUser,
    db: DbSession,
) -> dict[str, Any]:
    return ok(await stats_service.get_student_report(db, exam_id, submission_id))
