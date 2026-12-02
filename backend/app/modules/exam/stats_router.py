"""统计分析与导出路由（规划书 11.7 / 11.8）。

与监控路由分开：监控是「考试进行中」的实时数据，统计与导出是「考完之后」的分析结果，
两者的生命周期与访问时机不同。

**导出接口不套统一响应格式**：它们直接返回文件字节流，浏览器用 `<a href>` 或
`window.open` 下载即可（同源请求自动带上会话 Cookie）。这与题目/名单模板下载一致；
若套上 `{code, message, data}` 信封，浏览器就只会把 JSON 当文件存下来。
"""

from __future__ import annotations

import asyncio
from typing import Any

from fastapi import APIRouter
from fastapi.responses import Response

from app.core.config import settings
from app.core.response import ok
from app.modules.auth.dependencies import CurrentUser, DbSession
from app.modules.exam import export, stats_service

router = APIRouter(tags=["exam"])


def _attachment(filename: str, content: bytes, media_type: str) -> Response:
    """构造带中文文件名的下载响应。

    ``filename*`` 用 RFC 5987 编码，否则中文标题会变成乱码或被截断。
    """
    from urllib.parse import quote

    quoted = quote(filename)
    return Response(
        content,
        media_type=media_type,
        headers={
            "Content-Disposition": f"attachment; filename*=UTF-8''{quoted}",
            # 导出是即时快照，不缓存，避免下载到上一次的结果
            "Cache-Control": "no-store",
        },
    )


def _slug(title: str) -> str:
    """文件名里只保留安全字符，避免标题里的 / 等破坏 Content-Disposition。"""
    cleaned = "".join(ch for ch in title if ch not in '\\/:*?"<>|\r\n\t').strip()
    return cleaned[:60] or "exam"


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


# ---------------- 导出（规划书 11.8） ----------------


@router.get("/exams/{exam_id}/export/xlsx", summary="导出 Excel（总成绩/题目/知识点/行为异常）")
async def export_excel(
    exam_id: int,
    user: CurrentUser,
    db: DbSession,
) -> Response:
    payload = await stats_service.get_full_export(db, exam_id)
    # openpyxl 生成整本工作簿是纯 CPU 的同步调用；一场 100 人的考试要几百毫秒，
    # 直接在事件循环里跑会把同 worker 上的其它请求一起挂起。
    content = await asyncio.to_thread(export.build_workbook, payload, site_url=settings.site_url)
    return _attachment(
        f"{_slug(payload['exam']['title'])}-成绩统计.xlsx", content, export.XLSX_MIME
    )


@router.get("/exams/{exam_id}/export/csv", summary="导出总成绩单 CSV")
async def export_csv(
    exam_id: int,
    user: CurrentUser,
    db: DbSession,
) -> Response:
    payload = await stats_service.get_full_export(db, exam_id)
    content = export.build_scores_csv(payload)
    return _attachment(f"{_slug(payload['exam']['title'])}-总成绩.csv", content, export.CSV_MIME)


@router.get("/exams/{exam_id}/export/json", summary="导出完整原始数据 JSON")
async def export_json(
    exam_id: int,
    user: CurrentUser,
    db: DbSession,
) -> Response:
    payload = await stats_service.get_full_export(db, exam_id)
    content = export.build_json(payload)
    return _attachment(
        f"{_slug(payload['exam']['title'])}-原始数据.json", content, export.JSON_MIME
    )


@router.get("/exams/{exam_id}/report/{submission_id}/pdf", summary="导出单人成绩报告 PDF")
async def export_report_pdf(
    exam_id: int,
    submission_id: int,
    user: CurrentUser,
    db: DbSession,
) -> Response:
    report = await stats_service.get_student_report(db, exam_id, submission_id)
    # reportlab 绘制 PDF 同样是同步重活（含手绘雷达图）
    content = await asyncio.to_thread(export.build_report_pdf, report, site_url=settings.site_url)
    name = f"{_slug(report['name'])}-{report['student_no']}-成绩报告.pdf"
    return _attachment(name, content, export.PDF_MIME)
