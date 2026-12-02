"""错题本与艾宾浩斯复习（仅刷题模式记录）。

覆盖：判题登记（进本 / 打回）、复习推进（1/2/4/7/15 天间隔，走完判掌握）、
学习者隔离、考试模式不记录、非自动判卷题型需要自评、移除。
"""

from __future__ import annotations

from datetime import UTC, datetime, timedelta

from fastapi.testclient import TestClient

from tests.auth_helpers import setup_account
from tests.test_exam_admin import EXAMS, _create_exam, _question
from tests.test_exam_take import _import, _published_practice

LEARNER = "learner-11111111"
LEARNER2 = "learner-22222222"


def _check(
    client: TestClient, exam: dict, question_id: int, answer: str, learner: str = LEARNER
) -> dict:
    response = client.post(
        f"/api/exam/take/{exam['token']}/check",
        json={"question_id": question_id, "user_answer": answer, "learner_key": learner},
    )
    assert response.json()["code"] == 0, response.text
    return response.json()["data"]


def _wrongbook(client: TestClient, learner: str = LEARNER) -> dict:
    response = client.get("/api/exam/wrongbook", params={"learner_key": learner})
    assert response.json()["code"] == 0, response.text
    return response.json()["data"]


def _review(
    client: TestClient,
    question_id: int,
    answer: str | None,
    learner: str = LEARNER,
    passed: bool | None = None,
) -> dict:
    body: dict = {"learner_key": learner, "question_id": question_id}
    if answer is not None:
        body["user_answer"] = answer
    if passed is not None:
        body["passed"] = passed
    response = client.post("/api/exam/wrongbook/review", json=body)
    assert response.json()["code"] == 0, response.text
    return response.json()["data"]


def _wrong_question(client: TestClient, exam: dict) -> tuple[int, str]:
    """导入一道单选题（答案 A）并答错一次，返回 (题目 id, 标准答案)。"""
    _import(client, exam["id"], [_question()])
    question_id = client.get(f"{EXAMS}/{exam['id']}/questions").json()["data"][0]["id"]
    _check(client, exam, question_id, "B")  # 故意答错
    return question_id, "A"


def test_wrong_answer_enters_wrongbook(client: TestClient) -> None:
    setup_account(client)
    exam = _published_practice(client)
    question_id, _ = _wrong_question(client, exam)
    client.cookies.clear()  # 错题本与判题都是公开端点，无会话也可用

    data = _wrongbook(client)
    # 新答错的题第一档间隔是「明天」，所以此刻在「稍后复习」而不是「今日待复习」
    assert data["counts"]["due"] == 0
    assert data["counts"]["upcoming"] == 1
    item = data["upcoming"][0]
    assert item["question_id"] == question_id
    assert item["type_label"] == "单选"
    assert item["wrong_count"] == 1
    assert item["stage"] == 0
    assert item["next_review_at"] is not None
    # 错题列表**不下发答案**——复习作答提交后才返回
    assert "answer" not in item


def test_wrong_again_resets_stage_and_counts(client: TestClient) -> None:
    setup_account(client)
    exam = _published_practice(client)
    question_id, _ = _wrong_question(client, exam)
    _review(client, question_id, "A")  # 复习通过一次，stage=1

    _check(client, exam, question_id, "B")  # 又答错

    data = _wrongbook(client)
    assert data["counts"]["upcoming"] == 1
    assert data["upcoming"][0]["stage"] == 0
    assert data["upcoming"][0]["wrong_count"] == 2


def test_correct_review_advances_stage(client: TestClient) -> None:
    setup_account(client)
    exam = _published_practice(client)
    question_id, answer = _wrong_question(client, exam)

    result = _review(client, question_id, answer)

    assert result["correct"] is True
    assert result["stage"] == 1
    assert result["mastered"] is False
    # 答案与解析随复习结果返回
    assert result["answer"] == "A"
    assert result["analysis"]
    # next_review_at 落在 2 天后（第 2 档间隔），允许 1 分钟时钟偏差
    assert result["next_review_at"] is not None
    expected = datetime.now(UTC).replace(tzinfo=None) + timedelta(days=2)
    actual = datetime.fromisoformat(result["next_review_at"].replace("Z", "+00:00")).replace(
        tzinfo=None
    )
    assert abs((actual - expected).total_seconds()) < 60


