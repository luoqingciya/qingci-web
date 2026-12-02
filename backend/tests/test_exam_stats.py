"""统计与分析（规划书 11.7 / 11.10）。

分两层：

1. **纯函数单测**——直接构造 :mod:`app.modules.exam.statistics` 的输入 dataclass，
   把统计口径钉死（中位数、总体标准差、分数段边界、区分度分组、及格线缺省）。
   这一层不碰数据库，跑得快，边界条件能穷举。
2. **接口集成测**——走真实 HTTP，验证装配、落库与权限。
"""

from __future__ import annotations

from datetime import datetime
from decimal import Decimal

import pytest
from fastapi.testclient import TestClient
from sqlalchemy import select
from sqlalchemy.ext.asyncio import AsyncSession

from app.modules.exam import statistics as stats
from app.modules.exam.proctor_models import ExamStats, ProctorEventType, QuestionStats
from tests.auth_helpers import setup_account
from tests.test_exam_admin import EXAMS, _create_exam, _question
from tests.test_exam_mode import (
    _answer_and_submit,
    _exam_questions,
    _import_participants,
    _import_questions,
    _question_ids,
    _setup_exam,
    _start,
)

D = Decimal


# ---------------- 纯函数：基础统计 ----------------


def test_mean_of_empty_is_none_not_zero() -> None:
    """空集合必须返回 None：0 会被误读成「全班零分」。"""
    assert stats.mean([]) is None


def test_mean_and_median() -> None:
    assert stats.mean([D(x) for x in (1, 2, 3, 4)]) == D("2.50")
    assert stats.median([D(x) for x in (1, 2, 3, 4)]) == D("2.50")
    assert stats.median([D(x) for x in (1, 2, 3)]) == D("2.00")
    assert stats.median([D(7)]) == D("7.00")


def test_population_std_uses_division_by_n() -> None:
    """[2,4,4,4,5,5,7,9] 的总体方差是 32/8=4，标准差 2。"""
    assert stats.population_std([D(x) for x in (2, 4, 4, 4, 5, 5, 7, 9)]) == D("2.00")


def test_population_std_needs_at_least_two_samples() -> None:
    """单个样本返回 None，而不是 0——0 会被读成「毫无波动」。"""
    assert stats.population_std([]) is None
    assert stats.population_std([D(5)]) is None
    assert stats.population_std([D(5), D(5)]) == D("0.00")


def test_rate_returns_none_on_zero_denominator() -> None:
    assert stats.rate(3, 8) == D("37.50")
    assert stats.rate(0, 0) is None
    assert stats.rate(1, 0) is None


@pytest.mark.parametrize(
    "explicit,expected",
    [(None, "60.00"), (D("75"), "75.00"), (D("0"), "0.00")],
)
def test_resolve_pass_score(explicit: Decimal | None, expected: str) -> None:
    assert stats.resolve_pass_score(explicit, D(100)) == D(expected)


def test_resolve_pass_score_defaults_to_sixty_percent() -> None:
    assert stats.resolve_pass_score(None, D(8)) == D("4.80")
    assert stats.resolve_pass_score(None, D(0)) == D("0.00")


# ---------------- 纯函数：分数段 ----------------


def test_score_distribution_band_boundaries() -> None:
    """边界值必须落在正确的段：59→首段、60→第二段、100→末段。"""
    scores = [D(x) for x in (0, 59, 60, 69, 70, 79, 80, 89, 90, 100)]
    bands = stats.score_distribution(scores, D(100))

    assert [(item["label"], item["count"]) for item in bands] == [
        ("＜60%", 2),
        ("60–69%", 2),
        ("70–79%", 2),
        ("80–89%", 2),
        ("≥90%", 2),
    ]
    assert sum(item["count"] for item in bands) == len(scores)


def test_score_distribution_handles_zero_max_score() -> None:
    """满分 0（题目为空）时不能除零，全部归入首段。"""
    bands = stats.score_distribution([D(0), D(0)], D(0))

    assert sum(item["count"] for item in bands) == 2
    assert bands[0]["count"] == 2


# ---------------- 纯函数：区分度分组 ----------------


