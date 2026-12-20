"""考试模式：名单、答卷、判分、人工评判与成绩（规划书 11.3 / 11.4 / 11.12）。"""

from __future__ import annotations

from datetime import timedelta
from io import BytesIO

import pytest
from fastapi.testclient import TestClient
from openpyxl import Workbook
from sqlalchemy import select
from sqlalchemy.ext.asyncio import AsyncSession

from app.core.errors import BizError
from app.core.utils import utc_now_naive
from app.modules.exam import submission_service
from app.modules.exam.models import Exam
from app.modules.exam.submission_models import ExamSubmission
from tests.auth_helpers import TEST_PASSWORD, login_with_password, setup_account
from tests.test_exam_admin import EXAMS, _create_exam, _question

PARTICIPANTS_CSV = "姓名,学号\n张三,20260001\n李四,20260002\n".encode()


def _import_participants(client: TestClient, exam_id: int, data: bytes = PARTICIPANTS_CSV):
    return client.post(
        f"{EXAMS}/{exam_id}/import/participants",
        files={"file": ("participants.csv", data, "text/csv")},
    )


def _import_questions(client: TestClient, exam_id: int, questions: list[dict]) -> None:
    response = client.post(f"{EXAMS}/{exam_id}/import/questions", json={"questions": questions})
    assert response.json()["code"] == 0, response.text


def _exam_questions(*, with_essay: bool = False) -> list[dict]:
    questions = [
        _question(type=1, stem="Python 的包管理工具是？", answer="A", score=5),
        _question(type=3, stem="HTTP 是无状态协议。", options=[], answer="对", score=3),
    ]
    if with_essay:
        questions.append(
            _question(
                type=6,
                stem="简述 HTTP 与 HTTPS 的区别",
                options=[],
                answer="参考要点",
                score=10,
            )
        )
    return questions


def _setup_exam(
    client: TestClient, *, duration_min: int | None = None, with_essay: bool = False
) -> dict:
    """建一场已开放、有名单有题目的考试模式考试。"""
    exam = _create_exam(client, title="期末考试", mode=2, duration_min=duration_min)
    _import_participants(client, exam["id"])
    _import_questions(client, exam["id"], _exam_questions(with_essay=with_essay))
    client.patch(f"{EXAMS}/{exam['id']}", json={"status": 1})
    return exam


def _start(client: TestClient, token: str, *, name: str = "张三", student_no: str = "20260001"):
    return client.post(
        f"/api/exam/take/{token}/start",
        json={"name": name, "student_no": student_no, "consent": True},
    )


def _question_ids(client: TestClient, exam_id: int) -> list[int]:
    return [item["id"] for item in client.get(f"{EXAMS}/{exam_id}/questions").json()["data"]]


def test_participants_list_is_paginated(client: TestClient) -> None:
    """名单列表分页：返回 items / total / page / page_size。"""
    setup_account(client)
    exam = _setup_exam(client)

    body = client.get(f"{EXAMS}/{exam['id']}/participants?page=1&page_size=1").json()["data"]

    assert body["total"] == 2
    assert body["page"] == 1
    assert body["page_size"] == 1
    assert len(body["items"]) == 1
    # 按学号升序，第一页是最小学号
    assert body["items"][0]["student_no"] == "20260001"


def test_submissions_list_is_paginated(client: TestClient) -> None:
    """答卷列表分页：两页不重叠，total 是全场份数而非当页份数。"""
    setup_account(client)
    exam = _setup_exam(client, duration_min=30)

    for name, student_no in (("张三", "20260001"), ("李四", "20260002")):
        token = _start(client, exam["token"], name=name, student_no=student_no).json()["data"][
            "submission_token"
        ]
        client.post(f"/api/exam/take/{exam['token']}/submit", json={"submission_token": token})

    page1 = client.get(f"{EXAMS}/{exam['id']}/submissions?page=1&page_size=1").json()["data"]
    page2 = client.get(f"{EXAMS}/{exam['id']}/submissions?page=2&page_size=1").json()["data"]

    assert page1["total"] == 2
    assert len(page1["items"]) == 1
    assert len(page2["items"]) == 1
    assert page1["items"][0]["submission_id"] != page2["items"][0]["submission_id"]


def test_page_size_is_capped_at_max(client: TestClient) -> None:
    """page_size 超上限按 100 截断（与全局分页约定一致，不报错）。"""
    setup_account(client)
    exam = _setup_exam(client)

    body = client.get(f"{EXAMS}/{exam['id']}/participants?page_size=9999").json()["data"]

    assert body["page_size"] == 100


def test_pending_review_list_is_paginated(client: TestClient) -> None:
    """待评判队列与全部答卷共用组装逻辑，只是多一个过滤条件。"""
    setup_account(client)
    exam = _setup_exam(client, duration_min=30, with_essay=True)
    ids = _question_ids(client, exam["id"])
    started = _start(client, exam["token"]).json()["data"]
    token = started["submission_token"]
    # 简答题一律转人工 → 提交后进入待评判
    essay_id = ids[-1]
    client.post(
        f"/api/exam/take/{exam['token']}/save",
        json={"submission_token": token, "question_id": essay_id, "user_answer": "作答内容"},
    )
    client.post(f"/api/exam/take/{exam['token']}/submit", json={"submission_token": token})

    body = client.get(f"{EXAMS}/{exam['id']}/review?page=1&page_size=10").json()["data"]

    assert body["total"] == 1
    assert body["items"][0]["status"] == 1  # 待评判


# ---------------- 名单 ----------------


def test_import_participants_from_csv(client: TestClient) -> None:
    setup_account(client)
    exam = _create_exam(client, mode=2)

    body = _import_participants(client, exam["id"]).json()

    assert body["code"] == 0
    assert body["data"] == {"imported": 2, "skipped": 0, "total": 2}


