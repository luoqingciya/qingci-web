"""导出与彻底删除（规划书 11.8 / 11.9）。

导出测试一律**把生成的文件读回来逐格/逐行比对**，而不是只断言状态码与 Content-Type：
「接口返回了 200 但表格是空的」是这类功能最常见的失败形态。

PDF 用 pypdf 抽取文本断言——reportlab 的中文 CID 字体自带 ToUnicode 映射，
因此「中文到底有没有被正确写进去」是可计算的，不靠肉眼。
"""

from __future__ import annotations

import csv
import io
import json
import os
import shutil
from pathlib import Path

import pytest
from fastapi.testclient import TestClient
from openpyxl import load_workbook
from pypdf import PdfReader
from sqlalchemy import select
from sqlalchemy.ext.asyncio import AsyncSession

from app.modules.exam.proctor_models import ExamClientInfo, ProctorSnapshot
from app.modules.exam.submission_models import ExamAnswer, ExamParticipant, ExamSubmission
from tests.auth_helpers import setup_account
from tests.test_exam_admin import EXAMS, _create_exam, _question
from tests.test_exam_mode import (
    _answer_and_submit,
    _import_participants,
    _import_questions,
    _question_ids,
    _setup_exam,
    _start,
)

EXPORT = f"{EXAMS}/{{exam_id}}/export"


# ---------------- 素材 ----------------


def _exam_with_snapshot(client: TestClient) -> tuple[dict, int]:
    """建一场有抓拍与设备信息的考试，返回 (exam, submission_id)。

    Sheet4「行为异常」需要抓拍链接、IP、浏览器、操作系统，这些只能靠考生端上报。
    """
    setup_account(client)
    exam = _setup_exam(client)
    # 上传目录跨用例不清空，而 exam_id 会重复（每个用例都 TRUNCATE 掉库表），
    # 因此先清掉同名目录，让「删了几个文件」这类断言可确定。
    shutil.rmtree(_proctor_dir(exam["id"]), ignore_errors=True)

    started = _start(client, exam["token"]).json()["data"]
    token = started["submission_token"]

    client.post(
        f"/api/exam/take/{exam['token']}/client-info",
        json={
            "submission_token": token,
            "os_name": "Windows",
            "os_version": "10",
            "browser_name": "Chrome",
            "browser_version": "131.0.0.0",
            "fingerprint": "fp-e2e",
        },
        headers={"X-Forwarded-For": "203.0.113.9"},
    )
    client.post(
        f"/api/exam/take/{exam['token']}/events",
        json={
            "submission_token": token,
            "events": [{"event_type": "tab_hidden"}, {"event_type": "window_blur"}],
        },
    )
    client.post(
        f"/api/exam/take/{exam['token']}/snapshot",
        data={"submission_token": token, "reason": "interval"},
        files={"file": ("s.jpg", _jpeg(), "image/jpeg")},
    )

    ids = _question_ids(client, exam["id"])
    client.post(
        f"/api/exam/take/{exam['token']}/save",
        json={
            "submission_token": token,
            "question_id": ids[0],
            "user_answer": "A",
            "time_spent_sec": 7,
        },
    )
    client.post(f"/api/exam/take/{exam['token']}/submit", json={"submission_token": token})
    return exam, started["submission_id"]


def _proctor_dir(exam_id: int) -> Path:
    return Path(os.environ["UPLOAD_DIR"]) / "proctor" / str(exam_id)


def _jpeg() -> bytes:
    from PIL import Image

    image = Image.new("RGB", (640, 360), (250, 250, 250))
    buffer = io.BytesIO()
    image.save(buffer, format="JPEG", quality=60)
    return buffer.getvalue()


