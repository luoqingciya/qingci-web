"""防作弊监控业务逻辑（规划书 11.5 / 11.6）。

链路：考生端监听切屏 → ``sendBeacon`` 批量上报 → 落 ``proctor_events``；
按随机间隔从屏幕共享流截帧 → 压缩到 KB 级 → 落 ``proctor_snapshots``；
后台面板轮询 ``/monitor`` 拿聚合结果。

三个关键决策：

- **上报都要答卷凭证**：与保存答案同一套 ``submission_token``，否则任何拿到
  考试 token 的人都能伪造他人异常记录。
- **抓拍不经静态目录暴露**：抓拍含考生屏幕内容，落盘在 ``uploads/proctor/`` 下，
  但应用层显式拦掉该前缀的直连请求，只能走鉴权接口按 id 取（规划书 11.5 隐私条款）。
- **在线判定用服务端时间**：前端时间可被篡改，只作为「还原现场」的参考字段。
"""

from __future__ import annotations

import asyncio
from datetime import timedelta
from pathlib import Path
from typing import Any

from fastapi import UploadFile
from loguru import logger
from sqlalchemy.ext.asyncio import AsyncSession

from app.core.config import settings
from app.core.errors import BizError, ErrorCode
from app.core.utils import to_iso8601, utc_now_naive
from app.modules.exam import ip_region, submission_service
from app.modules.exam import proctor_repository as proctor_repo
from app.modules.exam import repository as repo
from app.modules.exam import submission_repository as sub_repo
from app.modules.exam.models import Exam
from app.modules.exam.proctor_models import (
    OFFLINE_AFTER_SECONDS,
    ProctorEventType,
)
from app.modules.exam.proctor_schemas import ClientInfoRequest, ProctorEventsRequest
from app.modules.exam.submission_models import (
    SUBMISSION_STATUS_LABELS,
    ExamSubmission,
    SubmissionStatus,
)
from app.modules.upload import service as upload_service
from app.modules.upload.scenes import PROCTOR_SNAPSHOT_LIMIT

SNAPSHOT_SCENE = "proctor_snapshot"

#: 前端抓拍原因（存进 snapshot 事件的 payload，便于回溯为什么抓）
SNAPSHOT_REASONS = frozenset({"first", "interval", "tab_hidden"})


async def _resolve(
    db: AsyncSession, token: str, submission_token: str
) -> tuple[Exam, ExamSubmission]:
    """校验考试 token + 答卷凭证，并确认答卷仍在作答中。"""
    exam = await submission_service.require_exam_for_take(db, token)
    submission = await submission_service.load_submission(db, exam, submission_token)
    await submission_service.ensure_active(db, exam, submission)
    return exam, submission


# ---------------- 考生端上报 ----------------


async def report_client_info(
    db: AsyncSession,
    token: str,
    payload: ClientInfoRequest,
    *,
    ip: str | None,
    user_agent: str | None,
) -> dict[str, Any]:
    """采集考生环境信息（规划书 11.6）。重复上报按答卷覆盖。"""
    _, submission = await _resolve(db, token, payload.submission_token)

    fields = payload.model_dump(
        exclude={"submission_token"},
        exclude_none=False,
    )
    # UA 以请求头为准：前端字段是解析结果，原始 UA 头更可信且前端可能漏报
    raw_ua = user_agent or fields.get("user_agent") or None
    fields["user_agent"] = str(raw_ua)[:512] if raw_ua else None
    fields["ip"] = ip
    # ip_region 由本地 ip2region 离线库解析（见 app/modules/exam/ip_region.py）；
    # 首次加载约 11MB xdb 会读盘，放到线程池避免阻塞事件循环
    fields["ip_region"] = await asyncio.to_thread(ip_region.resolve_region, ip) if ip else None

    info = await proctor_repo.upsert_client_info(db, submission.id, **fields)
    await proctor_repo.add_events(
        db,
        [
            proctor_repo.build_event(
                submission_id=submission.id,
                event_type=ProctorEventType.CLIENT_INFO,
                payload={
                    "os": info.os_name,
                    "browser": info.browser_name,
                    "screen": info.screen,
                    "device_type": info.device_type,
                },
            )
        ],
    )
    await db.commit()
    return {
        "recorded": True,
        "submission_id": submission.id,
        "ip": info.ip,
        "fingerprint": info.fingerprint,
    }


