"""防作弊监控数据访问层：环境信息、事件流、抓拍、统计快照。

聚合查询刻意做成「按维度取原始行、在 Python 里归并」，而不是一条大 SQL：
一场考试的考生数是班级规模（几十人），一次全量拉取的代价远低于 SQL 复杂度，
而可读性与可测试性收益明显。
"""

from __future__ import annotations

from collections.abc import Sequence
from datetime import datetime
from typing import Any

from sqlalchemy import delete, func, select
from sqlalchemy.dialects.mysql import insert as mysql_insert
from sqlalchemy.ext.asyncio import AsyncSession

from app.core.utils import utc_now_naive
from app.modules.exam.proctor_models import (
    ExamClientInfo,
    ExamStats,
    ProctorEvent,
    ProctorEventType,
    ProctorSnapshot,
    QuestionStats,
)
from app.modules.exam.submission_models import ExamAnswer, ExamSubmission

# ---------------- 环境信息 ----------------


async def get_client_info(db: AsyncSession, submission_id: int) -> ExamClientInfo | None:
    result = await db.execute(
        select(ExamClientInfo).where(ExamClientInfo.submission_id == submission_id)
    )
    return result.scalar_one_or_none()


async def upsert_client_info(db: AsyncSession, submission_id: int, **fields: Any) -> ExamClientInfo:
    """写入或覆盖环境信息。

    考生刷新页面会重新上报，故按 ``submission_id`` 覆盖而非追加：
    一份答卷只保留最后一次采集到的环境，避免面板里出现重复行。
    """
    # 同样用原生 upsert：两个标签页同时刷新会各上报一次，
    # 「先查后插」下第二个必然撞 uq_exam_client_info_submission 变成 500。
    await db.execute(
        mysql_insert(ExamClientInfo)
        .values(submission_id=submission_id, created_at=utc_now_naive(), **fields)
        .on_duplicate_key_update(**fields)
    )
    await db.flush()
    row = await get_client_info(db, submission_id)
    if row is None:  # pragma: no cover - 刚 upsert 过却查不到只可能是并发删除
        raise RuntimeError("环境信息写入后读取失败")
    return row


async def list_client_info(db: AsyncSession, exam_id: int) -> list[ExamClientInfo]:
    result = await db.execute(
        select(ExamClientInfo)
        .join(ExamSubmission, ExamSubmission.id == ExamClientInfo.submission_id)
        .where(ExamSubmission.exam_id == exam_id)
    )
    return list(result.scalars().all())


# ---------------- 事件流 ----------------


def build_event(
    *,
    submission_id: int,
    event_type: str,
    payload: dict[str, Any] | None = None,
    occurred_at: datetime | None = None,
) -> ProctorEvent:
    return ProctorEvent(
        submission_id=submission_id,
        event_type=event_type,
        payload=payload,
        occurred_at=occurred_at,
        server_at=utc_now_naive(),
    )


async def add_events(db: AsyncSession, rows: Sequence[ProctorEvent]) -> int:
    if not rows:
        return 0
    db.add_all(list(rows))
    await db.flush()
    return len(rows)


async def count_events_grouped(db: AsyncSession, exam_id: int) -> dict[tuple[int, str], int]:
    """按 (答卷, 事件类型) 统计条数。"""
    result = await db.execute(
        select(ProctorEvent.submission_id, ProctorEvent.event_type, func.count())
        .join(ExamSubmission, ExamSubmission.id == ProctorEvent.submission_id)
        .where(ExamSubmission.exam_id == exam_id)
        .group_by(ProctorEvent.submission_id, ProctorEvent.event_type)
    )
    return {(int(sid), str(etype)): int(count) for sid, etype, count in result.all()}


async def last_server_at_grouped(
    db: AsyncSession, exam_id: int, *, event_type: str | None = None
) -> dict[int, datetime]:
    """各答卷最近一次事件的服务端时间，可按类型过滤（用于在线判定）。"""
    stmt = (
        select(ProctorEvent.submission_id, func.max(ProctorEvent.server_at))
        .join(ExamSubmission, ExamSubmission.id == ProctorEvent.submission_id)
        .where(ExamSubmission.exam_id == exam_id)
        .group_by(ProctorEvent.submission_id)
    )
    if event_type is not None:
        stmt = stmt.where(ProctorEvent.event_type == event_type)
    result = await db.execute(stmt)
    return {int(sid): stamp for sid, stamp in result.all() if stamp is not None}