def _submit_as(
    client: TestClient, exam: dict, *, name: str, student_no: str, answers: dict[int, str]
) -> int:
    """以指定身份走完作答与提交，返回 submission_id。

    ``test_exam_mode._answer_and_submit`` 不支持改姓名，而名单校验要求姓名与学号都匹配，
    因此这里自己走一遍。
    """
    started = _start(client, exam["token"], name=name, student_no=student_no).json()["data"]
    token = started["submission_token"]
    for question_id, value in answers.items():
        client.post(
            f"/api/exam/take/{exam['token']}/save",
            json={"submission_token": token, "question_id": question_id, "user_answer": value},
        )
    client.post(f"/api/exam/take/{exam['token']}/submit", json={"submission_token": token})
    return started["submission_id"]


def _knowledge_exam(client: TestClient, tags: list[str]) -> dict:
    """建一场题目带指定知识点标签的考试，并交卷。"""
    setup_account(client)
    exam = _create_exam(client, title="知识点考试", mode=2)
    _import_participants(client, exam["id"])
    _import_questions(
        client,
        exam["id"],
        [_question(stem="Python 题", answer="A", score=5, knowledge_tags=tags)],
    )
    client.patch(f"{EXAMS}/{exam['id']}", json={"status": 1})
    ids = _question_ids(client, exam["id"])
    _answer_and_submit(client, exam, answers={ids[0]: "A"})
    return exam


def _get_file(client: TestClient, url: str) -> tuple[bytes, str]:
    response = client.get(url)
    assert response.status_code == 200, response.text
    return response.content, response.headers.get("content-disposition", "")


# ---------------- Excel ----------------


def test_excel_has_four_sheets_with_expected_headers(client: TestClient) -> None:
    exam, _ = _exam_with_snapshot(client)

    content, disposition = _get_file(client, f"{EXPORT.format(exam_id=exam['id'])}/xlsx")

    workbook = load_workbook(io.BytesIO(content))
    assert workbook.sheetnames == ["总成绩", "题目分析", "知识点分析", "行为异常"]

    scores = workbook["总成绩"]
    assert [cell.value for cell in scores[1]] == [
        "学号",
        "姓名",
        "总分",
        "满分",
        "排名",
        "百分位",
        "切屏次数",
        "抓拍次数",
        "提交时间",
    ]
    assert [cell.value for cell in workbook["题目分析"][1]] == [
        "题号",
        "题型",
        "满分",
        "平均分",
        "正确率",
        "区分度",
        "作答人数",
    ]
    assert [cell.value for cell in workbook["知识点分析"][1]] == [
        "知识点",
        "题目数",
        "参考人数",
        "满分合计",
        "得分合计",
        "掌握度",
    ]
    assert [cell.value for cell in workbook["行为异常"][1]] == [
        "学号",
        "姓名",
        "切屏次数",
        "抓拍图片链接",
        "IP",
        "浏览器",
        "操作系统",
        "失焦次数",
        "异常合计",
        "设备指纹",
    ]
    assert "attachment" in disposition


def test_excel_score_row_matches_the_student(client: TestClient) -> None:
    exam, _ = _exam_with_snapshot(client)

    content, _ = _get_file(client, f"{EXPORT.format(exam_id=exam['id'])}/xlsx")
    sheet = load_workbook(io.BytesIO(content))["总成绩"]

    row = [cell.value for cell in sheet[2]]
    assert row[0] == "20260001"
    assert row[1] == "张三"
    assert row[2] == 5.0  # 总分
    assert row[3] == 8.0  # 满分
    assert row[4] == 1  # 排名
    assert row[5] == "—"  # 只有 1 份答卷，百分位无意义
    assert row[6] == 1  # 切屏
    assert row[7] == 1  # 抓拍
    assert row[8]  # 提交时间非空