async def report_events(
    db: AsyncSession,
    token: str,
    payload: ProctorEventsRequest,
    *,
    ip: str | None,
) -> dict[str, Any]:
    """批量上报监考事件（切屏、心跳、屏幕共享降级）。"""
    _, submission = await _resolve(db, token, payload.submission_token)

    rows = [
        proctor_repo.build_event(
            submission_id=submission.id,
            event_type=item.event_type,
            payload=item.payload,
            occurred_at=item.occurred_at,
        )
        for item in payload.events
    ]
    accepted = await proctor_repo.add_events(db, rows)
    await db.commit()

    # 回带服务端时间：前端用它校准倒计时，避免本地时钟漂移
    return {
        "accepted": accepted,
        "server_at": to_iso8601(utc_now_naive()),
        "ip": ip,
    }


def _remove_snapshot_file(relative_path: str) -> None:
    """删除刚落盘但没能写库的抓拍（阻塞调用，由调用方丢进线程）。"""
    try:
        (settings.upload_path / relative_path).unlink(missing_ok=True)
    except OSError:  # 文件已被别人删掉 / 权限问题：都不该让请求变成 500
        logger.warning("清理未入库的抓拍失败：{}", relative_path)


async def save_snapshot(
    db: AsyncSession,
    token: str,
    upload: UploadFile,
    *,
    submission_token: str,
    ip: str | None,
    reason: str = "interval",
) -> dict[str, Any]:
    """保存一张屏幕抓拍。单人单场最多 :data:`PROCTOR_SNAPSHOT_LIMIT` 张。"""
    exam, submission = await _resolve(db, token, submission_token)

    used = await proctor_repo.count_snapshots(db, submission.id)
    if used >= PROCTOR_SNAPSHOT_LIMIT:
        raise BizError(
            ErrorCode.PROCTOR_SNAPSHOT_LIMIT,
            f"抓拍已达 {PROCTOR_SNAPSHOT_LIMIT} 张上限，不再接收",
        )

    stored = await upload_service.save_upload(
        scene=SNAPSHOT_SCENE,
        upload=upload,
        context={"exam_id": exam.id, "submission_id": submission.id},
    )

    try:
        # 锁住答卷行并用当前读计数：避免 InnoDB REPEATABLE READ 下两个并发请求
        # 在快照读里都数出 29/30 并双双提交，突破 PROCTOR_SNAPSHOT_LIMIT。
        await sub_repo.lock_submission(db, submission.id)
        current = await proctor_repo.count_snapshots(db, submission.id, for_update=True)
        if current >= PROCTOR_SNAPSHOT_LIMIT:
            raise BizError(
                ErrorCode.PROCTOR_SNAPSHOT_LIMIT,
                f"抓拍已达 {PROCTOR_SNAPSHOT_LIMIT} 张上限，不再接收",
            )
        snapshot = await proctor_repo.add_snapshot(
            db,
            submission_id=submission.id,
            file_path=stored["path"],
            file_size=stored.get("size"),
            ip=ip,
        )
        await proctor_repo.add_events(
            db,
            [
                proctor_repo.build_event(
                    submission_id=submission.id,
                    event_type=ProctorEventType.SNAPSHOT,
                    payload={
                        "snapshot_id": snapshot.id,
                        "reason": reason if reason in SNAPSHOT_REASONS else "interval",
                        "size": stored.get("size"),
                        "quality": stored.get("quality"),
                    },
                )
            ],
        )
        await db.commit()
    except Exception:
        await db.rollback()
        # 写库失败必须把刚落盘的文件删掉：`proctor/` 被孤儿清理刻意排除
        # （它有独立的 30 天保留策略），留着就是永远没人回收的垃圾。
        await asyncio.to_thread(_remove_snapshot_file, stored["path"])
        raise

    return {
        "id": snapshot.id,
        "url": snapshot_file_url(snapshot.id),
        "size": snapshot.file_size,
        "captured_at": to_iso8601(snapshot.captured_at),
        "used": current + 1,
        "limit": PROCTOR_SNAPSHOT_LIMIT,
    }


def snapshot_file_url(snapshot_id: int) -> str:
    """抓拍只能通过鉴权接口访问，故返回 API 路径而非静态 URL。"""
    return f"/api/exam/proctor/snapshots/{snapshot_id}/file"


#: 清理抓拍时的批大小。一场考试几十人、每人最多 30 张，几百条一批足够，
#: 既不会一次把整表读进内存，也不会因为批次太小而往返过多。
_PURGE_BATCH = 500