@pytest.mark.parametrize(
    "count,expected",
    [(0, 0), (1, 0), (2, 1), (3, 1), (4, 2), (7, 2), (10, 3), (100, 27)],
)
def test_discrimination_group_size(count: int, expected: int) -> None:
    assert stats.discrimination_group_size(count) == expected


def test_discrimination_groups_never_overlap() -> None:
    """人数少时退化为各取一半，绝不允许两组重叠。"""
    for count in range(2, 60):
        size = stats.discrimination_group_size(count)
        assert size >= 1
        assert size * 2 <= count


# ---------------- 纯函数：单场统计 ----------------


def _question_info(
    qid: int, score: str, *, order: int = 1, tags: tuple[str, ...] = ()
) -> stats.QuestionInfo:
    return stats.QuestionInfo(id=qid, order_no=order, type=1, score=D(score), knowledge_tags=tags)


def _submission(
    sid: int,
    student_no: str,
    total: str,
    answers: list[tuple[int, str, bool]],
    *,
    status: int = 2,
    name: str = "",
) -> stats.SubmissionInfo:
    return stats.SubmissionInfo(
        submission_id=sid,
        participant_id=sid,
        student_no=student_no,
        name=name or student_no,
        status=status,
        total_score=D(total),
        submitted_at=datetime(2026, 10, 12, 10, 0, 0),
        answers=tuple(
            stats.AnswerInfo(question_id=qid, score=D(score), answered=answered)
            for qid, score, answered in answers
        ),
    )


def test_exam_statistics_summary_fields() -> None:
    questions = [_question_info(1, "5"), _question_info(2, "5", order=2)]
    submissions = [
        _submission(1, "A", "10", [(1, "5", True), (2, "5", True)]),
        _submission(2, "B", "5", [(1, "5", True), (2, "0", True)]),
        _submission(3, "C", "0", [(1, "0", True), (2, "0", False)]),
        _submission(4, "D", "0", []),
    ]

    payload = stats.build_exam_statistics(questions, submissions, participant_count=5)
    summary = payload["summary"]

    assert summary["max_score"] == 10.0
    assert summary["participant_count"] == 5
    assert summary["submitted_count"] == 4
    # 参考率的分母是名单人数：没来的人也要计入，否则恒为 100%
    assert summary["participation_rate"] == 80.0
    assert summary["pass_score"] == 6.0
    assert summary["passed_count"] == 1
    assert summary["pass_rate"] == 25.0
    assert summary["avg_score"] == 3.75
    assert summary["median_score"] == 2.5
    assert summary["highest_score"] == 10.0
    assert summary["lowest_score"] == 0.0
    assert summary["pending_review_count"] == 0


def test_pending_review_submissions_are_counted_and_flagged() -> None:
    """待评判答卷计入统计但会拉低总分，因此必须暴露数量供前端提示「暂定值」。"""
    questions = [_question_info(1, "10")]
    submissions = [
        _submission(1, "A", "10", [(1, "10", True)]),
        _submission(2, "B", "0", [(1, "0", True)], status=1),
    ]

    summary = stats.build_exam_statistics(questions, submissions, participant_count=2)["summary"]

    assert summary["submitted_count"] == 2
    assert summary["pending_review_count"] == 1


def test_empty_submissions_do_not_crash() -> None:
    payload = stats.build_exam_statistics([_question_info(1, "5")], [], participant_count=3)
    summary = payload["summary"]

    assert summary["submitted_count"] == 0
    assert summary["participation_rate"] == 0.0
    # 无人提交时这些指标无意义，必须是 None 而不是 0
    assert summary["avg_score"] is None
    assert summary["median_score"] is None
    assert summary["std_score"] is None
    assert summary["pass_rate"] is None
    assert summary["highest_score"] is None
    assert payload["questions"][0]["avg_score_rate"] is None