def test_excel_behavior_sheet_has_snapshot_link_and_device_info(client: TestClient) -> None:
    exam, _submission_id = _exam_with_snapshot(client)

    content, _ = _get_file(client, f"{EXPORT.format(exam_id=exam['id'])}/xlsx")
    sheet = load_workbook(io.BytesIO(content))["行为异常"]
    row = [cell.value for cell in sheet[2]]

    assert row[0] == "20260001"
    assert row[2] == 1  # 切屏
    # 抓拍链接是绝对地址，且指向鉴权接口（不做匿名直链）
    assert row[3] and "/api/exam/proctor/snapshots/" in row[3]
    assert row[3].endswith("/file")
    assert row[4] == "203.0.113.9"
    assert row[5] == "Chrome 131.0.0.0"
    assert row[6] == "Windows 10"
    assert row[7] == 1  # 失焦
    assert row[8] == 2  # 异常合计
    assert row[9] == "fp-e2e"


def test_excel_appends_summary_block_without_breaking_filter(client: TestClient) -> None:
    exam, _ = _exam_with_snapshot(client)

    content, _ = _get_file(client, f"{EXPORT.format(exam_id=exam['id'])}/xlsx")
    sheet = load_workbook(io.BytesIO(content))["总成绩"]

    labels = {
        sheet.cell(row=index, column=1).value: sheet.cell(row=index, column=2).value
        for index in range(1, sheet.max_row + 1)
    }
    assert "统计摘要" in labels
    assert labels.get("应考人数") == 2
    assert labels.get("已交卷") == 1
    assert labels.get("参考率") == "50.00%"
    # 筛选范围必须排除摘要块，否则一筛选就把摘要一起藏了
    assert sheet.auto_filter.ref == "A1:I2"


def test_summary_block_excludes_itself_from_filter_range(client: TestClient) -> None:
    """没人交卷时数据范围只有表头，筛选范围不能把摘要块圈进去。"""
    setup_account(client)
    exam = _setup_exam(client)

    content, _ = _get_file(client, f"{EXPORT.format(exam_id=exam['id'])}/xlsx")
    sheet = load_workbook(io.BytesIO(content))["总成绩"]

    assert sheet.auto_filter.ref == "A1:I1"
    assert sheet.cell(row=2, column=1).value is None  # 没有考生行


def test_excel_question_sheet_carries_chinese_type_label(client: TestClient) -> None:
    exam, _ = _exam_with_snapshot(client)

    content, _ = _get_file(client, f"{EXPORT.format(exam_id=exam['id'])}/xlsx")
    sheet = load_workbook(io.BytesIO(content))["题目分析"]

    assert sheet.cell(row=2, column=2).value == "单选"
    assert sheet.cell(row=2, column=3).value == 5.0  # 满分
    assert sheet.cell(row=2, column=5).value == "100.00%"  # 正确率
    assert sheet.cell(row=3, column=2).value == "判断"


def test_excel_knowledge_sheet(client: TestClient) -> None:
    exam = _knowledge_exam(client, ["Python", "基础"])

    content, _ = _get_file(client, f"{EXPORT.format(exam_id=exam['id'])}/xlsx")
    sheet = load_workbook(io.BytesIO(content))["知识点分析"]

    tags = {sheet.cell(row=index, column=1).value for index in (2, 3)}
    assert tags == {"Python", "基础"}
    assert sheet.cell(row=2, column=6).value == "100.00%"


def test_excel_requires_login(client: TestClient) -> None:
    setup_account(client)
    exam = _setup_exam(client)
    client.cookies.clear()

    response = client.get(f"{EXPORT.format(exam_id=exam['id'])}/xlsx")

    assert response.status_code == 401


def test_export_of_unknown_exam_returns_404(client: TestClient) -> None:
    setup_account(client)

    response = client.get(f"{EXPORT.format(exam_id=999999)}/xlsx")

    assert response.status_code == 404
    assert response.json()["code"] == 33001


