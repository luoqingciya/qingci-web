"""防作弊监控与统计分析相关的 ORM 模型（规划书 5.6 的监控部分）。

```
exam_submissions ──< exam_client_info      （一次考试的环境快照，一份答卷一条）
                  ──< proctor_events       （切屏、心跳、抓拍等事件流）
                  ──< proctor_snapshots    （屏幕抓拍文件）
exams ──< exam_stats（单场统计快照，一场一条）
      ──< question_stats（单场每题统计）
```

统计两表在本阶段先建表，计算与展示属 P7b。
"""

from __future__ import annotations

from datetime import datetime
from decimal import Decimal
from typing import Any

from sqlalchemy import (
    JSON,
    BigInteger,
    DateTime,
    ForeignKey,
    Index,
    Integer,
    Numeric,
    String,
    UniqueConstraint,
)
from sqlalchemy.orm import Mapped, mapped_column

from app.core.database import Base


class ExamClientInfo(Base):
    """考生环境信息（规划书 11.6）。前端解析后上报，后端只存结果。"""

    __tablename__ = "exam_client_info"
    __table_args__ = (UniqueConstraint("submission_id", name="uq_exam_client_info_submission"),)

    id: Mapped[int] = mapped_column(BigInteger, primary_key=True, autoincrement=True)
    submission_id: Mapped[int] = mapped_column(
        BigInteger,
        ForeignKey("exam_submissions.id", ondelete="CASCADE"),
        nullable=False,
        index=True,
    )
    ip: Mapped[str | None] = mapped_column(String(64))
    ip_region: Mapped[str | None] = mapped_column(String(64))
    user_agent: Mapped[str | None] = mapped_column(String(512))
    os_name: Mapped[str | None] = mapped_column(String(64))
    os_version: Mapped[str | None] = mapped_column(String(64))
    browser_name: Mapped[str | None] = mapped_column(String(64))
    browser_version: Mapped[str | None] = mapped_column(String(64))
    device_type: Mapped[str | None] = mapped_column(String(32))
    screen: Mapped[str | None] = mapped_column(String(32))
    pixel_ratio: Mapped[Decimal | None] = mapped_column(Numeric(3, 2))
    language: Mapped[str | None] = mapped_column(String(32))
    timezone: Mapped[str | None] = mapped_column(String(64))
    fingerprint: Mapped[str | None] = mapped_column(String(128))
    created_at: Mapped[datetime] = mapped_column(DateTime, nullable=False)


class ProctorEvent(Base):
    """监考事件流（切屏、失焦、心跳、抓拍、屏幕共享降级）。"""

    __tablename__ = "proctor_events"
    __table_args__ = (
        # 心跳取最新 / 事件计数 / 在线判定都按「答卷 × 事件类型」切，
        # 复合索引让 GROUP BY submission_id + MAX(id) 走索引内扫描，
        # 而不是把一场考试的全部事件行拉出来排序。
        Index("ix_proctor_events_submission_event", "submission_id", "event_type"),
    )

    id: Mapped[int] = mapped_column(BigInteger, primary_key=True, autoincrement=True)
    submission_id: Mapped[int] = mapped_column(
        BigInteger,
        ForeignKey("exam_submissions.id", ondelete="CASCADE"),
        nullable=False,
        index=True,
    )
    #: tab_hidden / window_blur / heartbeat / snapshot /
    #: screen_share_denied / screen_share_stopped / screen_share_unsupported
    event_type: Mapped[str] = mapped_column(String(32), nullable=False, index=True)
    payload: Mapped[dict[str, Any] | None] = mapped_column(JSON)
    #: 前端时间与服务端时间都记录：前者用于还原现场，后者用于防篡改
    occurred_at: Mapped[datetime | None] = mapped_column(DateTime)
    server_at: Mapped[datetime] = mapped_column(DateTime, nullable=False)


class ProctorSnapshot(Base):
    """屏幕抓拍文件。"""

    __tablename__ = "proctor_snapshots"

    id: Mapped[int] = mapped_column(BigInteger, primary_key=True, autoincrement=True)
    submission_id: Mapped[int] = mapped_column(
        BigInteger,
        ForeignKey("exam_submissions.id", ondelete="CASCADE"),
        nullable=False,
        index=True,
    )
    file_path: Mapped[str] = mapped_column(String(255), nullable=False)
    file_size: Mapped[int | None] = mapped_column(Integer)
    # 过期抓拍清理按时间范围扫描，缺索引会退化成全表扫描
    captured_at: Mapped[datetime] = mapped_column(DateTime, nullable=False, index=True)
    ip: Mapped[str | None] = mapped_column(String(64))


