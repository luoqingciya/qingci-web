"""刷题闭环（规划书 11.1 / 11.4）：凭 token 公开访问，答案不下发。"""

from __future__ import annotations

from fastapi.testclient import TestClient

from tests.auth_helpers import setup_account
from tests.test_exam_admin import EXAMS, _create_exam, _question


def _published_practice(client: TestClient, **overrides: object) -> dict:
    """建一场已开放（status=1）的刷题。"""
    exam = _create_exam(client, **overrides)
    client.patch(f"{EXAMS}/{exam['id']}", json={"status": 1})
    return exam


def _import(client: TestClient, exam_id: int, questions: list[dict]) -> None:
    response = client.post(f"{EXAMS}/{exam_id}/import/questions", json={"questions": questions})
    assert response.json()["code"] == 0, response.text


# ---------------- 入口与可见性 ----------------


def test_take_info_is_public(client: TestClient) -> None:
    setup_account(client)
    exam = _published_practice(client, title="Python 刷题")
    _import(client, exam["id"], [_question(score=5), _question(stem="第二题", score=3)])
    # 不携带任何会话 Cookie
    client.cookies.clear()

    body = client.get(f"/api/exam/take/{exam['token']}").json()

    assert body["code"] == 0
    assert body["data"]["title"] == "Python 刷题"
    assert body["data"]["mode_label"] == "刷题"
    assert body["data"]["question_count"] == 2
    assert body["data"]["total_score"] == 8.0


def test_unpublished_exam_is_not_available(client: TestClient) -> None:
    setup_account(client)
    exam = _create_exam(client)  # status=0

    response = client.get(f"/api/exam/take/{exam['token']}")

    assert response.status_code == 403
    assert response.json()["code"] == 33003


def test_unknown_token_returns_not_found(client: TestClient) -> None:
    response = client.get("/api/exam/take/nope99")

    assert response.status_code == 404
    assert response.json()["code"] == 33001


def test_deleted_exam_is_not_available(client: TestClient) -> None:
    """已删除的考试不可访问。

    注意：进行中的考试禁止删除（规划书 11.9），因此这里用未发布的考试来构造
    「已删除」状态，以隔离 deleted 检查本身。
    """
    setup_account(client)
    exam = _create_exam(client)  # status=0，可删除
    client.delete(f"{EXAMS}/{exam['id']}")
    client.cookies.clear()

    response = client.get(f"/api/exam/take/{exam['token']}")

    assert response.status_code == 404
    assert response.json()["code"] == 33001


def test_finished_exam_entry_stays_open_but_questions_do_not(client: TestClient) -> None:
    """已结束的考试：入口信息仍可读（留给考生查分），题目一律不再下发。

    2026-11 修正：早先整条 take 信息都返回 404，考完就再也打不开链接，
    「凭学号查成绩」这个唯一入口随之消失。现在入口返回 ``ended: true``，
    前端据此只显示查分面板；题干 / 选项 / 答案仍然取不到。
    """
    setup_account(client)
    exam = _published_practice(client)
    client.patch(f"{EXAMS}/{exam['id']}", json={"status": 2})
    client.cookies.clear()

    info = client.get(f"/api/exam/take/{exam['token']}")
    assert info.status_code == 200
    assert info.json()["data"]["ended"] is True

    questions = client.get(f"/api/exam/take/{exam['token']}/questions")
    assert questions.status_code == 404
    assert questions.json()["code"] == 33001


def test_not_yet_started_exam_is_not_available(client: TestClient) -> None:
    setup_account(client)
    exam = _published_practice(client, start_at="2999-01-01T00:00:00+00:00")
    client.cookies.clear()

    response = client.get(f"/api/exam/take/{exam['token']}")

    assert response.status_code == 403
    assert response.json()["code"] == 33003


def test_expired_exam_entry_stays_open_but_questions_do_not(client: TestClient) -> None:
    """过了截止时间同理：入口可读（ended），题目不可取。"""
    setup_account(client)
    exam = _published_practice(client, end_at="2000-01-01T00:00:00+00:00")
    client.cookies.clear()

    info = client.get(f"/api/exam/take/{exam['token']}")
    assert info.status_code == 200
    assert info.json()["data"]["ended"] is True

    questions = client.get(f"/api/exam/take/{exam['token']}/questions")
    assert questions.status_code == 404
    assert questions.json()["code"] == 33001


# ---------------- 答案不下发 ----------------