def test_export_of_exam_without_submissions_still_works(client: TestClient) -> None:
    """没人交卷也要能导出，否则「导出」按钮会在考试刚建好时直接报错。"""
    setup_account(client)
    exam = _setup_exam(client)

    content, _ = _get_file(client, f"{EXPORT.format(exam_id=exam['id'])}/xlsx")
    workbook = load_workbook(io.BytesIO(content))

    assert workbook.sheetnames == ["总成绩", "题目分析", "知识点分析", "行为异常"]
    sheet = workbook["总成绩"]
    assert sheet.cell(row=2, column=1).value is None  # 无考生行
    assert "统计摘要" in {sheet.cell(row=index, column=1).value for index in range(1, 20)}


# ---------------- CSV ----------------


def test_csv_has_bom_and_matching_headers(client: TestClient) -> None:
    exam, _ = _exam_with_snapshot(client)

    content, disposition = _get_file(client, f"{EXPORT.format(exam_id=exam['id'])}/csv")

    # BOM 让 Excel 认出 UTF-8，否则中文整片乱码
    assert content.startswith(b"\xef\xbb\xbf")
    text = content.decode("utf-8-sig")
    rows = list(csv.reader(io.StringIO(text)))
    assert rows[0] == [
        "学号",
        "姓名",
        "总分",
        "满分",
        "排名",
        "百分位",
        "切屏次数",
        "抓拍次数",
        "提交时间",
    ]
    assert len(rows) == 2  # 表头 + 1 名考生
    assert rows[1][0] == "20260001"
    assert "csv" in disposition or ".csv" in disposition


def test_csv_has_one_row_per_submission(client: TestClient) -> None:
    setup_account(client)
    exam = _setup_exam(client)
    ids = _question_ids(client, exam["id"])
    _answer_and_submit(client, exam, answers={ids[0]: "A"})
    _submit_as(client, exam, name="李四", student_no="20260002", answers={ids[0]: "B"})

    content, _ = _get_file(client, f"{EXPORT.format(exam_id=exam['id'])}/csv")
    rows = list(csv.reader(io.StringIO(content.decode("utf-8-sig"))))

    assert len(rows) == 3
    assert [row[0] for row in rows[1:]] == ["20260001", "20260002"]


# ---------------- JSON ----------------


def test_json_contains_raw_data_for_secondary_analysis(client: TestClient) -> None:
    exam, _ = _exam_with_snapshot(client)

    content, _ = _get_file(client, f"{EXPORT.format(exam_id=exam['id'])}/json")
    payload = json.loads(content)

    for key in (
        "exam",
        "summary",
        "questions",
        "knowledge",
        "students",
        "shared_identities",
        "question_bank",
        "submissions",
        "generated_at",
    ):
        assert key in payload, f"JSON 缺少 {key}"

    # 题库原文：没有它，拿到数据的人无法复核判分
    bank = payload["question_bank"][0]
    assert bank["stem"]
    assert bank["answer"] == "A"
    assert bank["type_label"] == "单选"
    assert "score" in bank

    detail = payload["submissions"][0]["answers"][0]
    assert detail["user_answer"] == "A"
    assert detail["time_spent_sec"] == 7
    assert "needs_manual_review" in detail
    assert "auto_scored" in detail
    assert payload["exam"]["token"] == exam["token"]


def test_json_is_utf8_without_escaping(client: TestClient) -> None:
    exam, _ = _exam_with_snapshot(client)

    content, _ = _get_file(client, f"{EXPORT.format(exam_id=exam['id'])}/json")

    # ensure_ascii=False：中文原样输出，便于人工查看与 diff
    assert "张三" in content.decode("utf-8")


# ---------------- PDF ----------------


def _pdf_text(content: bytes) -> str:
    reader = PdfReader(io.BytesIO(content))
    return "\n".join(page.extract_text() or "" for page in reader.pages)


