"""考试模块请求 / 响应模型。

**答案不下发**：刷题/考试用的题目视图（``question_public_payload``）不含
``answer`` 与 ``analysis``，只有判题接口才会返回，避免考生直接从前端拿到答案。
"""

from __future__ import annotations

import re
from datetime import datetime
from decimal import Decimal
from typing import Any

from pydantic import BaseModel, Field, field_validator, model_validator

from app.core.utils import to_db_utc, to_iso8601
from app.modules.exam.grading import normalize_judge_answer
from app.modules.exam.models import (
    QUESTION_TYPE_LABELS,
    Exam,
    ExamQuestion,
    QuestionType,
)

_LETTERS = re.compile(r"[A-Za-z]")
MAX_QUESTIONS_PER_IMPORT = 500
MAX_OPTIONS = 8


# ---------------- 题目 ----------------


class QuestionOption(BaseModel):
    key: str = Field(min_length=1, max_length=8)
    text: str = Field(min_length=1, max_length=2000)


class QuestionIn(BaseModel):
    """导入用的单道题目。"""

    type: int = Field(ge=1, le=6)
    stem: str = Field(min_length=1)
    options: list[QuestionOption] = Field(default_factory=list, max_length=MAX_OPTIONS)
    answer: str | None = None
    analysis: str | None = None
    knowledge_tags: list[str] = Field(default_factory=list, max_length=20)
    score: Decimal = Field(default=Decimal("0"), ge=0, le=Decimal("999.99"))
    order_no: int | None = None

    @field_validator("stem")
    @classmethod
    def _strip_stem(cls, value: str) -> str:
        stripped = value.strip()
        if not stripped:
            raise ValueError("题干不能为空")
        return stripped

    @model_validator(mode="after")
    def _check_by_type(self) -> QuestionIn:
        if self.type in {QuestionType.SINGLE, QuestionType.MULTIPLE}:
            if len(self.options) < 2:
                raise ValueError("选择题至少需要 2 个选项")
            # 先收窄为 str，后续比较才能通过类型检查
            answer = (self.answer or "").strip()
            if not answer:
                raise ValueError("选择题必须提供答案")
            option_keys = {option.key.strip().upper() for option in self.options}
            answer_letters = set(_LETTERS.findall(answer.upper()))
            if not answer_letters:
                raise ValueError("选择题答案应为选项字母，如 A 或 A,C")
            unknown = answer_letters - option_keys
            if unknown:
                raise ValueError(f"答案中的 {','.join(sorted(unknown))} 不在选项里")
        elif self.type == QuestionType.JUDGE:
            answer = (self.answer or "").strip()
            if not answer:
                raise ValueError("判断题必须提供答案")
            if normalize_judge_answer(answer) not in {"对", "错"}:
                raise ValueError("判断题答案应为 对/错（或 true/false、是/否）")
        return self


class QuestionImportRequest(BaseModel):
    """以 JSON 请求体导入题目。"""

    questions: list[QuestionIn] = Field(min_length=1, max_length=MAX_QUESTIONS_PER_IMPORT)
    replace: bool = Field(default=False, description="是否先清空该考试已有题目")


# ---------------- 考试 ----------------


class ExamCreate(BaseModel):
    title: str = Field(min_length=1, max_length=255)
    token: str | None = Field(default=None, max_length=32)
    mode: int = Field(default=1, ge=1, le=2)
    duration_min: int | None = Field(default=None, ge=1, le=1440)
    start_at: datetime | None = None
    end_at: datetime | None = None
    status: int = Field(default=0, ge=0, le=2)
    pass_score: Decimal | None = Field(default=None, ge=0, le=Decimal("9999.99"))

    @field_validator("token")
    @classmethod
    def _clean_token(cls, value: str | None) -> str | None:
        if value is None:
            return None
        token = value.strip()
        if not token:
            return None
        if not re.fullmatch(r"[A-Za-z0-9_-]{8,32}", token):
            raise ValueError("token 只能包含字母、数字、下划线与连字符，长度 8–32")
        return token

    @field_validator("start_at", "end_at")
    @classmethod
    def _normalize_time(cls, value: datetime | None) -> datetime | None:
        return to_db_utc(value) if value is not None else None


class ExamUpdate(BaseModel):
    """部分更新。"""

    title: str | None = Field(default=None, min_length=1, max_length=255)
    mode: int | None = Field(default=None, ge=1, le=2)
    duration_min: int | None = Field(default=None, ge=1, le=1440)
    start_at: datetime | None = None
    end_at: datetime | None = None
    status: int | None = Field(default=None, ge=0, le=2)
    pass_score: Decimal | None = Field(default=None, ge=0, le=Decimal("9999.99"))

    @field_validator("start_at", "end_at")
    @classmethod
    def _normalize_time(cls, value: datetime | None) -> datetime | None:
        return to_db_utc(value) if value is not None else None