def test_unanswered_counts_as_wrong_in_correct_rate() -> None:
    """正确率的分母是已提交答卷数：漏答也算没答对，否则正确率会虚高。"""
    questions = [_question_info(1, "5")]
    submissions = [
        _submission(1, "A", "5", [(1, "5", True)]),
        _submission(2, "B", "0", [(1, "0", False)]),
    ]

    row = stats.build_exam_statistics(questions, submissions, participant_count=2)["questions"][0]

    assert row["answered_count"] == 1
    assert row["correct_count"] == 1
    assert row["correct_rate"] == 50.0
    assert row["avg_score_rate"] == 50.0


def test_discrimination_is_positive_for_a_discriminating_question() -> None:
    """高分组全对、低分组全错 → 区分度为 +100。"""
    questions = [_question_info(1, "10")]
    submissions = [
        _submission(1, "A", "10", [(1, "10", True)]),
        _submission(2, "B", "10", [(1, "10", True)]),
        _submission(3, "C", "0", [(1, "0", True)]),
        _submission(4, "D", "0", [(1, "0", True)]),
    ]

    row = stats.build_exam_statistics(questions, submissions, participant_count=4)["questions"][0]

    # n=4 → 各取 2 人
    assert row["discrimination"] == 100.0


def test_discrimination_is_negative_for_a_misleading_question() -> None:
    """高分组做错、低分组做对（题目有歧义）→ 区分度为负。"""
    questions = [_question_info(1, "10")]
    submissions = [
        _submission(1, "A", "20", [(1, "0", True)]),
        _submission(2, "B", "20", [(1, "0", True)]),
        _submission(3, "C", "10", [(1, "10", True)]),
        _submission(4, "D", "10", [(1, "10", True)]),
    ]

    row = stats.build_exam_statistics(questions, submissions, participant_count=4)["questions"][0]

    assert row["discrimination"] == -100.0


def test_discrimination_is_none_when_too_few_students() -> None:
    questions = [_question_info(1, "10")]
    submissions = [_submission(1, "A", "10", [(1, "10", True)])]

    row = stats.build_exam_statistics(questions, submissions, participant_count=1)["questions"][0]

    assert row["discrimination"] is None


def test_zero_score_question_has_no_discrimination() -> None:
    questions = [_question_info(1, "0")]
    submissions = [
        _submission(1, "A", "0", [(1, "0", True)]),
        _submission(2, "B", "0", [(1, "0", True)]),
    ]

    row = stats.build_exam_statistics(questions, submissions, participant_count=2)["questions"][0]

    assert row["discrimination"] is None
    assert row["avg_score_rate"] is None


# ---------------- 纯函数：知识点 ----------------


def test_knowledge_mastery_aggregates_and_sorts_weakest_first() -> None:
    questions = [
        _question_info(1, "10", tags=("Python", "基础")),
        _question_info(2, "10", order=2, tags=("Python",)),
    ]
    submissions = [
        _submission(1, "A", "20", [(1, "10", True), (2, "10", True)]),
        _submission(2, "B", "0", [(1, "0", True), (2, "0", True)]),
    ]

    rows = stats.knowledge_mastery(questions, submissions)
    by_tag = {item["tag"]: item for item in rows}

    assert by_tag["Python"]["question_count"] == 2
    assert by_tag["Python"]["mastery"] == 50.0
    assert by_tag["基础"]["question_count"] == 1
    assert by_tag["基础"]["mastery"] == 50.0
    # 掌握度升序：最薄弱的排最前
    assert [item["mastery"] for item in rows] == sorted(item["mastery"] for item in rows)


def test_multi_tag_question_counts_full_score_under_each_tag() -> None:
    """多标签题的满分在每个标签下都完整计入——这是掌握度视图，不是分数预算。"""
    questions = [_question_info(1, "10", tags=("A", "B"))]
    submissions = [_submission(1, "S", "10", [(1, "10", True)])]

    rows = stats.knowledge_mastery(questions, submissions)

    assert len(rows) == 2
    assert all(item["max_score"] == 10.0 for item in rows)
    assert all(item["mastery"] == 100.0 for item in rows)


def test_questions_without_tags_are_ignored() -> None:
    questions = [_question_info(1, "10")]
    submissions = [_submission(1, "S", "10", [(1, "10", True)])]

    assert stats.knowledge_mastery(questions, submissions) == []