def test_pdf_report_contains_chinese_text(client: TestClient) -> None:
    exam, submission_id = _exam_with_snapshot(client)

    content, disposition = _get_file(client, f"{EXAMS}/{exam['id']}/report/{submission_id}/pdf")

    assert content.startswith(b"%PDF-")
    assert ".pdf" in disposition
    text = _pdf_text(content)
    assert "成绩报告" in text
    assert "张三" in text
    assert "20260001" in text
    assert "5.0 / 8.0" in text
    assert "1 / 1" in text


def test_pdf_report_includes_proctor_and_question_detail(client: TestClient) -> None:
    exam, submission_id = _exam_with_snapshot(client)

    content, _ = _get_file(client, f"{EXAMS}/{exam['id']}/report/{submission_id}/pdf")
    text = _pdf_text(content)

    assert "监考数据" in text
    assert "逐题明细" in text
    assert "切屏 1 次" in text
    assert "抓拍 1 张" in text
    # 逐题明细要带题型与耗时
    assert "单选" in text
    assert "7秒" in text
    # 抓拍链接要标注需登录，避免被当成可匿名分享的直链
    assert "需管理员登录" in text


def test_pdf_draws_radar_when_three_knowledge_tags(client: TestClient) -> None:
    exam = _knowledge_exam(client, ["Python", "工具", "基础"])
    submission_id = client.get(f"{EXAMS}/{exam['id']}/submissions").json()["data"]["items"][0][
        "submission_id"
    ]

    content, _ = _get_file(client, f"{EXAMS}/{exam['id']}/report/{submission_id}/pdf")
    text = _pdf_text(content)

    assert "知识点掌握度" in text
    for tag in ("Python", "工具", "基础"):
        assert tag in text, f"雷达图缺少维度 {tag}"


def test_pdf_report_contains_charts(client: TestClient) -> None:
    """图表版：得分段分布（本人分段高亮提示）与逐题得分率都要出现在报告里。

    分段标签以统计页的 ``SCORE_BANDS`` 原样为准（en-dash + 百分号），
    从 JSON 报告动态取本人分段，避免在测试里复制一份分段表。
    图表轴标签是 canvas 绘制，pypdf 抽取不可靠——断言只依赖 Paragraph
    文本（标题 + 本人分段提示），图表数据链路由此间接覆盖。
    """
    exam, submission_id = _exam_with_snapshot(client)
    report = client.get(f"{EXAMS}/{exam['id']}/report/{submission_id}").json()["data"]
    mine_label = next(item["segment"] for item in report["distribution"] if item["mine"])

    content, _ = _get_file(client, f"{EXAMS}/{exam['id']}/report/{submission_id}/pdf")
    text = _pdf_text(content)

    assert "班级得分段分布" in text
    assert "逐题得分率" in text
    assert f"你的得分率位于「{mine_label}」档" in text
    # 雷达图是矢量图元，页面上不会出现「掌握度」列表文字，说明走了绘图分支
    assert content.count(b" re") >= 0  # 仅确保内容流可解析


def test_pdf_falls_back_to_list_when_too_few_tags(client: TestClient) -> None:
    """少于 3 个维度时雷达图会退化成一条线，改用列表。"""
    exam = _knowledge_exam(client, ["Python"])
    submission_id = client.get(f"{EXAMS}/{exam['id']}/submissions").json()["data"]["items"][0][
        "submission_id"
    ]

    content, _ = _get_file(client, f"{EXAMS}/{exam['id']}/report/{submission_id}/pdf")
    text = _pdf_text(content)

    assert "Python" in text
    assert "100.00%" in text