async def purge_expired_snapshots(db: AsyncSession, days: int) -> dict[str, int]:
    """删除超过保留期的抓拍（磁盘文件 + 数据库记录）。

    规划书 11.11 的知情同意文案向考生承诺「截屏仅用于本次考试监考，考试结束后
    30 天内自动删除」——本函数就是那个承诺的实现，由
    ``python -m app.cli purge-snapshots`` 定期调用（1Panel 计划任务）。

    **先删磁盘再删库**：反过来一旦中间失败，文件就成了无主垃圾，数据库里再没有
    任何线索能找到它们。删文件失败（被占用 / 权限）时保留该行、下次重试。
    """
    if days < 0:
        # 负天数会把 cutoff 推到未来，一次删光所有抓拍——必须挡住
        raise ValueError("保留天数不能为负")

    cutoff = utc_now_naive() - timedelta(days=days)
    root = settings.upload_path.resolve()

    removed = 0  # 已删除的记录数
    files = 0  # 已删除的文件数
    freed = 0  # 释放的字节数
    skipped = 0  # 文件删不掉、保留记录待下次重试的条数
    cursor = 0

    while True:
        batch = await proctor_repo.list_snapshots_before(
            db, cutoff, after_id=cursor, limit=_PURGE_BATCH
        )
        if not batch:
            break
        cursor = batch[-1].id

        doomed: list[int] = []
        for snapshot in batch:
            path = (root / snapshot.file_path).resolve()
            # 只动上传目录内的文件；脏数据不越界
            if path.is_relative_to(root) and path.is_file():
                try:
                    freed += path.stat().st_size
                    path.unlink()
                    files += 1
                except OSError:
                    skipped += 1
                    continue
            doomed.append(snapshot.id)

        if doomed:
            await proctor_repo.delete_snapshots(db, doomed)
            await db.commit()
            removed += len(doomed)

    return {"snapshots": removed, "files": files, "bytes": freed, "skipped": skipped}


async def get_snapshot_file(db: AsyncSession, snapshot_id: int) -> Path:
    """取抓拍文件路径（调用方需已登录）。"""
    snapshot = await proctor_repo.get_snapshot(db, snapshot_id)
    if snapshot is None:
        raise BizError(ErrorCode.PROCTOR_SNAPSHOT_NOT_FOUND)

    root = settings.upload_path.resolve()
    path = (root / snapshot.file_path).resolve()
    # 库里的相对路径理论上由本模块写入，仍校验一次，避免脏数据穿越目录
    if not path.is_relative_to(root) or not path.is_file():
        raise BizError(ErrorCode.PROCTOR_SNAPSHOT_NOT_FOUND, "抓拍文件已丢失")
    return path


# ---------------- 后台监控面板 ----------------


def _screen_share_state(counts: dict[str, int], snapshot_count: int) -> str | None:
    """把离散事件归纳成一个当前状态，供面板直接展示。"""
    if counts.get(ProctorEventType.SCREEN_SHARE_STOPPED, 0) > 0:
        return "stopped"
    if counts.get(ProctorEventType.SCREEN_SHARE_DENIED, 0) > 0:
        return "denied"
    if counts.get(ProctorEventType.SCREEN_SHARE_UNSUPPORTED, 0) > 0:
        return "unsupported"
    if snapshot_count > 0:
        return "granted"
    return None


def _client_payload(info: Any | None) -> dict[str, Any] | None:
    if info is None:
        return None
    return {
        "ip": info.ip,
        "ip_region": info.ip_region,
        "user_agent": info.user_agent,
        "os_name": info.os_name,
        "os_version": info.os_version,
        "browser_name": info.browser_name,
        "browser_version": info.browser_version,
        "device_type": info.device_type,
        "screen": info.screen,
        "pixel_ratio": float(info.pixel_ratio) if info.pixel_ratio is not None else None,
        "language": info.language,
        "timezone": info.timezone,
        "fingerprint": info.fingerprint,
        "collected_at": to_iso8601(info.created_at),
    }