def test_import_participants_from_xlsx(client: TestClient) -> None:
    setup_account(client)
    exam = _create_exam(client, mode=2)
    workbook = Workbook()
    sheet = workbook.active
    sheet.append(["姓名", "学号"])
    sheet.append(["王五", "20260003"])
    buffer = BytesIO()
    workbook.save(buffer)

    body = client.post(
        f"{EXAMS}/{exam['id']}/import/participants",
        files={"file": ("p.xlsx", buffer.getvalue(), "application/octet-stream")},
    ).json()

    assert body["data"]["imported"] == 1
    participants = client.get(f"{EXAMS}/{exam['id']}/participants").json()["data"]["items"]
    assert participants[0]["student_no"] == "20260003"


def test_duplicate_student_no_is_skipped(client: TestClient) -> None:
    setup_account(client)
    exam = _create_exam(client, mode=2)
    _import_participants(client, exam["id"])

    body = _import_participants(client, exam["id"]).json()

    assert body["data"] == {"imported": 0, "skipped": 2, "total": 2}


def test_replace_clears_existing_participants(client: TestClient) -> None:
    setup_account(client)
    exam = _create_exam(client, mode=2)
    _import_participants(client, exam["id"])

    body = client.post(
        f"{EXAMS}/{exam['id']}/import/participants?replace=true",
        files={"file": ("p.csv", "姓名,学号\n赵六,20260009\n".encode(), "text/csv")},
    ).json()

    assert body["data"] == {"imported": 1, "skipped": 0, "total": 1}


def test_participant_csv_missing_column_is_reported(client: TestClient) -> None:
    setup_account(client)
    exam = _create_exam(client, mode=2)

    response = _import_participants(client, exam["id"], "只有姓名\n张三\n".encode())

    assert response.status_code == 400
    assert response.json()["code"] == 33008


def test_participant_row_missing_student_no_reports_row_number(
    client: TestClient,
) -> None:
    setup_account(client)
    exam = _create_exam(client, mode=2)

    response = _import_participants(client, exam["id"], "姓名,学号\n张三,\n".encode())

    assert response.status_code == 400
    assert "第 2 行" in response.json()["message"]


def test_gbk_csv_is_supported(client: TestClient) -> None:
    """国内用户从 Excel 另存的 CSV 多为 GBK，不能只按 UTF-8 解。"""
    setup_account(client)
    exam = _create_exam(client, mode=2)

    body = _import_participants(
        client, exam["id"], "姓名,学号\n张三,20260001\n".encode("gbk")
    ).json()

    assert body["data"]["imported"] == 1
    participants = client.get(f"{EXAMS}/{exam['id']}/participants").json()["data"]["items"]
    assert participants[0]["name"] == "张三"


def test_delete_participant(client: TestClient) -> None:
    setup_account(client)
    exam = _create_exam(client, mode=2)
    _import_participants(client, exam["id"])
    participants = client.get(f"{EXAMS}/{exam['id']}/participants").json()["data"]["items"]

    assert (
        client.delete(f"{EXAMS}/{exam['id']}/participants/{participants[0]['id']}").json()["code"]
        == 0
    )
    assert len(client.get(f"{EXAMS}/{exam['id']}/participants").json()["data"]["items"]) == 1


def test_participant_with_submission_cannot_be_deleted(client: TestClient) -> None:
    setup_account(client)
    exam = _setup_exam(client)
    # 不清理 Cookie：本用例要在保持后台会话的前提下验证删除保护
    _start(client, exam["token"])
    participants = client.get(f"{EXAMS}/{exam['id']}/participants").json()["data"]["items"]

    response = client.delete(f"{EXAMS}/{exam['id']}/participants/{participants[0]['id']}")

    assert response.status_code == 409
    assert response.json()["code"] == 33006


# ---------------- 开始考试 ----------------


def test_start_requires_consent(client: TestClient) -> None:
    setup_account(client)
    exam = _setup_exam(client)
    client.cookies.clear()

    response = client.post(
        f"/api/exam/take/{exam['token']}/start",
        json={"name": "张三", "student_no": "20260001", "consent": False},
    )

    assert response.status_code == 400
    assert response.json()["code"] == 10001


def test_start_rejects_unknown_student(client: TestClient) -> None:
    setup_account(client)
    exam = _setup_exam(client)
    client.cookies.clear()

    response = _start(client, exam["token"], student_no="99999999")

    assert response.status_code == 404
    assert response.json()["code"] == 33002


def test_start_rejects_name_mismatch(client: TestClient) -> None:
    """学号对但姓名不符，说明不是本人。"""
    setup_account(client)
    exam = _setup_exam(client)
    client.cookies.clear()

    response = _start(client, exam["token"], name="李四", student_no="20260001")

    assert response.status_code == 404
    assert response.json()["code"] == 33002


def test_start_returns_questions_without_answers(client: TestClient) -> None:
    setup_account(client)
    exam = _setup_exam(client)
    client.cookies.clear()

    body = _start(client, exam["token"]).json()

    assert body["code"] == 0
    data = body["data"]
    assert data["student_no"] == "20260001"
    assert data["submission_token"]
    assert len(data["questions"]) == 2
    for question in data["questions"]:
        assert "answer" not in question
        assert "analysis" not in question


def test_start_is_idempotent_before_submission(client: TestClient) -> None:
    setup_account(client)
    exam = _setup_exam(client)
    client.cookies.clear()

    first = _start(client, exam["token"]).json()["data"]
    second = _start(client, exam["token"]).json()["data"]

    assert first["submission_id"] == second["submission_id"]


def test_start_rejects_practice_exam(client: TestClient) -> None:
    setup_account(client)
    exam = _create_exam(client, mode=1)
    client.patch(f"{EXAMS}/{exam['id']}", json={"status": 1})
    client.cookies.clear()

    response = _start(client, exam["token"])

    assert response.status_code == 409
    assert response.json()["code"] == 33006