def test_questions_do_not_leak_answers(client: TestClient) -> None:
    setup_account(client)
    exam = _published_practice(client)
    _import(client, exam["id"], [_question()])
    client.cookies.clear()

    questions = client.get(f"/api/exam/take/{exam['token']}/questions").json()["data"]

    assert len(questions) == 1
    item = questions[0]
    assert "answer" not in item
    assert "analysis" not in item
    # 题干与选项仍需下发，否则没法作答
    assert item["stem"]
    assert len(item["options"]) == 2


# ---------------- 判题 ----------------


def test_check_returns_answer_and_analysis(client: TestClient) -> None:
    setup_account(client)
    exam = _published_practice(client)
    _import(client, exam["id"], [_question()])
    question_id = client.get(f"{EXAMS}/{exam['id']}/questions").json()["data"][0]["id"]
    client.cookies.clear()

    body = client.post(
        f"/api/exam/take/{exam['token']}/check",
        json={"question_id": question_id, "user_answer": "A"},
    ).json()

    assert body["code"] == 0
    data = body["data"]
    assert data["correct"] is True
    assert data["score"] == 5.0
    assert data["answer"] == "A"
    assert data["analysis"] == "pip 是 Python 的包管理工具。"
    assert data["needs_manual_review"] is False


def test_check_wrong_answer(client: TestClient) -> None:
    setup_account(client)
    exam = _published_practice(client)
    _import(client, exam["id"], [_question()])
    question_id = client.get(f"{EXAMS}/{exam['id']}/questions").json()["data"][0]["id"]
    client.cookies.clear()

    data = client.post(
        f"/api/exam/take/{exam['token']}/check",
        json={"question_id": question_id, "user_answer": "B"},
    ).json()["data"]

    assert data["correct"] is False
    assert data["score"] == 0.0
    # 答错也要给出正确答案与解析，这才是刷题的意义
    assert data["answer"] == "A"
    assert data["analysis"]


def test_check_multiple_choice_order_insensitive(client: TestClient) -> None:
    setup_account(client)
    exam = _published_practice(client)
    _import(
        client,
        exam["id"],
        [
            _question(
                type=2,
                stem="哪些属于 HTTP 方法？",
                options=[
                    {"key": "A", "text": "GET"},
                    {"key": "B", "text": "POST"},
                    {"key": "C", "text": "PUSH"},
                ],
                answer="A,B",
            )
        ],
    )
    question_id = client.get(f"{EXAMS}/{exam['id']}/questions").json()["data"][0]["id"]
    client.cookies.clear()

    data = client.post(
        f"/api/exam/take/{exam['token']}/check",
        json={"question_id": question_id, "user_answer": "B,A"},
    ).json()["data"]

    assert data["correct"] is True


def test_check_essay_needs_manual_review(client: TestClient) -> None:
    setup_account(client)
    exam = _published_practice(client)
    _import(
        client,
        exam["id"],
        [_question(type=6, stem="简述 HTTP 与 HTTPS 的区别", options=[], answer="参考答案")],
    )
    question_id = client.get(f"{EXAMS}/{exam['id']}/questions").json()["data"][0]["id"]
    client.cookies.clear()

    data = client.post(
        f"/api/exam/take/{exam['token']}/check",
        json={"question_id": question_id, "user_answer": "我的作答"},
    ).json()["data"]

    assert data["needs_manual_review"] is True
    assert data["correct"] is None
    assert data["auto_scored"] is False


def test_check_question_from_another_exam_is_rejected(client: TestClient) -> None:
    setup_account(client)
    first = _published_practice(client, token="first-exam")
    second = _published_practice(client, token="second-exam")
    _import(client, first["id"], [_question()])
    question_id = client.get(f"{EXAMS}/{first['id']}/questions").json()["data"][0]["id"]
    client.cookies.clear()

    response = client.post(
        f"/api/exam/take/{second['token']}/check",
        json={"question_id": question_id, "user_answer": "A"},
    )

    assert response.status_code == 404
    assert response.json()["code"] == 33001


def test_check_requires_question_id(client: TestClient) -> None:
    setup_account(client)
    exam = _published_practice(client)
    client.cookies.clear()

    response = client.post(f"/api/exam/take/{exam['token']}/check", json={})

    assert response.status_code == 400
    assert response.json()["code"] == 10001


def test_questions_are_ordered_by_order_no(client: TestClient) -> None:
    setup_account(client)
    exam = _published_practice(client)
    _import(
        client,
        exam["id"],
        [
            _question(stem="第一题", order_no=1),
            _question(stem="第二题", order_no=2),
            _question(stem="第三题", order_no=3),
        ],
    )
    client.cookies.clear()

    questions = client.get(f"/api/exam/take/{exam['token']}/questions").json()["data"]

    assert [item["stem"] for item in questions] == ["第一题", "第二题", "第三题"]
    assert [item["order_no"] for item in questions] == [1, 2, 3]