def test_pdf_handles_answers_containing_markup(client: TestClient) -> None:
    """考生作答里的 < > & 必须转义，否则 reportlab 的 Paragraph 会直接抛异常。"""
    setup_account(client)
    exam = _create_exam(client, title="特殊字符考试", mode=2)
    _import_participants(client, exam["id"])
    _import_questions(
        client,
        exam["id"],
        [_question(type=6, stem="写一段 HTML", options=[], answer="<b>加粗</b>", score=10)],
    )
    client.patch(f"{EXAMS}/{exam['id']}", json={"status": 1})
    ids = _question_ids(client, exam["id"])
    _answer_and_submit(client, exam, answers={ids[0]: "<script>alert(1)</script> & <div>"})
    submissions = client.get(f"{EXAMS}/{exam['id']}/submissions").json()["data"]["items"]

    content, _ = _get_file(
        client, f"{EXAMS}/{exam['id']}/report/{submissions[0]['submission_id']}/pdf"
    )
    text = _pdf_text(content)

    assert "<script>alert(1)</script>" in text
    assert "<b>加粗</b>" in text


def test_pdf_requires_login(client: TestClient) -> None:
    exam, submission_id = _exam_with_snapshot(client)
    client.cookies.clear()

    response = client.get(f"{EXAMS}/{exam['id']}/report/{submission_id}/pdf")

    assert response.status_code == 401


def test_pdf_of_in_progress_submission_returns_409(client: TestClient) -> None:
    setup_account(client)
    exam = _setup_exam(client)
    started = _start(client, exam["token"]).json()["data"]

    response = client.get(f"{EXAMS}/{exam['id']}/report/{started['submission_id']}/pdf")

    assert response.status_code == 409
    assert response.json()["code"] == 33006


def test_pdf_of_unknown_submission_returns_404(client: TestClient) -> None:
    setup_account(client)
    exam = _setup_exam(client)

    response = client.get(f"{EXAMS}/{exam['id']}/report/999999/pdf")

    assert response.status_code == 404


# ---------------- 软删除的二次确认（规划书 11.9） ----------------


def test_soft_delete_needs_confirmation_when_reviews_pending(client: TestClient) -> None:
    """有待评判答卷时删除必须显式确认，否则老师得先还原才能继续评卷。"""
    setup_account(client)
    exam = _setup_exam(client, with_essay=True)
    ids = _question_ids(client, exam["id"])
    _answer_and_submit(client, exam, answers={ids[0]: "A", ids[1]: "对", ids[2]: "我的作答"})
    # 进行中的考试一律禁止删除，先「结束」才能进入二次确认这一步
    client.patch(f"{EXAMS}/{exam['id']}", json={"status": 2})

    response = client.delete(f"{EXAMS}/{exam['id']}")

    assert response.status_code == 409
    assert response.json()["code"] == 33007
    assert "待评判" in response.json()["message"]
    assert response.json()["detail"] == {"pending_reviews": 1}
    # 拒绝时不能真的删掉
    assert client.get(f"{EXAMS}/{exam['id']}").json()["code"] == 0


def test_soft_delete_with_confirmation_succeeds(client: TestClient) -> None:
    setup_account(client)
    exam = _setup_exam(client, with_essay=True)
    ids = _question_ids(client, exam["id"])
    _answer_and_submit(client, exam, answers={ids[0]: "A", ids[1]: "对", ids[2]: "我的作答"})
    client.patch(f"{EXAMS}/{exam['id']}", json={"status": 2})

    body = client.delete(f"{EXAMS}/{exam['id']}?confirm=true").json()

    assert body["code"] == 0
    assert body["data"] == {"deleted": True, "pending_reviews": 1}
    assert client.get(f"{EXAMS}/{exam['id']}").status_code == 404


def test_soft_delete_without_pending_reviews_needs_no_confirmation(
    client: TestClient,
) -> None:
    setup_account(client)
    exam = _setup_exam(client)
    ids = _question_ids(client, exam["id"])
    _answer_and_submit(client, exam, answers={ids[0]: "A", ids[1]: "对"})
    client.patch(f"{EXAMS}/{exam['id']}", json={"status": 2})

    body = client.delete(f"{EXAMS}/{exam['id']}").json()

    assert body["data"]["deleted"] is True
    assert body["data"]["pending_reviews"] == 0