def test_start_on_unpublished_exam_is_rejected(client: TestClient) -> None:
    setup_account(client)
    exam = _create_exam(client, mode=2)
    _import_participants(client, exam["id"])
    client.cookies.clear()

    response = _start(client, exam["token"])

    assert response.status_code == 403
    assert response.json()["code"] == 33003


# ---------------- 作答与提交 ----------------


def _answer_and_submit(
    client: TestClient, exam: dict, *, answers: dict[int, str], student_no: str = "20260001"
) -> dict:
    started = _start(client, exam["token"], student_no=student_no).json()["data"]
    token = started["submission_token"]
    for question_id, value in answers.items():
        response = client.post(
            f"/api/exam/take/{exam['token']}/save",
            json={
                "submission_token": token,
                "question_id": question_id,
                "user_answer": value,
                "time_spent_sec": 12,
            },
        )
        assert response.json()["code"] == 0, response.text
    return client.post(
        f"/api/exam/take/{exam['token']}/submit", json={"submission_token": token}
    ).json()["data"]


def test_save_and_submit_all_correct_completes(client: TestClient) -> None:
    setup_account(client)
    exam = _setup_exam(client)
    ids = _question_ids(client, exam["id"])
    client.cookies.clear()

    result = _answer_and_submit(client, exam, answers={ids[0]: "A", ids[1]: "对"})

    assert result["status"] == 2  # 全部客观题，自动判完
    assert result["status_label"] == "已完成"
    assert result["total_score"] == 8.0
    assert result["submitted_at"] is not None


def test_submit_with_essay_goes_to_pending_review(client: TestClient) -> None:
    setup_account(client)
    exam = _setup_exam(client, with_essay=True)
    ids = _question_ids(client, exam["id"])
    client.cookies.clear()

    result = _answer_and_submit(
        client, exam, answers={ids[0]: "A", ids[1]: "对", ids[2]: "我的作答"}
    )

    assert result["status"] == 1
    assert result["status_label"] == "待评判"
    # 客观题的 8 分已计入，简答待人工
    assert result["total_score"] == 8.0


def test_time_spent_is_recorded_on_first_save(client: TestClient) -> None:
    """首次保存就要落耗时。

    考生选完选项立刻交卷时，前端会取消防抖、只保存一次——走的正是**新建分支**。
    若新建分支漏掉 ``time_spent_sec``，报告页的「每题耗时」会全是「—」。
    """
    setup_account(client)
    exam = _setup_exam(client)
    ids = _question_ids(client, exam["id"])
    started = _start(client, exam["token"]).json()["data"]
    token = started["submission_token"]

    client.post(
        f"/api/exam/take/{exam['token']}/save",
        json={
            "submission_token": token,
            "question_id": ids[0],
            "user_answer": "A",
            "time_spent_sec": 42,
        },
    )
    client.post(f"/api/exam/take/{exam['token']}/submit", json={"submission_token": token})

    submissions = client.get(f"{EXAMS}/{exam['id']}/submissions").json()["data"]["items"]
    detail = client.get(f"/api/exam/submissions/{submissions[0]['submission_id']}").json()["data"]
    answered = next(item for item in detail["answers"] if item["question_id"] == ids[0])

    assert answered["time_spent_sec"] == 42


def test_unanswered_questions_are_recorded(client: TestClient) -> None:
    setup_account(client)
    exam = _setup_exam(client)
    ids = _question_ids(client, exam["id"])

    _answer_and_submit(client, exam, answers={ids[0]: "A"})

    submissions = client.get(f"{EXAMS}/{exam['id']}/submissions").json()["data"]["items"]
    detail = client.get(f"/api/exam/submissions/{submissions[0]['submission_id']}").json()["data"]
    assert len(detail["answers"]) == 2
    unanswered = [item for item in detail["answers"] if not item["user_answer"]]
    assert len(unanswered) == 1
    assert unanswered[0]["score"] == 0.0


def test_submitted_exam_is_locked(client: TestClient) -> None:
    setup_account(client)
    exam = _setup_exam(client)
    ids = _question_ids(client, exam["id"])
    client.cookies.clear()
    started = _start(client, exam["token"]).json()["data"]
    token = started["submission_token"]
    client.post(
        f"/api/exam/take/{exam['token']}/save",
        json={"submission_token": token, "question_id": ids[0], "user_answer": "A"},
    )
    client.post(f"/api/exam/take/{exam['token']}/submit", json={"submission_token": token})

    save_again = client.post(
        f"/api/exam/take/{exam['token']}/save",
        json={"submission_token": token, "question_id": ids[1], "user_answer": "对"},
    )
    start_again = _start(client, exam["token"])

    assert save_again.status_code == 409
    assert save_again.json()["code"] == 33004
    assert start_again.status_code == 409
    assert start_again.json()["code"] == 33004


def test_tampered_submission_token_is_rejected(client: TestClient) -> None:
    setup_account(client)
    exam = _setup_exam(client)
    ids = _question_ids(client, exam["id"])
    client.cookies.clear()
    started = _start(client, exam["token"]).json()["data"]

    response = client.post(
        f"/api/exam/take/{exam['token']}/save",
        json={
            "submission_token": started["submission_token"] + "x",
            "question_id": ids[0],
            "user_answer": "A",
        },
    )

    assert response.status_code == 404
    assert response.json()["code"] == 33001