# ---------------- 纯函数：单考生报告 ----------------


def test_student_report_rank_and_percentile() -> None:
    questions = [_question_info(1, "10")]
    submissions = [
        _submission(1, "A", "10", [(1, "10", True)]),
        _submission(2, "B", "8", [(1, "8", True)]),
        _submission(3, "C", "4", [(1, "4", True)]),
        _submission(4, "D", "0", [(1, "0", True)]),
    ]

    report = stats.build_student_report(questions, submissions, 2)

    assert report["rank"] == 2
    assert report["total_students"] == 4
    # 百分位 = 严格低于本人的人数 / 总人数：C(4) 与 D(0) 都低于 B(8) → 2/4
    assert report["percentile"] == 50.0
    assert report["max_score"] == 10.0


def test_student_report_ties_share_the_same_rank() -> None:
    """并列名次按 1,2,2,4 规则，且同分者百分位相同。"""
    questions = [_question_info(1, "10")]
    submissions = [
        _submission(1, "A", "10", [(1, "10", True)]),
        _submission(2, "B", "6", [(1, "6", True)]),
        _submission(3, "C", "6", [(1, "6", True)]),
        _submission(4, "D", "2", [(1, "2", True)]),
    ]

    second = stats.build_student_report(questions, submissions, 2)
    third = stats.build_student_report(questions, submissions, 3)

    assert second["rank"] == 2
    assert third["rank"] == 2
    assert second["percentile"] == third["percentile"] == 25.0


def test_student_report_of_top_student() -> None:
    questions = [_question_info(1, "10")]
    submissions = [
        _submission(1, "A", "10", [(1, "10", True)]),
        _submission(2, "B", "5", [(1, "5", True)]),
    ]

    report = stats.build_student_report(questions, submissions, 1)

    assert report["rank"] == 1
    assert report["percentile"] == 50.0  # 超过了 1/2 的同学


def test_student_report_includes_per_question_time() -> None:
    questions = [_question_info(1, "10")]
    submission = stats.SubmissionInfo(
        submission_id=1,
        participant_id=1,
        student_no="A",
        name="A",
        status=2,
        total_score=D(10),
        submitted_at=None,
        answers=(stats.AnswerInfo(question_id=1, score=D(10), answered=True, time_spent_sec=42),),
    )

    report = stats.build_student_report(questions, [submission], 1)

    assert report["answers"][0]["time_spent_sec"] == 42
    assert report["time_spent_sec"] == 42


def test_student_report_percentile_needs_at_least_two_students() -> None:
    """只有 1 份答卷时「超过了 0% 的同学」毫无意义，必须返回 None。"""
    questions = [_question_info(1, "10")]
    submissions = [_submission(1, "A", "10", [(1, "10", True)])]

    report = stats.build_student_report(questions, submissions, 1)

    assert report["rank"] == 1
    assert report["total_students"] == 1
    assert report["percentile"] is None


def test_student_report_unknown_submission_returns_empty() -> None:
    assert stats.build_student_report([], [], 999) == {}


def test_student_report_knowledge_radar() -> None:
    questions = [
        _question_info(1, "10", tags=("Python",)),
        _question_info(2, "10", order=2, tags=("网络",)),
    ]
    submissions = [
        _submission(1, "A", "10", [(1, "10", True), (2, "0", True)]),
        _submission(2, "B", "20", [(1, "10", True), (2, "10", True)]),
    ]

    report = stats.build_student_report(questions, submissions, 1)
    radar = {item["tag"]: item["mastery"] for item in report["knowledge"]}

    assert radar == {"Python": 100.0, "网络": 0.0}


# ---------------- 接口：统计 ----------------


def _stats(client: TestClient, exam_id: int) -> dict:
    return client.get(f"{EXAMS}/{exam_id}/stats").json()["data"]


def test_stats_requires_login(client: TestClient) -> None:
    setup_account(client)
    exam = _setup_exam(client)
    client.cookies.clear()

    response = client.get(f"{EXAMS}/{exam['id']}/stats")

    assert response.status_code == 401
    assert response.json()["code"] == 20000