def test_wrong_review_resets_stage(client: TestClient) -> None:
    setup_account(client)
    exam = _published_practice(client)
    question_id, _ = _wrong_question(client, exam)
    _review(client, question_id, "A")  # stage=1

    result = _review(client, question_id, "B")  # 复习又答错

    assert result["correct"] is False
    assert result["stage"] == 0
    assert result["mastered"] is False


def test_mastered_after_full_cycle(client: TestClient) -> None:
    """答错 1 次 + 复习通过 5 次（1/2/4/7/15 天各一档）即掌握。"""
    setup_account(client)
    exam = _published_practice(client)
    question_id, answer = _wrong_question(client, exam)

    for round_no in range(5):
        result = _review(client, question_id, answer)
        assert result["stage"] == round_no + 1

    assert result["mastered"] is True
    assert result["next_review_at"] is None

    data = _wrongbook(client)
    assert data["counts"]["due"] == 0
    assert data["counts"]["mastered"] == 1


def test_learners_are_isolated(client: TestClient) -> None:
    setup_account(client)
    exam = _published_practice(client)
    _import(client, exam["id"], [_question()])
    question_id = client.get(f"{EXAMS}/{exam['id']}/questions").json()["data"][0]["id"]

    _check(client, exam, question_id, "B", learner=LEARNER)

    mine = _wrongbook(client, LEARNER)
    others = _wrongbook(client, LEARNER2)
    assert mine["counts"]["upcoming"] == 1
    assert others["counts"] == {"due": 0, "upcoming": 0, "mastered": 0}


def test_exam_mode_does_not_record(client: TestClient) -> None:
    """考试模式不参与错题本，且**不开放**匿名判题接口。

    规划书十八章：错题本仅刷题模式参与，考试模式的错题归属答卷。
    同时守住 2026-11 修的漏洞：``/check`` 原先在考试模式下也能调，
    而判题响应里带 ``correct``——任何拿到 token 的人可以逐题试出标准答案。
    现在它仅刷题模式可用，考试模式直接 33006。
    """
    setup_account(client)
    exam = _create_exam(client, mode=2)
    client.patch(f"{EXAMS}/{exam['id']}", json={"status": 1})
    _import(client, exam["id"], [_question()])
    question_id = client.get(f"{EXAMS}/{exam['id']}/questions").json()["data"][0]["id"]
    client.cookies.clear()

    response = client.post(
        f"/api/exam/take/{exam['token']}/check",
        json={"question_id": question_id, "user_answer": "B", "learner_key": LEARNER},
    )

    assert response.status_code == 409
    assert response.json()["code"] == 33006
    # 拒绝是一回事，更重要的是没有留下任何错题本记录
    assert _wrongbook(client)["counts"]["due"] == 0


def test_subjective_question_requires_self_grading(client: TestClient) -> None:
    setup_account(client)
    exam = _published_practice(client)
    _import(client, exam["id"], [_question(type=4, answer="参考答案", analysis="解析")])
    question_id = client.get(f"{EXAMS}/{exam['id']}/questions").json()["data"][0]["id"]
    client.cookies.clear()

    # 简答题（type=4）无法自动判卷：判题不进错题本
    result = _check(client, exam, question_id, "我的作答")
    assert result["needs_manual_review"] is True
    assert _wrongbook(client)["counts"]["due"] == 0


def test_review_question_not_in_wrongbook_is_rejected(client: TestClient) -> None:
    setup_account(client)
    exam = _published_practice(client)
    _import(client, exam["id"], [_question()])
    question_id = client.get(f"{EXAMS}/{exam['id']}/questions").json()["data"][0]["id"]
    client.cookies.clear()

    # 没答错过就复习不了
    response = client.post(
        "/api/exam/wrongbook/review",
        json={"learner_key": LEARNER, "question_id": question_id, "user_answer": "A"},
    )
    assert response.status_code == 404
    assert response.json()["code"] == 33001