async def test_expired_submission_is_auto_submitted(client: TestClient, db: AsyncSession) -> None:
    """超时后下一次交互应触发自动提交（无后台调度器，采用惰性判定）。"""
    setup_account(client)
    exam = _setup_exam(client, duration_min=30)
    ids = _question_ids(client, exam["id"])
    started = _start(client, exam["token"]).json()["data"]
    token = started["submission_token"]
    client.post(
        f"/api/exam/take/{exam['token']}/save",
        json={"submission_token": token, "question_id": ids[0], "user_answer": "A"},
    )

    # 把开始时间回拨到超出时限
    submission = (
        await db.execute(
            select(ExamSubmission).where(ExamSubmission.id == started["submission_id"])
        )
    ).scalar_one()
    submission.started_at = utc_now_naive() - timedelta(minutes=31)
    await db.commit()

    response = client.post(
        f"/api/exam/take/{exam['token']}/save",
        json={"submission_token": token, "question_id": ids[1], "user_answer": "对"},
    )

    assert response.status_code == 409
    assert response.json()["code"] == 33004
    assert "自动提交" in response.json()["message"]

    # 已提交的那题应已被判分
    submissions = client.get(f"{EXAMS}/{exam['id']}/submissions").json()["data"]["items"]
    assert submissions[0]["status"] == 2
    assert submissions[0]["total_score"] == 5.0


async def test_settle_expired_submissions_batch(client: TestClient, db: AsyncSession) -> None:
    """管理端可批量结算「已超时但仍显示进行中」的答卷。

    超时自动提交是惰性的：考生关掉页面后不再交互，答卷会永远停在「进行中」。
    这里回拨开始时间制造这种状态，再调管理端接口收尾。
    """
    setup_account(client)
    exam = _setup_exam(client, duration_min=30)
    ids = _question_ids(client, exam["id"])
    started = _start(client, exam["token"]).json()["data"]
    client.post(
        f"/api/exam/take/{exam['token']}/save",
        json={
            "submission_token": started["submission_token"],
            "question_id": ids[0],
            "user_answer": "A",
        },
    )

    # 回拨开始时间：已超时，但考生不再交互（惰性判定不会触发）
    submission = (
        await db.execute(
            select(ExamSubmission).where(ExamSubmission.id == started["submission_id"])
        )
    ).scalar_one()
    submission.started_at = utc_now_naive() - timedelta(minutes=31)
    await db.commit()

    before = client.get(f"{EXAMS}/{exam['id']}/submissions").json()["data"]["items"]
    assert before[0]["status"] == 0  # 仍显示「进行中」

    body = client.post(f"{EXAMS}/{exam['id']}/settle-expired").json()

    assert body["code"] == 0
    assert body["data"]["settled"] == 1
    assert body["data"]["skipped"] == 0

    after = client.get(f"{EXAMS}/{exam['id']}/submissions").json()["data"]["items"]
    assert after[0]["status"] == 2  # 已完成
    assert after[0]["total_score"] == 5.0  # 那题答对了


async def test_settle_expired_submissions_skips_active(client: TestClient) -> None:
    """未超时的答卷不能被结算掉。"""
    setup_account(client)
    exam = _setup_exam(client, duration_min=30)
    ids = _question_ids(client, exam["id"])
    started = _start(client, exam["token"]).json()["data"]
    client.post(
        f"/api/exam/take/{exam['token']}/save",
        json={
            "submission_token": started["submission_token"],
            "question_id": ids[0],
            "user_answer": "A",
        },
    )

    body = client.post(f"{EXAMS}/{exam['id']}/settle-expired").json()

    assert body["data"]["settled"] == 0
    rows = client.get(f"{EXAMS}/{exam['id']}/submissions").json()["data"]["items"]
    assert rows[0]["status"] == 0  # 仍在进行中


async def test_finalize_only_applies_once(client: TestClient, db: AsyncSession) -> None:
    """并发结算只能生效一次。

    护栏：结算用**条件 UPDATE**（`WHERE status = IN_PROGRESS`），而不是「读出
    status 再赋值 flush」。后者是读-改-写，两个请求都会通过前置检查、各判一遍分，
    后到的把 `submitted_at` 往后推。

    真正的并发无法在单进程里稳定复现，所以这里直接调两次 `_finalize_submission`
    模拟「第二个请求晚到」——这是唯一能验证条件 UPDATE 的方式。
    """
    setup_account(client)
    exam = _setup_exam(client, duration_min=30)
    ids = _question_ids(client, exam["id"])
    started = _start(client, exam["token"]).json()["data"]
    token = started["submission_token"]
    client.post(
        f"/api/exam/take/{exam['token']}/save",
        json={"submission_token": token, "question_id": ids[0], "user_answer": "A"},
    )

    # 第一次：正常提交
    submitted = client.post(
        f"/api/exam/take/{exam['token']}/submit", json={"submission_token": token}
    ).json()["data"]
    assert submitted["status"] == 2

    # 第二次：模拟并发到达的那个请求，必须被条件 UPDATE 挡下
    exam_row = (await db.execute(select(Exam).where(Exam.id == exam["id"]))).scalar_one()
    submission = (
        await db.execute(
            select(ExamSubmission).where(ExamSubmission.id == started["submission_id"])
        )
    ).scalar_one()
    before = submission.submitted_at

    with pytest.raises(BizError):
        await submission_service._finalize_submission(db, exam_row, submission)
    await db.rollback()

    # 提交时间没有被第二次结算推迟
    again = (
        await db.execute(
            select(ExamSubmission).where(ExamSubmission.id == started["submission_id"])
        )
    ).scalar_one()
    assert again.submitted_at == before


# ---------------- 人工评判 ----------------