def test_stats_of_unknown_exam_returns_404(client: TestClient) -> None:
    setup_account(client)

    response = client.get(f"{EXAMS}/999999/stats")

    assert response.status_code == 404
    assert response.json()["code"] == 33001


def test_stats_before_any_submission_is_all_zero(client: TestClient) -> None:
    setup_account(client)
    exam = _setup_exam(client)

    payload = _stats(client, exam["id"])

    assert payload["summary"]["participant_count"] == 2
    assert payload["summary"]["submitted_count"] == 0
    assert payload["summary"]["participation_rate"] == 0.0
    assert payload["summary"]["avg_score"] is None
    assert payload["exam"]["id"] == exam["id"]


def test_stats_after_one_of_two_submissions(client: TestClient) -> None:
    setup_account(client)
    exam = _setup_exam(client)
    ids = _question_ids(client, exam["id"])
    _answer_and_submit(client, exam, answers={ids[0]: "A", ids[1]: "对"})

    payload = _stats(client, exam["id"])
    summary = payload["summary"]

    assert summary["submitted_count"] == 1
    assert summary["participation_rate"] == 50.0
    assert summary["max_score"] == 8.0
    assert summary["avg_score"] == 8.0
    assert summary["pass_score"] == 4.8
    assert summary["passed_count"] == 1
    assert summary["pass_rate"] == 100.0
    assert summary["highest_score"] == summary["lowest_score"] == 8.0
    # 只有 1 份答卷，标准差无意义
    assert summary["std_score"] is None


def test_in_progress_submission_is_excluded_from_stats(client: TestClient) -> None:
    """仍在作答的答卷不进统计，否则参考率与平均分都会被中途状态污染。"""
    setup_account(client)
    exam = _setup_exam(client)
    _start(client, exam["token"])

    summary = _stats(client, exam["id"])["summary"]

    assert summary["submitted_count"] == 0
    assert summary["participation_rate"] == 0.0


def test_explicit_pass_score_overrides_default(client: TestClient) -> None:
    setup_account(client)
    exam = _create_exam(client, title="及格线考试", mode=2, pass_score=7)
    _import_participants(client, exam["id"])
    _import_questions(client, exam["id"], _exam_questions())
    client.patch(f"{EXAMS}/{exam['id']}", json={"status": 1})
    ids = _question_ids(client, exam["id"])
    _answer_and_submit(client, exam, answers={ids[0]: "A", ids[1]: "对"})

    summary = _stats(client, exam["id"])["summary"]

    assert summary["pass_score"] == 7.0
    assert summary["passed_count"] == 1
    assert _stats(client, exam["id"])["exam"]["pass_score"] == 7.0


async def test_question_stats_are_returned_and_persisted(
    client: TestClient, db: AsyncSession
) -> None:
    setup_account(client)
    exam = _setup_exam(client)
    ids = _question_ids(client, exam["id"])
    _answer_and_submit(client, exam, answers={ids[0]: "A", ids[1]: "对"})

    payload = _stats(client, exam["id"])
    assert len(payload["questions"]) == 2
    first = payload["questions"][0]
    assert first["correct_count"] == 1
    assert first["correct_rate"] == 100.0
    assert first["score"] == 5.0

    stored = (
        (await db.execute(select(QuestionStats).where(QuestionStats.exam_id == exam["id"])))
        .scalars()
        .all()
    )
    assert len(stored) == 2
    assert {item.question_id for item in stored} == set(ids)


async def test_exam_stats_snapshot_is_upserted(client: TestClient, db: AsyncSession) -> None:
    """重复调用统计接口不应产生多行快照，而是覆盖。"""
    setup_account(client)
    exam = _setup_exam(client)
    ids = _question_ids(client, exam["id"])
    _answer_and_submit(client, exam, answers={ids[0]: "A", ids[1]: "对"})

    _stats(client, exam["id"])
    _stats(client, exam["id"])

    rows = (
        (await db.execute(select(ExamStats).where(ExamStats.exam_id == exam["id"]))).scalars().all()
    )
    assert len(rows) == 1
    assert rows[0].submitted_count == 1
    assert rows[0].participant_count == 2
    # 规划书的 max_score / min_score 是最高分 / 最低分
    assert float(rows[0].max_score or 0) == 8.0
    assert float(rows[0].min_score or 0) == 8.0
    assert rows[0].computed_at is not None