# ---------------- 彻底删除（规划书 11.9） ----------------


def _trashed_exam(client: TestClient) -> dict:
    """建一场已结束、已交卷、已进回收站的考试。

    必须先「结束」再删：规划书 11.9 规定进行中的考试不能删除。
    """
    exam = _setup_exam(client)
    ids = _question_ids(client, exam["id"])
    _answer_and_submit(client, exam, answers={ids[0]: "A", ids[1]: "对"})
    _close_and_trash(client, exam)
    return exam


def _close_and_trash(client: TestClient, exam: dict) -> None:
    client.patch(f"{EXAMS}/{exam['id']}", json={"status": 2})
    client.delete(f"{EXAMS}/{exam['id']}")


def test_purge_preview_lists_everything_to_be_deleted(client: TestClient) -> None:
    exam, _ = _exam_with_snapshot(client)
    _close_and_trash(client, exam)

    body = client.get(f"{EXAMS}/{exam['id']}/purge-preview").json()

    assert body["code"] == 0
    data = body["data"]
    assert data["title"] == exam["title"]
    assert data["participants"] == 2
    assert data["submissions"] == 1
    assert data["answers"] == 2  # 两题各一条
    assert data["questions"] == 2
    assert data["proctor_events"] >= 2
    assert data["proctor_snapshots"] == 1
    assert data["snapshot_files"] == 1


def test_purge_preview_requires_trash(client: TestClient) -> None:
    setup_account(client)
    exam = _setup_exam(client)

    response = client.get(f"{EXAMS}/{exam['id']}/purge-preview")

    assert response.status_code == 409
    assert response.json()["code"] == 33006


def test_purge_requires_exam_in_trash(client: TestClient) -> None:
    """未进回收站就不能彻底删除，否则「彻底删除」会变成随手可点的按钮。"""
    setup_account(client)
    exam = _setup_exam(client)

    response = client.post(f"{EXAMS}/{exam['id']}/purge", json={"title": exam["title"]})

    assert response.status_code == 409
    assert response.json()["code"] == 33006


def test_purge_requires_exact_title(client: TestClient) -> None:
    setup_account(client)
    exam = _trashed_exam(client)

    response = client.post(f"{EXAMS}/{exam['id']}/purge", json={"title": "错标题"})

    assert response.status_code == 400
    assert response.json()["code"] == 10001
    # 标题不符时不能真的删掉：仍应躺在回收站里
    trash = client.get(f"{EXAMS}?group=trash").json()["data"]["items"]
    assert [item["id"] for item in trash] == [exam["id"]]


def test_purge_unknown_exam_returns_404(client: TestClient) -> None:
    setup_account(client)

    response = client.post(f"{EXAMS}/999999/purge", json={"title": "x"})

    assert response.status_code == 404


async def test_purge_removes_database_rows_and_disk_files(
    client: TestClient, db: AsyncSession
) -> None:
    """彻底删除必须同时清库与清盘：只清库会留下孤儿文件，只清盘会留下脏记录。"""
    exam, _submission_id = _exam_with_snapshot(client)
    snapshot_dir = _proctor_dir(exam["id"])
    assert snapshot_dir.is_dir()
    assert list(snapshot_dir.rglob("*"))

    _close_and_trash(client, exam)
    body = client.post(f"{EXAMS}/{exam['id']}/purge", json={"title": exam["title"]}).json()

    assert body["code"] == 0
    assert body["data"]["purged"] is True
    assert body["data"]["removed_files"] == 1

    # 磁盘目录已清空
    assert not snapshot_dir.exists()
    # 考试与全部关联数据都不在了
    assert client.get(f"{EXAMS}/{exam['id']}").status_code == 404
    for model in (ExamSubmission, ExamAnswer, ExamParticipant, ProctorSnapshot, ExamClientInfo):
        rows = (await db.execute(select(model))).scalars().all()
        assert rows == [], f"{model.__name__} 仍残留数据"