def test_pending_review_list_and_scoring(client: TestClient) -> None:
    setup_account(client)
    exam = _setup_exam(client, with_essay=True)
    ids = _question_ids(client, exam["id"])
    _answer_and_submit(client, exam, answers={ids[0]: "A", ids[1]: "对", ids[2]: "我的作答"})

    review = client.get(f"{EXAMS}/{exam['id']}/review").json()["data"]["items"]
    assert len(review) == 1
    assert review[0]["pending_review_count"] == 1

    detail = client.get(f"/api/exam/submissions/{review[0]['submission_id']}").json()["data"]
    essay = next(item for item in detail["answers"] if item["needs_manual_review"])

    body = client.post(
        f"/api/exam/answers/{essay['id']}/score",
        json={"score": 8, "comment": "要点基本齐全"},
    ).json()

    assert body["code"] == 0
    # 8（客观）+ 8（人工）= 16，且评完自动置「已完成」
    assert body["data"]["total_score"] == 16.0
    assert body["data"]["status"] == 2
    assert client.get(f"{EXAMS}/{exam['id']}/review").json()["data"]["items"] == []


def test_score_cannot_exceed_question_score(client: TestClient) -> None:
    setup_account(client)
    exam = _setup_exam(client, with_essay=True)
    ids = _question_ids(client, exam["id"])
    _answer_and_submit(client, exam, answers={ids[0]: "A", ids[1]: "对", ids[2]: "我的作答"})
    review = client.get(f"{EXAMS}/{exam['id']}/review").json()["data"]["items"]
    detail = client.get(f"/api/exam/submissions/{review[0]['submission_id']}").json()["data"]
    essay = next(item for item in detail["answers"] if item["needs_manual_review"])

    response = client.post(f"/api/exam/answers/{essay['id']}/score", json={"score": 99})

    assert response.status_code == 400
    assert response.json()["code"] == 10001


def test_scoring_unknown_answer_returns_404(client: TestClient) -> None:
    setup_account(client)

    response = client.post("/api/exam/answers/999999/score", json={"score": 1})

    assert response.status_code == 404
    assert response.json()["code"] == 33001


# ---------------- 成绩查询 ----------------


def test_result_requires_submission(client: TestClient) -> None:
    setup_account(client)
    exam = _setup_exam(client)
    client.cookies.clear()
    _start(client, exam["token"])

    response = client.get(
        f"/api/exam/take/{exam['token']}/result",
        params={"student_no": "20260001", "name": "张三"},
    )

    assert response.status_code == 409
    assert response.json()["code"] == 33006


def test_result_returns_score_without_reference_answers(client: TestClient) -> None:
    setup_account(client)
    exam = _setup_exam(client, with_essay=True)
    ids = _question_ids(client, exam["id"])
    _answer_and_submit(client, exam, answers={ids[0]: "A", ids[1]: "对", ids[2]: "我的作答"})
    review = client.get(f"{EXAMS}/{exam['id']}/review").json()["data"]["items"]
    detail = client.get(f"/api/exam/submissions/{review[0]['submission_id']}").json()["data"]
    essay = next(item for item in detail["answers"] if item["needs_manual_review"])
    client.post(
        f"/api/exam/answers/{essay['id']}/score",
        json={"score": 9, "comment": "写得不错"},
    )

    body = client.get(
        f"/api/exam/take/{exam['token']}/result",
        params={"student_no": "20260001", "name": "张三"},
    ).json()

    assert body["code"] == 0
    data = body["data"]
    assert data["total_score"] == 17.0
    assert data["max_score"] == 18.0
    assert data["status"] == 2
    assert len(data["answers"]) == 3
    comment = next(item for item in data["answers"] if item["reviewer_comment"])
    assert comment["reviewer_comment"] == "写得不错"

    # 关键：成绩接口不得下发标准答案
    for item in data["answers"]:
        assert "reference_answer" not in item
        assert "analysis" not in item


def test_result_unknown_student_returns_404(client: TestClient) -> None:
    setup_account(client)
    exam = _setup_exam(client)
    client.cookies.clear()

    response = client.get(
        f"/api/exam/take/{exam['token']}/result",
        params={"student_no": "88888888", "name": "不存在"},
    )

    assert response.status_code == 404
    assert response.json()["code"] == 33002


def test_result_rejects_name_mismatch_and_prevents_enumeration(client: TestClient) -> None:
    """查分必须姓名与学号双匹配，且「不在名单 / 姓名不符 / 未开考无答卷」报错完全一致防遍历。"""
    setup_account(client)
    exam = _setup_exam(client)
    ids = _question_ids(client, exam["id"])
    _answer_and_submit(client, exam, answers={ids[0]: "A", ids[1]: "对"})
    client.cookies.clear()

    unknown = client.get(
        f"/api/exam/take/{exam['token']}/result",
        params={"student_no": "88888888", "name": "陌生人"},
    )
    mismatch = client.get(
        f"/api/exam/take/{exam['token']}/result",
        params={"student_no": "20260001", "name": "冒名者"},
    )
    not_started = client.get(
        f"/api/exam/take/{exam['token']}/result",
        params={"student_no": "20260002", "name": "李四"},
    )

    for resp in (unknown, mismatch, not_started):
        assert resp.status_code == 404
        assert resp.json()["code"] == 33002
        assert resp.json()["message"] == unknown.json()["message"]


# ---------------- 仪表盘接入 ----------------


def test_dashboard_counts_pending_reviews(client: TestClient) -> None:
    setup_account(client)
    exam = _setup_exam(client, with_essay=True)
    ids = _question_ids(client, exam["id"])
    _answer_and_submit(client, exam, answers={ids[0]: "A", ids[1]: "对", ids[2]: "我的作答"})

    dashboard = client.get("/api/ws/dashboard").json()["data"]

    assert dashboard["pending_reviews"] == 1
    assert dashboard["review_groups"][0]["exam_id"] == exam["id"]
    assert dashboard["review_groups"][0]["count"] == 1