def test_stats_reflect_manual_rescoring(client: TestClient) -> None:
    """人工评分后统计应立刻反映——这正是选择「实时计算」而非「快照 + 过期判定」的原因。"""
    setup_account(client)
    exam = _setup_exam(client, with_essay=True)
    ids = _question_ids(client, exam["id"])
    _answer_and_submit(client, exam, answers={ids[0]: "A", ids[1]: "对", ids[2]: "我的作答"})
    before = _stats(client, exam["id"])["summary"]
    assert before["avg_score"] == 8.0
    assert before["pending_review_count"] == 1

    submissions = client.get(f"{EXAMS}/{exam['id']}/submissions").json()["data"]["items"]
    detail = client.get(f"/api/exam/submissions/{submissions[0]['submission_id']}").json()["data"]
    essay = next(item for item in detail["answers"] if item["needs_manual_review"])
    client.post(f"/api/exam/answers/{essay['id']}/score", json={"score": 9})

    after = _stats(client, exam["id"])["summary"]
    assert after["avg_score"] == 17.0
    assert after["pending_review_count"] == 0
    assert after["pass_rate"] == 100.0


def test_stats_include_knowledge_rows(client: TestClient) -> None:
    setup_account(client)
    exam = _create_exam(client, title="知识点考试", mode=2)
    _import_participants(client, exam["id"])
    _import_questions(
        client,
        exam["id"],
        [
            _question(stem="Python 题", answer="A", score=5, knowledge_tags=["Python", "基础"]),
            _question(
                type=3,
                stem="网络题",
                options=[],
                answer="对",
                score=5,
                knowledge_tags=["网络"],
            ),
        ],
    )
    client.patch(f"{EXAMS}/{exam['id']}", json={"status": 1})
    ids = _question_ids(client, exam["id"])
    _answer_and_submit(client, exam, answers={ids[0]: "A", ids[1]: "对"})

    knowledge = _stats(client, exam["id"])["knowledge"]
    by_tag = {item["tag"]: item for item in knowledge}

    assert set(by_tag) == {"Python", "基础", "网络"}
    assert all(item["mastery"] == 100.0 for item in knowledge)


#: summary 里所有「比率/分数」类字段，必须都是数字而非字符串
_NUMERIC_SUMMARY_FIELDS = (
    "participation_rate",
    "pass_rate",
    "pass_score",
    "max_score",
    "avg_score",
    "median_score",
    "std_score",
    "highest_score",
    "lowest_score",
)


def test_numeric_fields_are_numbers_not_decimal_strings(client: TestClient) -> None:
    """回归护栏：``Decimal`` 会被 Pydantic 序列化成字符串（``"50.00"``）。

    ``rate()`` 返回 Decimal，若忘记转 float，前端拿到的就是字符串，
    ``50.00 + 1`` 会静默变成 ``"50.001"``。这类 bug 不会报错，只会算错。
    """
    setup_account(client)
    exam = _setup_exam(client)
    ids = _question_ids(client, exam["id"])
    _answer_and_submit(client, exam, answers={ids[0]: "A", ids[1]: "对"})

    summary = _stats(client, exam["id"])["summary"]
    for field in _NUMERIC_SUMMARY_FIELDS:
        value = summary[field]
        assert value is None or isinstance(
            value, (int, float)
        ), f"{field} 应是数字，实际是 {type(value).__name__}: {value!r}"

    for row in _stats(client, exam["id"])["questions"]:
        for field in ("score", "avg_score", "avg_score_rate", "correct_rate", "discrimination"):
            value = row[field]
            assert value is None or isinstance(
                value, (int, float)
            ), f"questions[].{field} 应是数字，实际是 {type(value).__name__}: {value!r}"