async def latest_heartbeat_payloads(db: AsyncSession, exam_id: int) -> dict[int, dict[str, Any]]:
    """各答卷最近一条心跳的 payload（面板用它显示「当前题号」）。

    心跳每 15 秒一条（``HEARTBEAT_INTERVAL_SECONDS``），一场 2 小时的考试 × 50 人
    就是约 24 万行。直接把全部心跳行拉进内存只为取每人最新一条，监控面板每 10 秒
    轮询一次时是不可接受的。这里先用 ``GROUP BY + MAX(id)`` 求出每人最新心跳的
    主键（``(submission_id, event_type)`` 复合索引让这一步是索引内的松散扫描），
    再按主键回查 payload——返回行数从「全部心跳」降到「答卷数」。
    """
    latest_ids = (
        select(func.max(ProctorEvent.id))
        .join(ExamSubmission, ExamSubmission.id == ProctorEvent.submission_id)
        .where(
            ExamSubmission.exam_id == exam_id,
            ProctorEvent.event_type == ProctorEventType.HEARTBEAT,
        )
        .group_by(ProctorEvent.submission_id)
    ).scalar_subquery()
    result = await db.execute(
        select(ProctorEvent.submission_id, ProctorEvent.payload).where(
            ProctorEvent.id.in_(latest_ids)
        )
    )
    return {
        int(submission_id): payload
        for submission_id, payload in result.all()
        if isinstance(payload, dict)
    }


# ---------------- 抓拍 ----------------


async def count_snapshots(db: AsyncSession, submission_id: int, *, for_update: bool = False) -> int:
    stmt = (
        select(func.count())
        .select_from(ProctorSnapshot)
        .where(ProctorSnapshot.submission_id == submission_id)
    )
    if for_update:
        stmt = stmt.with_for_update()
    result = await db.execute(stmt)
    return int(result.scalar_one())


async def count_snapshots_by_exam(db: AsyncSession, exam_id: int) -> int:
    """一场考试的全部抓拍数（删除预览用，只要数量）。"""
    result = await db.execute(
        select(func.count())
        .select_from(ProctorSnapshot)
        .join(ExamSubmission, ExamSubmission.id == ProctorSnapshot.submission_id)
        .where(ExamSubmission.exam_id == exam_id)
    )
    return int(result.scalar_one())


async def add_snapshot(
    db: AsyncSession,
    *,
    submission_id: int,
    file_path: str,
    file_size: int | None,
    ip: str | None,
) -> ProctorSnapshot:
    snapshot = ProctorSnapshot(
        submission_id=submission_id,
        file_path=file_path,
        file_size=file_size,
        captured_at=utc_now_naive(),
        ip=ip,
    )
    db.add(snapshot)
    await db.flush()
    return snapshot


async def get_snapshot(db: AsyncSession, snapshot_id: int) -> ProctorSnapshot | None:
    result = await db.execute(select(ProctorSnapshot).where(ProctorSnapshot.id == snapshot_id))
    return result.scalar_one_or_none()


async def list_snapshots(db: AsyncSession, exam_id: int) -> list[ProctorSnapshot]:
    """一场考试的全部抓拍，按 id 升序（便于在 Python 里取每人最新一张）。"""
    result = await db.execute(
        select(ProctorSnapshot)
        .join(ExamSubmission, ExamSubmission.id == ProctorSnapshot.submission_id)
        .where(ExamSubmission.exam_id == exam_id)
        .order_by(ProctorSnapshot.id)
    )
    return list(result.scalars().all())


async def snapshot_ids_grouped(db: AsyncSession, exam_id: int) -> dict[int, list[int]]:
    """各答卷的抓拍 id 列表（统计页与导出只要 id，不必把整行拖回内存）。"""
    result = await db.execute(
        select(ProctorSnapshot.submission_id, ProctorSnapshot.id)
        .join(ExamSubmission, ExamSubmission.id == ProctorSnapshot.submission_id)
        .where(ExamSubmission.exam_id == exam_id)
        .order_by(ProctorSnapshot.id)
    )
    grouped: dict[int, list[int]] = {}
    for submission_id, snapshot_id in result.all():
        grouped.setdefault(int(submission_id), []).append(int(snapshot_id))
    return grouped