def test_dashboard_ignores_pending_reviews_of_deleted_exams(client: TestClient) -> None:
    """回收站里的考试不该计入红点。

    否则「考完不评、直接把考试删掉」的卷子会让计数永远清不掉。
    软删有待评判答卷的考试需要 `?confirm=true`（33007），所以先确认一次。
    """
    setup_account(client)
    exam = _setup_exam(client, with_essay=True)
    ids = _question_ids(client, exam["id"])
    _answer_and_submit(client, exam, answers={ids[0]: "A", ids[1]: "对", ids[2]: "我的作答"})

    # 考试要先结束（status=2）才能删（进行中一律 33006）
    ended = client.patch(f"{EXAMS}/{exam['id']}", json={"status": 2})
    assert ended.status_code == 200, ended.text

    soft = client.delete(f"{EXAMS}/{exam['id']}", params={"confirm": "true"})
    assert soft.status_code == 200, soft.text

    dashboard = client.get("/api/ws/dashboard").json()["data"]
    assert dashboard["pending_reviews"] == 0


# ---------------- 后台成绩列表 ----------------


def test_submissions_list_includes_participant_info(client: TestClient) -> None:
    setup_account(client)
    exam = _setup_exam(client)
    ids = _question_ids(client, exam["id"])
    _answer_and_submit(client, exam, answers={ids[0]: "A", ids[1]: "对"})

    rows = client.get(f"{EXAMS}/{exam['id']}/submissions").json()["data"]["items"]

    assert len(rows) == 1
    assert rows[0]["name"] == "张三"
    assert rows[0]["student_no"] == "20260001"
    assert rows[0]["max_score"] == 8.0
    assert rows[0]["pending_review_count"] == 0


# ---------------- 泄题防护 ----------------


def test_exam_mode_cannot_fetch_questions_publicly(client: TestClient) -> None:
    """正式考试的题干不得经公开接口取得。

    否则持有考试链接者无需开考即可拉全量题干，绕过计时与监考。
    """
    setup_account(client)
    exam = _setup_exam(client)
    client.cookies.clear()

    response = client.get(f"/api/exam/take/{exam['token']}/questions")

    assert response.status_code == 409
    assert response.json()["code"] == 33006


def test_exam_mode_cannot_leak_answers_via_check(client: TestClient) -> None:
    """正式考试的标准答案不得经刷题判题接口套取。"""
    setup_account(client)
    exam = _setup_exam(client)
    ids = _question_ids(client, exam["id"])
    client.cookies.clear()

    response = client.post(
        f"/api/exam/take/{exam['token']}/check",
        json={"question_id": ids[0], "user_answer": "A"},
    )

    assert response.status_code == 409
    assert response.json()["code"] == 33006


def test_exam_mode_questions_are_not_searchable(client: TestClient) -> None:
    """正式考试的题目不得出现在公开搜索里。"""
    setup_account(client)
    exam = _setup_exam(client)
    client.cookies.clear()

    response = client.get(
        "/api/search", params={"q": "HTTP", "type": "question", "exam_token": exam["token"]}
    )

    # 模式校验用 EXAM_STATE_CONFLICT（409）而不是参数错误：
    # 「这场考试不允许检索」是状态问题，与考生端的同名校验同一口径。
    assert response.status_code == 409
    assert response.json()["code"] == 33006


def test_answer_cannot_change_after_submission(client: TestClient) -> None:
    """已有答卷时改答案/分值会让历史成绩与当前标准答案对不上。"""
    setup_account(client)
    exam = _setup_exam(client)  # 考试模式，含名单与题目
    ids = _question_ids(client, exam["id"])
    _answer_and_submit(client, exam, answers={ids[0]: "A", ids[1]: "对"})
    question = next(
        item
        for item in client.get(f"{EXAMS}/{exam['id']}/questions").json()["data"]
        if item["id"] == ids[0]
    )

    response = client.put(
        f"{EXAMS}/{exam['id']}/questions/{ids[0]}",
        json={
            "type": question["type"],
            "stem": question["stem"],
            "options": question["options"],
            "answer": "B",  # 改答案
            "analysis": question["analysis"],
            "score": question["score"],
        },
    )

    assert response.status_code == 409
    assert response.json()["code"] == 33006


def test_stem_can_still_change_after_submission(client: TestClient) -> None:
    setup_account(client)
    exam = _setup_exam(client)
    ids = _question_ids(client, exam["id"])
    _answer_and_submit(client, exam, answers={ids[0]: "A", ids[1]: "对"})
    question = next(
        item
        for item in client.get(f"{EXAMS}/{exam['id']}/questions").json()["data"]
        if item["id"] == ids[0]
    )

    body = client.put(
        f"{EXAMS}/{exam['id']}/questions/{ids[0]}",
        json={
            "type": question["type"],
            "stem": "题干修正后的版本",
            "options": question["options"],
            "answer": question["answer"],
            "analysis": question["analysis"],
            "score": question["score"],
        },
    ).json()

    assert body["code"] == 0
    assert body["data"]["stem"] == "题干修正后的版本"


def test_finished_exam_rejects_further_answers(client: TestClient) -> None:
    """管理员点「结束」后，持有旧 submission_token 的答卷不能再写。

    ``submission.status`` 只说明答卷交没交，不说明考试还开不开。原来这里只查前者，
    于是「结束考试」对已经开考的考生完全无效——他们可以继续改答案，直到自己点交卷。
    """
    setup_account(client)
    exam = _setup_exam(client)
    ids = _question_ids(client, exam["id"])
    client.cookies.clear()
    started = _start(client, exam["token"]).json()["data"]
    token = started["submission_token"]

    first = client.post(
        f"/api/exam/take/{exam['token']}/save",
        json={"submission_token": token, "question_id": ids[0], "user_answer": "A"},
    )
    assert first.json()["code"] == 0

    # 管理员手动结束：先回到登录态
    login_with_password(client, TEST_PASSWORD)
    assert client.patch(f"{EXAMS}/{exam['id']}", json={"status": 2}).json()["code"] == 0
    client.cookies.clear()  # 再切回匿名考生

    response = client.post(
        f"/api/exam/take/{exam['token']}/save",
        json={"submission_token": token, "question_id": ids[1], "user_answer": "对"},
    )

    assert response.status_code == 409
    assert response.json()["code"] == 33004  # EXAM_ALREADY_SUBMITTED
    assert "已自动提交" in response.json()["message"]