async def get_monitor_overview(db: AsyncSession, exam_id: int) -> dict[str, Any]:
    """实时监控面板数据（规划书 11.5）。前端每 10 秒轮询一次。"""
    exam = await repo.get_exam(db, exam_id)
    if exam is None or exam.deleted_at is not None:
        raise BizError(ErrorCode.EXAM_NOT_FOUND)

    submissions = await sub_repo.list_submissions(db, exam_id)
    participants = {item.id: item for item in await sub_repo.list_participants(db, exam_id)}
    question_count = len(await repo.list_questions(db, exam_id))

    client_infos = {
        item.submission_id: item for item in await proctor_repo.list_client_info(db, exam_id)
    }
    event_counts = await proctor_repo.count_events_grouped(db, exam_id)
    heartbeats = await proctor_repo.last_server_at_grouped(
        db, exam_id, event_type=ProctorEventType.HEARTBEAT
    )
    last_events = await proctor_repo.last_server_at_grouped(db, exam_id)
    heartbeat_payloads = await proctor_repo.latest_heartbeat_payloads(db, exam_id)
    answered = await proctor_repo.count_answered_grouped(db, exam_id)

    snapshot_count: dict[int, int] = {}
    latest_snapshot: dict[int, Any] = {}
    for snapshot in await proctor_repo.list_snapshots(db, exam_id):
        snapshot_count[snapshot.submission_id] = snapshot_count.get(snapshot.submission_id, 0) + 1
        latest_snapshot[snapshot.submission_id] = snapshot

    now = utc_now_naive()
    online_before = now - timedelta(seconds=OFFLINE_AFTER_SECONDS)

    counts_by_submission: dict[int, dict[str, int]] = {}
    for (submission_id, event_type), count in event_counts.items():
        counts_by_submission.setdefault(submission_id, {})[event_type] = count

    rows: list[dict[str, Any]] = []
    for submission in submissions:
        participant = participants.get(submission.participant_id)
        status = int(submission.status)
        in_progress = status == int(SubmissionStatus.IN_PROGRESS)

        counts = counts_by_submission.get(submission.id, {})
        anomaly_count = sum(
            count
            for event_type, count in counts.items()
            if event_type in ProctorEventType.ANOMALY_TYPES
        )

        last_heartbeat = heartbeats.get(submission.id)
        # 已提交的答卷不再判在线：前端提交后就停发心跳了
        online = bool(in_progress and last_heartbeat and last_heartbeat >= online_before)

        heartbeat_payload = heartbeat_payloads.get(submission.id) or {}
        current_no = heartbeat_payload.get("question_no")

        snapshot_total = snapshot_count.get(submission.id, 0)
        newest = latest_snapshot.get(submission.id)

        rows.append(
            {
                "submission_id": submission.id,
                "participant_id": submission.participant_id,
                "name": participant.name if participant else "",
                "student_no": participant.student_no if participant else "",
                "status": status,
                "status_label": SUBMISSION_STATUS_LABELS.get(status, "未知"),
                "started_at": to_iso8601(submission.started_at),
                "submitted_at": to_iso8601(submission.submitted_at),
                "total_score": float(submission.total_score or 0),
                "question_count": question_count,
                "answered_count": answered.get(submission.id, 0),
                "current_question_no": int(current_no) if isinstance(current_no, int) else None,
                "online": online,
                "last_heartbeat_at": to_iso8601(last_heartbeat),
                "last_event_at": to_iso8601(last_events.get(submission.id)),
                "tab_hidden_count": counts.get(ProctorEventType.TAB_HIDDEN, 0),
                "window_blur_count": counts.get(ProctorEventType.WINDOW_BLUR, 0),
                "anomaly_count": anomaly_count,
                "snapshot_count": snapshot_total,
                "latest_snapshot": (
                    {
                        "id": newest.id,
                        "url": snapshot_file_url(newest.id),
                        "captured_at": to_iso8601(newest.captured_at),
                    }
                    if newest is not None
                    else None
                ),
                "screen_share_state": _screen_share_state(counts, snapshot_total),
                "client": _client_payload(client_infos.get(submission.id)),
            }
        )

    # 异常优先排序：异常多的排前面，同档按学号，保证面板一眼看到可疑考生
    rows.sort(key=lambda row: (-row["anomaly_count"], row["student_no"]))

    in_progress_rows = [row for row in rows if row["status"] == int(SubmissionStatus.IN_PROGRESS)]
    return {
        "exam": {
            "id": exam.id,
            "title": exam.title,
            "mode": int(exam.mode),
            "status": int(exam.status),
            "duration_min": exam.duration_min,
            "start_at": to_iso8601(exam.start_at),
            "end_at": to_iso8601(exam.end_at),
        },
        "summary": {
            "participant_count": len(participants),
            "submission_count": len(submissions),
            "in_progress_count": len(in_progress_rows),
            "submitted_count": len(submissions) - len(in_progress_rows),
            "online_count": sum(1 for row in rows if row["online"]),
            "offline_count": sum(1 for row in in_progress_rows if not row["online"]),
            "anomaly_total": sum(row["anomaly_count"] for row in rows),
            "snapshot_total": sum(row["snapshot_count"] for row in rows),
        },
        "rows": rows,
        "server_at": to_iso8601(now),
    }


async def list_submission_snapshots(
    db: AsyncSession, submission_id: int, *, limit: int = PROCTOR_SNAPSHOT_LIMIT
) -> dict[str, Any]:
    """某份答卷的抓拍列表（面板点击「查看抓拍」时用）。"""
    submission = await sub_repo.get_submission(db, submission_id)
    if submission is None:
        raise BizError(ErrorCode.EXAM_NOT_FOUND, "答卷不存在")

    rows = await proctor_repo.list_snapshots_for_submission(db, submission_id, limit=limit)
    return {
        "submission_id": submission_id,
        "items": [
            {
                "id": item.id,
                "url": snapshot_file_url(item.id),
                "size": item.file_size,
                "ip": item.ip,
                "captured_at": to_iso8601(item.captured_at),
            }
            for item in rows
        ],
    }