class JudgeRequest(BaseModel):
    """刷题模式的单题判题请求。"""

    question_id: int
    user_answer: str | None = Field(default=None, max_length=20000)
    #: 匿名学习者标识（浏览器本地随机 UUID），带它判题才登记错题本
    learner_key: str | None = Field(default=None, max_length=64)

    @field_validator("learner_key")
    @classmethod
    def _clean_learner_key(cls, value: str | None) -> str | None:
        if value is None:
            return None
        key = value.strip()
        if not key:
            return None
        if not re.fullmatch(r"[A-Za-z0-9-]{8,64}", key):
            raise ValueError("learner_key 只能包含字母、数字与连字符，长度 8–64")
        return key


class WrongBookReviewRequest(BaseModel):
    """错题复习作答：客观题服务端判卷；主观题（无法自动判卷）由学习者自评。"""

    learner_key: str = Field(min_length=8, max_length=64)
    question_id: int
    user_answer: str | None = Field(default=None, max_length=20000)
    #: 仅主观题需要：对照解析后的自评结果；客观题该字段被忽略
    passed: bool | None = None

    @field_validator("learner_key")
    @classmethod
    def _clean_learner_key(cls, value: str) -> str:
        if not re.fullmatch(r"[A-Za-z0-9-]{8,64}", value):
            raise ValueError("learner_key 只能包含字母、数字与连字符，长度 8–64")
        return value


# ---------------- 考试模式 ----------------


class StartExamRequest(BaseModel):
    """进入考试：名单校验 + 知情同意（规划书 11.3 / 11.11）。"""

    name: str = Field(min_length=1, max_length=64)
    student_no: str = Field(min_length=1, max_length=64)
    consent: bool = Field(description="是否已同意知情同意书，必须为 true")

    @field_validator("name", "student_no")
    @classmethod
    def _strip(cls, value: str) -> str:
        stripped = value.strip()
        if not stripped:
            raise ValueError("不能为空")
        return stripped

    @field_validator("consent")
    @classmethod
    def _must_consent(cls, value: bool) -> bool:
        if not value:
            raise ValueError("需要同意知情同意书才能开始考试")
        return value


class SaveAnswerRequest(BaseModel):
    """作答阶段保存单题（不判分，判分在提交时进行）。"""

    submission_token: str = Field(min_length=1)
    question_id: int
    user_answer: str | None = Field(default=None, max_length=20000)
    revision: int | None = Field(default=None, ge=1, le=9007199254740991)
    time_spent_sec: int | None = Field(default=None, ge=0, le=86400)


class SubmitExamRequest(BaseModel):
    submission_token: str = Field(min_length=1)


class ScoreAnswerRequest(BaseModel):
    """人工评分。"""

    score: Decimal = Field(ge=0, le=Decimal("999.99"))
    comment: str | None = Field(default=None, max_length=2000)


class ExamPurgeRequest(BaseModel):
    """彻底删除（规划书 11.9）。

    必须逐字输入考试标题：这是用户唯一能确定「删对了」的依据，
    也把「手滑点一下」和「确实要删这场」区分开。
    """

    title: str = Field(min_length=1, max_length=255, description="逐字输入考试标题以确认")


# ---------------- 序列化 ----------------


def exam_payload(exam: Exam, *, question_count: int | None = None) -> dict[str, Any]:
    payload: dict[str, Any] = {
        "id": exam.id,
        "title": exam.title,
        "token": exam.token,
        "mode": int(exam.mode),
        "duration_min": exam.duration_min,
        "start_at": to_iso8601(exam.start_at),
        "end_at": to_iso8601(exam.end_at),
        "status": int(exam.status),
        "pass_score": float(exam.pass_score) if exam.pass_score is not None else None,
        "archived": bool(exam.archived),
        "archived_at": to_iso8601(exam.archived_at),
        "deleted_at": to_iso8601(exam.deleted_at),
        "created_at": to_iso8601(exam.created_at),
    }
    if question_count is not None:
        payload["question_count"] = question_count
    return payload


def question_payload(question: ExamQuestion, *, include_answer: bool) -> dict[str, Any]:
    """题目视图。``include_answer=False`` 时**不含答案与解析**。"""
    payload: dict[str, Any] = {
        "id": question.id,
        "order_no": question.order_no,
        "type": int(question.type),
        "type_label": QUESTION_TYPE_LABELS.get(int(question.type), "未知"),
        "stem": question.stem,
        "options": list(question.options or []),
        "score": float(question.score or 0),
        "knowledge_tags": list(question.knowledge_tags or []),
    }
    if include_answer:
        payload["answer"] = question.answer
        payload["analysis"] = question.analysis
    return payload


def take_info_payload(exam: Exam, *, question_count: int, ended: bool = False) -> dict[str, Any]:
    """考生入口信息（不含答案）。

    ``ended`` 区分「链接失效」与「考试已结束」：后者仍要允许考生查询成绩，
    前端据此保留一个「考试已结束 · 查询成绩」面板，而不是整页 404。
    """
    return {
        "title": exam.title,
        "token": exam.token,
        "mode": int(exam.mode),
        "mode_label": "刷题" if int(exam.mode) == 1 else "考试",
        "status": int(exam.status),
        "duration_min": exam.duration_min,
        "question_count": question_count,
        "total_score": 0.0,
        "ended": ended,
    }