def test_resume_returns_accumulated_time(client: TestClient) -> None:
    """断线重连要回填「已累计用时」。

    `upsert_answer` 对 `time_spent_sec` 是**覆盖写**。若重连后前端从 0 重新计时，
    下一次保存就把刷新前的几十秒冲掉了，统计页的平均用时随之失真。
    """
    setup_account(client)
    exam = _setup_exam(client)
    ids = _question_ids(client, exam["id"])
    client.cookies.clear()
    started = _start(client, exam["token"]).json()["data"]
    token = started["submission_token"]

    client.post(
        f"/api/exam/take/{exam['token']}/save",
        json={
            "submission_token": token,
            "question_id": ids[0],
            "user_answer": "A",
            "time_spent_sec": 42,
        },
    )

    # 同一个考生重新开考：服务端认出已有答卷，回填作答内容与用时
    again = _start(client, exam["token"]).json()["data"]

    assert again["saved_answers"][str(ids[0])] == "A"
    assert again["saved_times"][str(ids[0])] == 42


async def test_concurrent_start_creates_single_submission(client: TestClient) -> None:
    """连点两下「开始作答」只该产生一份答卷，而不是 500。

    两个请求同时走到「查不到答卷 → 插入」，唯一约束
    `uq_exam_submissions_exam_participant` 只放过一个；剩下的那个
    必须回滚重查，对考生而言这本来就是幂等操作。
    """
    import asyncio

    from sqlalchemy import func, select
    from sqlalchemy.ext.asyncio import async_sessionmaker

    from app.core.errors import ErrorCode
    from app.modules.exam import submission_service
    from app.modules.exam.schemas import StartExamRequest
    from app.modules.exam.submission_models import ExamSubmission
    from tests.conftest import new_test_engine

    setup_account(client)
    exam = _setup_exam(client)

    engine = new_test_engine()
    factory = async_sessionmaker(engine, class_=AsyncSession, expire_on_commit=False)
    payload = StartExamRequest(name="张三", student_no="20260001", consent=True)

    async def attempt() -> dict:
        async with factory() as session:
            return await submission_service.start_exam(session, exam["token"], payload)

    results = await asyncio.gather(attempt(), attempt(), return_exceptions=True)

    async with factory() as session:
        count = await session.scalar(select(func.count()).select_from(ExamSubmission))
    await engine.dispose()

    assert count == 1
    successes = [item for item in results if isinstance(item, dict)]
    failures = [item for item in results if isinstance(item, BizError)]
    assert len(successes) == 1
    assert successes[0]["submission_id"] > 0
    assert len(failures) == 1
    assert failures[0].code == int(ErrorCode.EXAM_STATE_CONFLICT)


def test_save_answer_with_only_time_keeps_existing_answer(client: TestClient) -> None:
    """只带耗时（不带 user_answer）的保存不能把已答内容冲成 NULL。

    作答保存改成了 `ON DUPLICATE KEY UPDATE`，`None` 表示「这一项不改」；
    拼错成无条件更新的话，考生答完再改一下停留时间就会丢答案。
    """
    setup_account(client)
    exam = _setup_exam(client)
    ids = _question_ids(client, exam["id"])
    client.cookies.clear()
    token = _start(client, exam["token"]).json()["data"]["submission_token"]

    def save(payload: dict) -> dict:
        return client.post(
            f"/api/exam/take/{exam['token']}/save",
            json={"submission_token": token, "question_id": ids[0], **payload},
        ).json()

    assert save({"user_answer": "B", "time_spent_sec": 10})["code"] == 0
    assert save({"time_spent_sec": 25})["code"] == 0

    again = _start(client, exam["token"]).json()["data"]

    assert again["saved_answers"][str(ids[0])] == "B"
    assert again["saved_times"][str(ids[0])] == 25


def test_other_device_cannot_hijack_in_progress_submission_and_admin_can_reset(
    client: TestClient,
) -> None:
    """无绑定 Cookie 的第二设备不能接管进行中答卷；管理员重置后允许换机续答。"""
    setup_account(client)
    exam = _setup_exam(client)
    client.cookies.clear()

    started = _start(client, exam["token"]).json()["data"]
    sid = started["submission_id"]

    # 模拟另一台只知道姓名+学号的设备
    client.cookies.clear()
    hijack = _start(client, exam["token"])
    assert hijack.status_code == 409
    assert hijack.json()["code"] == 33006

    # 监考老师登录并重置该答卷的设备绑定
    login_with_password(client, TEST_PASSWORD)
    reset = client.post(f"/api/exam/submissions/{sid}/reset-session")
    assert reset.status_code == 200
    assert reset.json()["code"] == 0

    # 换机后的新设备现在可以绑定并继续原答卷
    client.cookies.clear()
    resumed = _start(client, exam["token"])
    assert resumed.status_code == 200
    assert resumed.json()["data"]["submission_id"] == sid