class ExamStats(Base):
    """单场考试统计快照（规划书 11.7），一场一条。"""

    __tablename__ = "exam_stats"
    __table_args__ = (UniqueConstraint("exam_id", name="uq_exam_stats_exam"),)

    id: Mapped[int] = mapped_column(BigInteger, primary_key=True, autoincrement=True)
    exam_id: Mapped[int] = mapped_column(
        BigInteger, ForeignKey("exams.id", ondelete="CASCADE"), nullable=False
    )
    participant_count: Mapped[int] = mapped_column(Integer, nullable=False, default=0)
    submitted_count: Mapped[int] = mapped_column(Integer, nullable=False, default=0)
    avg_score: Mapped[Decimal | None] = mapped_column(Numeric(6, 2))
    median_score: Mapped[Decimal | None] = mapped_column(Numeric(6, 2))
    std_score: Mapped[Decimal | None] = mapped_column(Numeric(6, 2))
    max_score: Mapped[Decimal | None] = mapped_column(Numeric(6, 2))
    min_score: Mapped[Decimal | None] = mapped_column(Numeric(6, 2))
    pass_rate: Mapped[Decimal | None] = mapped_column(Numeric(5, 2))
    score_distribution: Mapped[dict[str, Any] | None] = mapped_column(JSON)
    computed_at: Mapped[datetime] = mapped_column(DateTime, nullable=False)


class QuestionStats(Base):
    """单场考试内每道题的统计（规划书 11.7）。"""

    __tablename__ = "question_stats"
    __table_args__ = (
        UniqueConstraint("exam_id", "question_id", name="uq_question_stats_exam_question"),
    )

    id: Mapped[int] = mapped_column(BigInteger, primary_key=True, autoincrement=True)
    exam_id: Mapped[int] = mapped_column(
        BigInteger,
        ForeignKey("exams.id", ondelete="CASCADE"),
        nullable=False,
        index=True,
    )
    question_id: Mapped[int] = mapped_column(
        BigInteger,
        ForeignKey("exam_questions.id", ondelete="CASCADE"),
        nullable=False,
    )
    answered_count: Mapped[int] = mapped_column(Integer, nullable=False, default=0)
    correct_count: Mapped[int] = mapped_column(Integer, nullable=False, default=0)
    avg_score_rate: Mapped[Decimal | None] = mapped_column(Numeric(5, 2))
    #: 区分度 = 高分组得分率 − 低分组得分率（各取 27%）
    discrimination: Mapped[Decimal | None] = mapped_column(Numeric(5, 2))
    computed_at: Mapped[datetime] = mapped_column(DateTime, nullable=False)


class ProctorEventType:
    """事件类型常量，避免各处写字符串字面量。"""

    TAB_HIDDEN = "tab_hidden"
    WINDOW_BLUR = "window_blur"
    HEARTBEAT = "heartbeat"
    SNAPSHOT = "snapshot"
    SCREEN_SHARE_DENIED = "screen_share_denied"
    SCREEN_SHARE_STOPPED = "screen_share_stopped"
    SCREEN_SHARE_UNSUPPORTED = "screen_share_unsupported"
    CLIENT_INFO = "client_info"

    # 防作弊约束类事件（规划书 11.10）。前端拦截到就上报，是否处置由监考人判断——
    # 这些只是「可疑信号」，不自动判违规。
    FULLSCREEN_EXIT = "fullscreen_exit"
    PASTE_BLOCKED = "paste_blocked"
    DUPLICATE_TAB = "duplicate_tab"

    #: 计入「异常」的事件类型（心跳与抓拍不算异常）
    ANOMALY_TYPES = frozenset(
        {
            TAB_HIDDEN,
            WINDOW_BLUR,
            SCREEN_SHARE_DENIED,
            SCREEN_SHARE_STOPPED,
            SCREEN_SHARE_UNSUPPORTED,
            FULLSCREEN_EXIT,
            PASTE_BLOCKED,
            DUPLICATE_TAB,
        }
    )

    #: 允许上报的全部类型（白名单，拒绝前端塞任意字符串）
    ALL_TYPES = ANOMALY_TYPES | {HEARTBEAT, SNAPSHOT, CLIENT_INFO}


#: 心跳间隔（秒）与判定在线的宽限倍数：连续 3 次未上报即视为离线
HEARTBEAT_INTERVAL_SECONDS = 15
OFFLINE_AFTER_SECONDS = HEARTBEAT_INTERVAL_SECONDS * 3


__all__ = [
    "HEARTBEAT_INTERVAL_SECONDS",
    "OFFLINE_AFTER_SECONDS",
    "ExamClientInfo",
    "ExamStats",
    "ProctorEvent",
    "ProctorEventType",
    "ProctorSnapshot",
    "QuestionStats",
]