def test_report_numeric_fields_are_numbers(client: TestClient) -> None:
    setup_account(client)
    exam = _setup_exam(client)
    ids = _question_ids(client, exam["id"])
    _answer_and_submit(client, exam, answers={ids[0]: "A", ids[1]: "对"})
    sid = _submission_id(client, exam["id"])

    payload = client.get(f"{EXAMS}/{exam['id']}/report/{sid}").json()["data"]

    for field in ("total_score", "max_score"):
        assert isinstance(payload[field], (int, float)), f"{field}={payload[field]!r}"
    # 只有 1 份答卷，百分位为 None（前端显示「—」）
    assert payload["percentile"] is None
    for item in payload["knowledge"]:
        assert isinstance(item["mastery"], (int, float))


# ---------------- 接口：单考生报告 ----------------


def _submission_id(client: TestClient, exam_id: int, index: int = 0) -> int:
    return client.get(f"{EXAMS}/{exam_id}/submissions").json()["data"]["items"][index][
        "submission_id"
    ]


def test_student_report_requires_login(client: TestClient) -> None:
    setup_account(client)
    exam = _setup_exam(client)
    ids = _question_ids(client, exam["id"])
    _answer_and_submit(client, exam, answers={ids[0]: "A"})
    sid = _submission_id(client, exam["id"])
    client.cookies.clear()

    response = client.get(f"{EXAMS}/{exam['id']}/report/{sid}")

    assert response.status_code == 401


def test_student_report_content(client: TestClient) -> None:
    setup_account(client)
    exam = _setup_exam(client)
    ids = _question_ids(client, exam["id"])
    _answer_and_submit(client, exam, answers={ids[0]: "A", ids[1]: "对"})
    sid = _submission_id(client, exam["id"])

    payload = client.get(f"{EXAMS}/{exam['id']}/report/{sid}").json()["data"]

    assert payload["student_no"] == "20260001"
    assert payload["rank"] == 1
    assert payload["total_students"] == 1
    assert payload["max_score"] == 8.0
    assert len(payload["answers"]) == 2
    # 报告给人看，必须带题干、作答原文与参考答案
    first = payload["answers"][0]
    assert first["stem"]
    assert first["type_label"]
    assert first["user_answer"] == "A"
    assert first["reference_answer"] == "A"
    # 每题耗时来自首次保存（`_answer_and_submit` 传的是 12 秒）
    assert first["time_spent_sec"] == 12
    assert payload["time_spent_sec"] == 24  # 两题各 12 秒
    assert payload["exam"]["title"] == exam["title"]


def test_student_report_rejects_in_progress_submission(client: TestClient) -> None:
    setup_account(client)
    exam = _setup_exam(client)
    started = _start(client, exam["token"]).json()["data"]

    response = client.get(f"{EXAMS}/{exam['id']}/report/{started['submission_id']}")

    assert response.status_code == 409
    assert response.json()["code"] == 33006


def test_student_report_unknown_submission_returns_404(client: TestClient) -> None:
    setup_account(client)
    exam = _setup_exam(client)

    response = client.get(f"{EXAMS}/{exam['id']}/report/999999")

    assert response.status_code == 404


def test_student_report_submission_of_other_exam_returns_404(client: TestClient) -> None:
    setup_account(client)
    first = _setup_exam(client)
    ids = _question_ids(client, first["id"])
    _answer_and_submit(client, first, answers={ids[0]: "A"})
    sid = _submission_id(client, first["id"])
    second = _setup_exam(client)

    response = client.get(f"{EXAMS}/{second['id']}/report/{sid}")

    assert response.status_code == 404


def test_student_report_includes_proctor_counts(client: TestClient) -> None:
    setup_account(client)
    exam = _setup_exam(client)
    started = _start(client, exam["token"]).json()["data"]
    token = started["submission_token"]
    client.post(
        f"/api/exam/take/{exam['token']}/events",
        json={
            "submission_token": token,
            "events": [
                {"event_type": "tab_hidden"},
                {"event_type": "tab_hidden"},
                {"event_type": "heartbeat"},
            ],
        },
    )
    ids = _question_ids(client, exam["id"])
    client.post(
        f"/api/exam/take/{exam['token']}/save",
        json={"submission_token": token, "question_id": ids[0], "user_answer": "A"},
    )
    client.post(f"/api/exam/take/{exam['token']}/submit", json={"submission_token": token})

    payload = client.get(f"{EXAMS}/{exam['id']}/report/{started['submission_id']}").json()["data"]

    assert payload["proctor"]["tab_hidden_count"] == 2
    # 心跳不算异常
    assert payload["proctor"]["anomaly_count"] == 2
    assert payload["proctor"]["snapshot_count"] == 0
    assert payload["proctor"]["latest_snapshot"] is None