def test_import_rejects_oversized_file_and_excess_rows(
    client: TestClient, monkeypatch: pytest.MonkeyPatch
) -> None:
    """流式体积限制与 JSON/CSV 行数上限均须生效。"""
    from app.modules.exam import importers
    from app.modules.exam import router as exam_router

    setup_account(client)
    exam = _create_exam(client, mode=2)

    monkeypatch.setattr(exam_router, "MAX_IMPORT_BYTES", 32)
    too_big = _import_participants(
        client, exam["id"], "姓名,学号\n张三,20260001\n李四,20260002\n王五,20260003\n".encode()
    )
    assert too_big.status_code == 400
    assert too_big.json()["code"] == 10001

    monkeypatch.setattr(exam_router, "MAX_IMPORT_BYTES", 10 * 1024 * 1024)
    monkeypatch.setattr(importers, "MAX_PARTICIPANT_ROWS", 2)
    too_many_csv = _import_participants(
        client, exam["id"], "姓名,学号\n张三,20260001\n李四,20260002\n王五,20260003\n".encode()
    )
    assert too_many_csv.status_code == 400
    assert too_many_csv.json()["code"] == 33008

    monkeypatch.setattr(importers, "MAX_QUESTION_ROWS", 1)
    too_many_json = client.post(
        f"{EXAMS}/{exam['id']}/import/questions/file",
        files={
            "file": (
                "q.json",
                b'[{"type":1,"stem":"Q1","answer":"A"},{"type":1,"stem":"Q2","answer":"B"}]',
                "application/json",
            )
        },
    )
    assert too_many_json.status_code == 400
    assert too_many_json.json()["code"] == 33008


def test_reset_session_invalidates_old_submission_token_on_save(client: TestClient) -> None:
    """管理员重置答卷会话后，旧设备的 submission_token 必须立即无法继续保存或交卷。"""
    setup_account(client)
    exam = _setup_exam(client)
    ids = _question_ids(client, exam["id"])
    client.cookies.clear()

    started = _start(client, exam["token"]).json()["data"]
    old_token = started["submission_token"]
    sid = started["submission_id"]

    login_with_password(client, TEST_PASSWORD)
    assert client.post(f"/api/exam/submissions/{sid}/reset-session").json()["code"] == 0
    client.cookies.clear()

    stale_save = client.post(
        f"/api/exam/take/{exam['token']}/save",
        json={"submission_token": old_token, "question_id": ids[0], "user_answer": "A"},
    )
    assert stale_save.status_code == 409
    assert stale_save.json()["code"] == 33006


def test_settle_expired_submissions_handles_manually_finished_exam(client: TestClient) -> None:
    """管理员手动结束的不限时考试，进行中的答卷也应能被 settle-expired 收尾。"""
    setup_account(client)
    exam = _setup_exam(client, duration_min=None)
    ids = _question_ids(client, exam["id"])
    client.cookies.clear()

    started = _start(client, exam["token"]).json()["data"]
    client.post(
        f"/api/exam/take/{exam['token']}/save",
        json={
            "submission_token": started["submission_token"],
            "question_id": ids[0],
            "user_answer": "A",
        },
    )

    login_with_password(client, TEST_PASSWORD)
    assert client.patch(f"{EXAMS}/{exam['id']}", json={"status": 2}).json()["code"] == 0

    settled = client.post(f"{EXAMS}/{exam['id']}/settle-expired").json()["data"]
    assert settled["settled"] == 1
    rows = client.get(f"{EXAMS}/{exam['id']}/submissions").json()["data"]["items"]
    assert rows[0]["status"] == 2
    assert rows[0]["total_score"] == 5.0


def test_get_result_rejects_unpublished_and_auto_settles_ended_exam(client: TestClient) -> None:
    """草稿态禁止查分；已结束考试下未手动交卷的答卷查分时自动结算并返回成绩。"""
    setup_account(client)
    exam = _setup_exam(client, duration_min=None)
    ids = _question_ids(client, exam["id"])
    client.cookies.clear()

    started = _start(client, exam["token"]).json()["data"]
    client.post(
        f"/api/exam/take/{exam['token']}/save",
        json={
            "submission_token": started["submission_token"],
            "question_id": ids[0],
            "user_answer": "A",
        },
    )

    login_with_password(client, TEST_PASSWORD)
    assert client.patch(f"{EXAMS}/{exam['id']}", json={"status": 0}).json()["code"] == 0
    client.cookies.clear()

    draft_res = client.get(
        f"/api/exam/take/{exam['token']}/result",
        params={"name": "张三", "student_no": "20260001"},
    )
    assert draft_res.status_code == 404

    login_with_password(client, TEST_PASSWORD)
    assert client.patch(f"{EXAMS}/{exam['id']}", json={"status": 2}).json()["code"] == 0
    client.cookies.clear()

    ended_res = client.get(
        f"/api/exam/take/{exam['token']}/result",
        params={"name": "张三", "student_no": "20260001"},
    )
    assert ended_res.status_code == 200
    assert ended_res.json()["data"]["total_score"] == 5.0


def test_answer_revision_survives_resume_and_rejects_late_writes(client: TestClient) -> None:
    setup_account(client)
    exam = _setup_exam(client)
    ids = _question_ids(client, exam["id"])
    client.cookies.clear()
    token = _start(client, exam["token"]).json()["data"]["submission_token"]

    def save(question_id: int, revision: int | None, answer: str, seconds: int):
        return client.post(
            f"/api/exam/take/{exam['token']}/save",
            json={
                "submission_token": token,
                "question_id": question_id,
                "user_answer": answer,
                "revision": revision,
                "time_spent_sec": seconds,
            },
        )

    assert save(ids[0], 2, "B", 15).json()["data"]["revision"] == 2
    for revision in (1, 2, None):
        assert save(ids[0], revision, "A", 1).status_code == 409
    assert save(ids[0], 2, "B", 5).status_code == 200
    assert save(ids[1], 1, "A", 3).status_code == 200
    again = _start(client, exam["token"]).json()["data"]
    key = str(ids[0])
    assert again["saved_answers"][key] == "B"
    assert again["saved_revisions"][key] == 2
    assert again["saved_times"][key] == 15
    assert save(ids[0], 3, "", 17).status_code == 200
    assert save(ids[0], 2, "B", 18).status_code == 409
    assert _start(client, exam["token"]).json()["data"]["saved_answers"][key] == ""