async def list_snapshots_for_submission(
    db: AsyncSession, submission_id: int, *, limit: int = 30
) -> list[ProctorSnapshot]:
    result = await db.execute(
        select(ProctorSnapshot)
        .where(ProctorSnapshot.submission_id == submission_id)
        .order_by(ProctorSnapshot.id.desc())
        .limit(limit)
    )
    return list(result.scalars().all())


# ---------------- 作答进度（面板用） ----------------


async def count_answered_grouped(db: AsyncSession, exam_id: int) -> dict[int, int]:
    """各答卷的已答题数（空串与纯空白不算已答）。"""
    result = await db.execute(
        select(ExamAnswer.submission_id, func.count())
        .join(ExamSubmission, ExamSubmission.id == ExamAnswer.submission_id)
        .where(
            ExamSubmission.exam_id == exam_id,
            ExamAnswer.user_answer.isnot(None),
            func.length(func.trim(ExamAnswer.user_answer)) > 0,
        )
        .group_by(ExamAnswer.submission_id)
    )
    return {int(sid): int(count) for sid, count in result.all()}


# ---------------- 统计快照（P7b 计算，此处只建表读写） ----------------


async def get_exam_stats(db: AsyncSession, exam_id: int) -> ExamStats | None:
    result = await db.execute(select(ExamStats).where(ExamStats.exam_id == exam_id))
    return result.scalar_one_or_none()


async def list_question_stats(db: AsyncSession, exam_id: int) -> list[QuestionStats]:
    result = await db.execute(
        select(QuestionStats).where(QuestionStats.exam_id == exam_id).order_by(QuestionStats.id)
    )
    return list(result.scalars().all())


async def replace_exam_stats(db: AsyncSession, exam_id: int, values: dict[str, Any]) -> ExamStats:
    """写入或覆盖单场统计（一场一条，重复计算即覆盖）。"""
    existing = await get_exam_stats(db, exam_id)
    if existing is None:
        existing = ExamStats(exam_id=exam_id, computed_at=utc_now_naive(), **values)
        db.add(existing)
    else:
        for key, value in values.items():
            setattr(existing, key, value)
        existing.computed_at = utc_now_naive()
    await db.flush()
    return existing


async def replace_question_stats(
    db: AsyncSession, exam_id: int, rows: Sequence[dict[str, Any]]
) -> int:
    """整体替换单场每题统计：先删后插，避免残留已删除题目的旧行。"""
    existing = {item.question_id: item for item in await list_question_stats(db, exam_id)}
    for values in rows:
        question_id = int(values["question_id"])
        item = existing.pop(question_id, None)
        if item is None:
            db.add(QuestionStats(exam_id=exam_id, computed_at=utc_now_naive(), **values))
        else:
            for key, value in values.items():
                setattr(item, key, value)
            item.computed_at = utc_now_naive()
    for stale in existing.values():
        await db.delete(stale)
    await db.flush()
    return len(rows)


# ---------------- 保留期清理 ----------------


async def list_snapshots_before(
    db: AsyncSession,
    cutoff: datetime,
    *,
    after_id: int = 0,
    limit: int = 500,
) -> list[ProctorSnapshot]:
    """按 id 游标取「抓拍时间早于 cutoff」的记录。

    用游标（``id > after_id``）而不是 offset：清理过程会边删边推进，
    offset 分页在删除后会跳过记录；而且删不掉的文件必须留在库里等下次重试，
    游标能保证这些记录不会让循环原地打转。
    """
    result = await db.execute(
        select(ProctorSnapshot)
        .where(ProctorSnapshot.captured_at < cutoff, ProctorSnapshot.id > after_id)
        .order_by(ProctorSnapshot.id)
        .limit(limit)
    )
    return list(result.scalars().all())


async def delete_snapshots(db: AsyncSession, snapshot_ids: Sequence[int]) -> None:
    """按 id 批量删除抓拍记录（磁盘文件由 service 层先删）。"""
    if not snapshot_ids:
        return
    await db.execute(delete(ProctorSnapshot).where(ProctorSnapshot.id.in_(snapshot_ids)))