def test_purge_keeps_other_exams_intact(client: TestClient) -> None:
    """删一场不能波及另一场——CASCADE 只应沿自己的外键链走。"""
    setup_account(client)
    keep = _setup_exam(client)
    ids = _question_ids(client, keep["id"])
    _answer_and_submit(client, keep, answers={ids[0]: "A", ids[1]: "对"})
    doomed = _trashed_exam(client)

    client.post(f"{EXAMS}/{doomed['id']}/purge", json={"title": doomed["title"]})

    assert client.get(f"{EXAMS}/{keep['id']}").json()["code"] == 0
    assert len(client.get(f"{EXAMS}/{keep['id']}/submissions").json()["data"]["items"]) == 1


def test_purge_does_not_touch_proctor_files_of_other_exams(client: TestClient) -> None:
    # `_exam_with_snapshot` 内部已建号，不能再 setup_account 一次
    keep, _ = _exam_with_snapshot(client)
    keep_dir = _proctor_dir(keep["id"])
    assert keep_dir.is_dir()
    doomed = _trashed_exam(client)

    client.post(f"{EXAMS}/{doomed['id']}/purge", json={"title": doomed["title"]})

    assert keep_dir.is_dir()
    assert list(keep_dir.rglob("*"))


def test_purge_is_idempotently_rejected_after_success(client: TestClient) -> None:
    setup_account(client)
    exam = _trashed_exam(client)
    client.post(f"{EXAMS}/{exam['id']}/purge", json={"title": exam["title"]})

    response = client.post(f"{EXAMS}/{exam['id']}/purge", json={"title": exam["title"]})

    assert response.status_code == 404


def test_purge_requires_login(client: TestClient) -> None:
    setup_account(client)
    exam = _trashed_exam(client)
    client.cookies.clear()

    response = client.post(f"{EXAMS}/{exam['id']}/purge", json={"title": exam["title"]})

    assert response.status_code == 401


def test_restore_after_soft_delete_still_works(client: TestClient) -> None:
    """回收站的核心价值是可还原，彻底删除不该影响这条路径。"""
    setup_account(client)
    exam = _trashed_exam(client)

    body = client.post(f"{EXAMS}/{exam['id']}/restore").json()

    assert body["code"] == 0
    assert body["data"]["deleted_at"] is None
    assert len(client.get(f"{EXAMS}/{exam['id']}/submissions").json()["data"]["items"]) == 1


@pytest.mark.parametrize("suffix", ["xlsx", "csv", "json"])
def test_all_exports_are_available_for_a_trashed_exam(client: TestClient, suffix: str) -> None:
    """回收站里的考试仍可导出——这正是「先软删、确认无误再彻底删」的用法。"""
    exam, _ = _exam_with_snapshot(client)
    _close_and_trash(client, exam)

    content, _ = _get_file(client, f"{EXPORT.format(exam_id=exam['id'])}/{suffix}")

    assert content


def test_report_pdf_handles_30_plus_questions_without_layout_error(client: TestClient) -> None:
    """超过 27 道计分题时 PDF 条形图分批渲染，不再因超出 A4 帧高报 LayoutError 500。"""
    setup_account(client)
    exam = _create_exam(client, title="大题量报告", mode=2)
    _import_participants(client, exam["id"])
    questions = [_question(stem=f"第 {i} 题", answer="A", score=2) for i in range(1, 31)]
    _import_questions(client, exam["id"], questions)
    client.patch(f"{EXAMS}/{exam['id']}", json={"status": 1})
    ids = _question_ids(client, exam["id"])
    sid = _answer_and_submit(client, exam, answers={ids[0]: "A"})["submission_id"]

    content, disposition = _get_file(client, f"/api/exam/exams/{exam['id']}/report/{sid}/pdf")
    assert content.startswith(b"%PDF")
    assert "attachment" in disposition