def test_remove_wrong_question(client: TestClient) -> None:
    setup_account(client)
    exam = _published_practice(client)
    question_id, _ = _wrong_question(client, exam)

    response = client.delete(f"/api/exam/wrongbook/{question_id}", params={"learner_key": LEARNER})
    assert response.json()["code"] == 0

    data = _wrongbook(client)
    assert data["counts"]["upcoming"] == 0
    assert data["counts"]["due"] == 0

    # 再删一次：已经没有了
    response = client.delete(f"/api/exam/wrongbook/{question_id}", params={"learner_key": LEARNER})
    assert response.status_code == 404


def test_invalid_learner_key_is_rejected(client: TestClient) -> None:
    response = client.get("/api/exam/wrongbook", params={"learner_key": "short"})
    # 校验错误由全局处理器归一为 400 / 10001
    assert response.status_code == 400
    assert response.json()["code"] == 10001


# ---------------- 已删 / 已转正式考试的题目不再可见 ----------------


def test_deleted_exam_hides_its_wrong_questions(client: TestClient) -> None:
    """考试进回收站后，错题本不该再给出它的题干、答案与解析。"""
    setup_account(client)
    exam = _published_practice(client)
    _import(client, exam["id"], [_question()])
    question_id = client.get(f"{EXAMS}/{exam['id']}/questions").json()["data"][0]["id"]
    _check(client, exam, question_id, "B")
    # 新错题的第一档间隔是「明天」，所以此刻落在「稍后复习」
    assert _wrongbook(client)["counts"]["upcoming"] == 1

    # 进行中的考试不允许删除，先收回未发布状态（规划书 11.9）
    client.patch(f"{EXAMS}/{exam['id']}", json={"status": 0})
    assert client.delete(f"{EXAMS}/{exam['id']}").json()["code"] == 0

    book = _wrongbook(client)
    assert book["counts"] == {"due": 0, "upcoming": 0, "mastered": 0}

    # 列表遮住还不够：按题号直取的解析接口也必须拒绝
    reveal = client.get(
        f"/api/exam/wrongbook/{question_id}/solution", params={"learner_key": LEARNER}
    )
    assert reveal.status_code == 404
    assert reveal.json()["code"] == 33001


def test_exam_mode_switch_hides_its_wrong_questions(client: TestClient) -> None:
    """刷题改成正式考试后，考卷内容重新保密，历史错题条目不能再读出来。"""
    setup_account(client)
    exam = _published_practice(client)
    _import(client, exam["id"], [_question()])
    question_id = client.get(f"{EXAMS}/{exam['id']}/questions").json()["data"][0]["id"]
    _check(client, exam, question_id, "B")
    assert _wrongbook(client)["counts"]["upcoming"] == 1

    client.patch(f"{EXAMS}/{exam['id']}", json={"mode": 2})

    assert sum(_wrongbook(client)["counts"].values()) == 0
    reveal = client.get(
        f"/api/exam/wrongbook/{question_id}/solution", params={"learner_key": LEARNER}
    )
    assert reveal.json()["code"] == 33001


def test_review_rejected_after_exam_switches_to_exam_mode(client: TestClient) -> None:
    setup_account(client)
    exam = _published_practice(client)
    _import(client, exam["id"], [_question()])
    question_id = client.get(f"{EXAMS}/{exam['id']}/questions").json()["data"][0]["id"]
    _check(client, exam, question_id, "B")

    client.patch(f"{EXAMS}/{exam['id']}", json={"mode": 2})

    response = client.post(
        "/api/exam/wrongbook/review",
        json={"learner_key": LEARNER, "question_id": question_id, "answer": "A"},
    )

    assert response.status_code == 404
    assert response.json()["code"] == 33001


def test_subjective_self_review_passed_with_empty_answer_advances_stage(
    client: TestClient,
) -> None:
    """填空题不填文本框直接「查看解析后自评：答对了」，必须按 passed=True 推进阶段。"""
    setup_account(client)
    exam = _published_practice(client)
    _import(client, exam["id"], [_question(type=4, stem="填空题", options=[], answer="标准答案")])
    question_id = client.get(f"{EXAMS}/{exam['id']}/questions").json()["data"][0]["id"]
    client.cookies.clear()

    _check(client, exam, question_id, "")
    reviewed = _review(client, question_id, None, passed=True)

    assert reviewed["correct"] is True
    assert reviewed["stage"] == 1