# ---------------- 接口：行为异常标记 ----------------


def _report_client_info(
    client: TestClient, exam: dict, submission_token: str, *, ip: str, fingerprint: str
) -> None:
    client.post(
        f"/api/exam/take/{exam['token']}/client-info",
        json={"submission_token": submission_token, "fingerprint": fingerprint},
        headers={"X-Forwarded-For": ip},
    )


def test_shared_ip_is_flagged_but_not_treated_as_strong_evidence(
    client: TestClient,
) -> None:
    """机房共用出口 IP 是常态，只标记不判定。"""
    setup_account(client)
    exam = _setup_exam(client)
    first = _start(client, exam["token"]).json()["data"]
    second = _start(client, exam["token"], name="李四", student_no="20260002").json()["data"]
    _report_client_info(
        client, exam, first["submission_token"], ip="203.0.113.7", fingerprint="fp-a"
    )
    _report_client_info(
        client, exam, second["submission_token"], ip="203.0.113.7", fingerprint="fp-b"
    )

    shared = _stats(client, exam["id"])["shared_identities"]

    assert [item["ip"] for item in shared["ip_groups"]] == ["203.0.113.7"]
    assert shared["ip_groups"][0]["count"] == 2
    # 指纹不同 → 不是强证据
    assert shared["strong_groups"] == []
    assert shared["flagged_student_nos"] == ["20260001", "20260002"]


def test_same_ip_and_fingerprint_is_a_strong_signal(client: TestClient) -> None:
    """同一 IP **且**同一指纹下出现多个学号 = 同一台设备换了学号登录。"""
    setup_account(client)
    exam = _setup_exam(client)
    first = _start(client, exam["token"]).json()["data"]
    second = _start(client, exam["token"], name="李四", student_no="20260002").json()["data"]
    for started in (first, second):
        _report_client_info(
            client, exam, started["submission_token"], ip="198.51.100.9", fingerprint="fp-x"
        )

    shared = _stats(client, exam["id"])["shared_identities"]

    assert len(shared["strong_groups"]) == 1
    assert shared["strong_groups"][0]["ip"] == "198.51.100.9"
    assert shared["strong_groups"][0]["student_nos"] == ["20260001", "20260002"]


def test_distinct_devices_produce_no_groups(client: TestClient) -> None:
    setup_account(client)
    exam = _setup_exam(client)
    first = _start(client, exam["token"]).json()["data"]
    second = _start(client, exam["token"], name="李四", student_no="20260002").json()["data"]
    _report_client_info(
        client, exam, first["submission_token"], ip="203.0.113.1", fingerprint="fp-1"
    )
    _report_client_info(
        client, exam, second["submission_token"], ip="203.0.113.2", fingerprint="fp-2"
    )

    shared = _stats(client, exam["id"])["shared_identities"]

    assert shared["ip_groups"] == []
    assert shared["fingerprint_groups"] == []
    assert shared["strong_groups"] == []
    assert shared["flagged_student_nos"] == []


def test_no_client_info_produces_empty_groups(client: TestClient) -> None:
    setup_account(client)
    exam = _setup_exam(client)

    shared = _stats(client, exam["id"])["shared_identities"]

    assert shared["flagged_student_nos"] == []


def test_proctor_event_type_constant_used_by_report() -> None:
    """报告里的异常口径必须与监控面板一致。"""
    assert ProctorEventType.TAB_HIDDEN in ProctorEventType.ANOMALY_TYPES
    assert ProctorEventType.HEARTBEAT not in ProctorEventType.ANOMALY_TYPES
