"""防作弊监控（规划书 11.5 / 11.6）。

覆盖三层：

1. 上传场景的**质量阶梯选择逻辑**——用假的 encode 函数做纯逻辑单测，
   避免依赖真实图片压缩率（压缩率随内容波动，断言会不稳）。
2. 考生端上报链路——环境信息、事件、抓拍。
3. 后台监控聚合与抓拍鉴权访问。

抓拍的真实压缩率另用「屏幕截图式」图片做集成断言：
真实屏幕是白底黑字，压缩后远低于 30KB 目标；纯噪点图是理论最坏情况，
此处只断言「降级到阶梯末位且不拒收」。
"""

from __future__ import annotations

import io
import os
import re
from datetime import timedelta

import pytest
from fastapi.testclient import TestClient
from PIL import Image, ImageDraw
from sqlalchemy.ext.asyncio import AsyncSession

from app.core.config import settings
from app.core.utils import utc_now_naive
from app.modules.exam import ip_region, proctor_service
from app.modules.exam.proctor_models import OFFLINE_AFTER_SECONDS, ProctorEventType
from app.modules.exam.proctor_repository import get_snapshot
from app.modules.upload.scenes import PROCTOR_SNAPSHOT_LIMIT, SCENES, SceneSpec, UploadKind
from app.modules.upload.service import _encode_with_ladder
from tests.auth_helpers import setup_account
from tests.test_exam_admin import EXAMS
from tests.test_exam_mode import _question_ids, _setup_exam, _start

TAKE = "/api/exam/take"


# ---------------- 图片素材 ----------------


def _screen_like_jpeg() -> bytes:
    """模拟真实屏幕截图：白底 + 黑色文字块 + 灰色分隔线。"""
    image = Image.new("RGB", (1280, 720), (255, 255, 255))
    draw = ImageDraw.Draw(image)
    for row in range(12):
        top = 40 + row * 54
        draw.rectangle([60, top, 60 + 520, top + 16], fill=(24, 24, 24))
        draw.rectangle([620, top, 620 + 260, top + 16], fill=(90, 90, 90))
    for col in range(6):
        draw.line([(60 + col * 200, 0), (60 + col * 200, 720)], fill=(220, 220, 220), width=1)
    buffer = io.BytesIO()
    image.save(buffer, format="JPEG", quality=60)
    return buffer.getvalue()


def _noisy_jpeg() -> bytes:
    """理论最坏情况：不可压缩的随机噪点。"""
    image = Image.frombytes("RGB", (640, 360), os.urandom(640 * 360 * 3))
    buffer = io.BytesIO()
    image.save(buffer, format="JPEG", quality=50)
    return buffer.getvalue()


def _upload_snapshot(
    client: TestClient,
    token: str,
    submission_token: str,
    *,
    data: bytes | None = None,
    filename: str = "snap.jpg",
    reason: str = "interval",
):
    return client.post(
        f"{TAKE}/{token}/snapshot",
        data={"submission_token": submission_token, "reason": reason},
        files={"file": (filename, data if data is not None else _screen_like_jpeg(), "image/jpeg")},
    )


def _started(client: TestClient, exam: dict, *, student_no: str = "20260001", name: str = "张三"):
    return _start(client, exam["token"], name=name, student_no=student_no).json()["data"]


def _monitor(client: TestClient, exam_id: int) -> dict:
    return client.get(f"{EXAMS}/{exam_id}/monitor").json()["data"]


def _row(overview: dict, student_no: str) -> dict:
    return next(item for item in overview["rows"] if item["student_no"] == student_no)


def _events(
    client: TestClient,
    token: str,
    submission_token: str,
    events: list[dict],
):
    return client.post(
        f"{TAKE}/{token}/events",
        json={"submission_token": submission_token, "events": events},
    )


# ---------------- 质量阶梯：纯逻辑单测 ----------------


def _ladder_spec(*, ladder: tuple[int, ...], cap: int | None) -> SceneSpec:
    return SceneSpec(
        kind=UploadKind.IMAGE,
        extensions=frozenset({"jpg"}),
        max_bytes=1024,
        path_template="proctor/{exam_id}/{submission_id}",
        max_edge=640,
        quality=50,
        quality_ladder=ladder,
        max_output_bytes=cap,
    )


def test_ladder_picks_first_quality_under_cap() -> None:
    """第一档就达标时应停在 50，不必继续降质。"""
    calls: list[int] = []

    def encode(quality: int) -> bytes:
        calls.append(quality)
        return b"x" * 10

    encoded, quality = _encode_with_ladder(
        encode, spec=_ladder_spec(ladder=(50, 40, 35), cap=100), base_quality=50
    )

    assert quality == 50
    assert len(encoded) == 10
    assert calls == [50]


def test_ladder_steps_down_until_under_cap() -> None:
    """50 超限、40 达标 → 用 40，且不再试 35。"""
    sizes = {50: 200, 40: 90, 35: 60}
    calls: list[int] = []

    def encode(quality: int) -> bytes:
        calls.append(quality)
        return b"x" * sizes[quality]

    encoded, quality = _encode_with_ladder(
        encode, spec=_ladder_spec(ladder=(50, 40, 35), cap=100), base_quality=50
    )

    assert quality == 40
    assert len(encoded) == 90
    assert calls == [50, 40]


def test_ladder_falls_back_to_last_when_none_fit() -> None:
    """整条阶梯都超限时取末位，绝不因为体积拒收考生抓拍。"""
    sizes = {50: 200, 40: 180, 35: 150}
    calls: list[int] = []

    def encode(quality: int) -> bytes:
        calls.append(quality)
        return b"x" * sizes[quality]

    encoded, quality = _encode_with_ladder(
        encode, spec=_ladder_spec(ladder=(50, 40, 35), cap=100), base_quality=50
    )

    assert quality == 35
    assert len(encoded) == 150
    assert calls == [50, 40, 35]


def test_without_ladder_encodes_once_at_base_quality() -> None:
    """没有阶梯（普通博客图片）时只编码一次，不引入额外开销。"""
    calls: list[int] = []

    def encode(quality: int) -> bytes:
        calls.append(quality)
        return b"x" * 500

    _, quality = _encode_with_ladder(encode, spec=_ladder_spec(ladder=(), cap=100), base_quality=82)

    assert quality == 82
    assert calls == [82]


def test_proctor_scene_spec_matches_plan() -> None:
    """场景常量与规划书 5.6 / 3.4 对齐。"""
    spec = SCENES["proctor_snapshot"]

    assert spec.max_edge == 640
    assert spec.quality == 50
    assert spec.quality_ladder == (50, 40, 35)
    assert spec.max_output_bytes == 30 * 1024
    assert spec.max_bytes == 200 * 1024
    assert spec.path_template == "proctor/{exam_id}/{submission_id}"
    assert spec.thumbnail is False


# ---------------- 环境信息 ----------------


def test_client_info_is_recorded_and_visible_on_monitor(client: TestClient) -> None:
    setup_account(client)
    exam = _setup_exam(client)
    started = _started(client, exam)

    body = client.post(
        f"{TAKE}/{exam['token']}/client-info",
        json={
            "submission_token": started["submission_token"],
            "os_name": "Windows",
            "os_version": "10",
            "browser_name": "Chrome",
            "browser_version": "131.0.0.0",
            "device_type": "desktop",
            "screen": "1920x1080",
            "pixel_ratio": 1.25,
            "language": "zh-CN",
            "timezone": "Asia/Shanghai",
            "fingerprint": "fp-abc123",
        },
        headers={"X-Forwarded-For": "203.0.113.7, 10.0.0.1"},
    ).json()

    assert body["code"] == 0
    # XFF 是追加式头：客户端自带的 "203.0.113.7" 可伪造，
    # 只有代理追加的最后一段可信，因此记录 10.0.0.1
    assert body["data"]["ip"] == "10.0.0.1"

    row = _row(_monitor(client, exam["id"]), "20260001")
    client_info = row["client"]
    assert client_info["os_name"] == "Windows"
    assert client_info["browser_name"] == "Chrome"
    assert client_info["screen"] == "1920x1080"
    assert client_info["pixel_ratio"] == 1.25
    assert client_info["timezone"] == "Asia/Shanghai"
    assert client_info["fingerprint"] == "fp-abc123"
    assert client_info["ip"] == "10.0.0.1"
    # UA 以请求头为准（TestClient 默认带 python-httpx 的 UA）
    assert client_info["user_agent"]


def test_client_info_falls_back_to_real_ip(client: TestClient) -> None:
    setup_account(client)
    exam = _setup_exam(client)
    started = _started(client, exam)

    client.post(
        f"{TAKE}/{exam['token']}/client-info",
        json={"submission_token": started["submission_token"], "os_name": "macOS"},
        headers={"X-Real-IP": "198.51.100.9"},
    )

    assert _row(_monitor(client, exam["id"]), "20260001")["client"]["ip"] == "198.51.100.9"


def test_repeated_client_info_overwrites_instead_of_duplicating(client: TestClient) -> None:
    """刷新页面会重新上报，一份答卷只应保留最新一条。"""
    setup_account(client)
    exam = _setup_exam(client)
    started = _started(client, exam)

    for screen in ("1280x720", "2560x1440"):
        client.post(
            f"{TAKE}/{exam['token']}/client-info",
            json={
                "submission_token": started["submission_token"],
                "os_name": "Windows",
                "screen": screen,
            },
        )

    overview = _monitor(client, exam["id"])
    assert len(overview["rows"]) == 1
    assert overview["rows"][0]["client"]["screen"] == "2560x1440"


def test_client_info_rejects_tampered_token(client: TestClient) -> None:
    setup_account(client)
    exam = _setup_exam(client)
    started = _started(client, exam)

    response = client.post(
        f"{TAKE}/{exam['token']}/client-info",
        json={"submission_token": started["submission_token"] + "x", "os_name": "Windows"},
    )

    assert response.status_code == 404
    assert response.json()["code"] == 33001


# ---------------- 事件上报 ----------------


def test_events_are_counted_by_type(client: TestClient) -> None:
    setup_account(client)
    exam = _setup_exam(client)
    started = _started(client, exam)

    body = _events(
        client,
        exam["token"],
        started["submission_token"],
        [
            {"event_type": "tab_hidden", "occurred_at": "2026-10-12T10:00:00Z"},
            {"event_type": "tab_hidden"},
            {"event_type": "window_blur"},
            {"event_type": "heartbeat", "payload": {"question_no": 2}},
        ],
    ).json()

    assert body["code"] == 0
    assert body["data"]["accepted"] == 4
    assert body["data"]["server_at"]

    row = _row(_monitor(client, exam["id"]), "20260001")
    assert row["tab_hidden_count"] == 2
    assert row["window_blur_count"] == 1
    # 心跳与抓拍不计入异常
    assert row["anomaly_count"] == 3


def test_heartbeat_marks_candidate_online(client: TestClient) -> None:
    setup_account(client)
    exam = _setup_exam(client)
    started = _started(client, exam)

    before = _monitor(client, exam["id"])
    assert _row(before, "20260001")["online"] is False
    assert before["summary"]["offline_count"] == 1

    _events(
        client,
        exam["token"],
        started["submission_token"],
        [{"event_type": "heartbeat", "payload": {"question_no": 2}}],
    )

    after = _monitor(client, exam["id"])
    row = _row(after, "20260001")
    assert row["online"] is True
    assert row["current_question_no"] == 2
    assert row["last_heartbeat_at"]
    assert after["summary"]["online_count"] == 1
    assert after["summary"]["offline_count"] == 0


def test_offline_threshold_is_three_missed_heartbeats() -> None:
    """在线判定阈值必须与前端 15 秒心跳对齐（3 次未报即离线）。"""
    assert OFFLINE_AFTER_SECONDS == 45


def test_unknown_event_type_is_rejected(client: TestClient) -> None:
    setup_account(client)
    exam = _setup_exam(client)
    started = _started(client, exam)

    response = _events(
        client,
        exam["token"],
        started["submission_token"],
        [{"event_type": "definitely_not_a_type"}],
    )

    assert response.status_code == 400
    assert response.json()["code"] == 10001


def test_empty_event_batch_is_rejected(client: TestClient) -> None:
    setup_account(client)
    exam = _setup_exam(client)
    started = _started(client, exam)

    response = _events(client, exam["token"], started["submission_token"], [])

    assert response.status_code == 400


def test_screen_share_denial_is_reflected_in_state(client: TestClient) -> None:
    setup_account(client)
    exam = _setup_exam(client)
    started = _started(client, exam)

    _events(
        client,
        exam["token"],
        started["submission_token"],
        [{"event_type": "screen_share_denied"}],
    )

    row = _row(_monitor(client, exam["id"]), "20260001")
    assert row["screen_share_state"] == "denied"
    assert row["snapshot_count"] == 0


def test_screen_share_stopped_overrides_denied(client: TestClient) -> None:
    """先拒后停（或中途停止）应显示「已停止」，因为那才是当前状态。"""
    setup_account(client)
    exam = _setup_exam(client)
    started = _started(client, exam)

    _events(
        client,
        exam["token"],
        started["submission_token"],
        [{"event_type": "screen_share_denied"}, {"event_type": "screen_share_stopped"}],
    )

    assert _row(_monitor(client, exam["id"]), "20260001")["screen_share_state"] == "stopped"


def test_events_rejected_after_submission(client: TestClient) -> None:
    setup_account(client)
    exam = _setup_exam(client)
    ids = _question_ids(client, exam["id"])
    started = _started(client, exam)
    token = started["submission_token"]
    client.post(
        f"{TAKE}/{exam['token']}/save",
        json={"submission_token": token, "question_id": ids[0], "user_answer": "A"},
    )
    client.post(f"{TAKE}/{exam['token']}/submit", json={"submission_token": token})

    response = _events(client, exam["token"], token, [{"event_type": "tab_hidden"}])

    assert response.status_code == 409
    assert response.json()["code"] == 33004


# ---------------- 抓拍 ----------------


def test_snapshot_is_saved_compressed_and_linked(client: TestClient) -> None:
    setup_account(client)
    exam = _setup_exam(client)
    started = _started(client, exam)

    body = _upload_snapshot(client, exam["token"], started["submission_token"]).json()

    assert body["code"] == 0
    data = body["data"]
    assert data["used"] == 1
    assert data["limit"] == PROCTOR_SNAPSHOT_LIMIT
    # 抓拍只经鉴权接口暴露，返回的是 API 路径而非静态 URL
    assert data["url"] == f"/api/exam/proctor/snapshots/{data['id']}/file"
    # 真实屏幕截图（白底黑字）在首档质量即达标，体积远低于 30KB
    assert data["size"] <= 30 * 1024

    row = _row(_monitor(client, exam["id"]), "20260001")
    assert row["snapshot_count"] == 1
    assert row["latest_snapshot"]["id"] == data["id"]
    # 抓拍成功即说明屏幕共享可用
    assert row["screen_share_state"] == "granted"


async def test_snapshot_is_stored_under_exam_and_submission(
    client: TestClient, db: AsyncSession
) -> None:
    setup_account(client)
    exam = _setup_exam(client)
    started = _started(client, exam)

    snapshot_id = _upload_snapshot(client, exam["token"], started["submission_token"]).json()[
        "data"
    ]["id"]

    # 用库里的真实路径定位文件，而不是猜目录内容（上传目录跨用例不清空）
    snapshot = await get_snapshot(db, snapshot_id)
    assert snapshot is not None
    assert snapshot.file_path.startswith(f"proctor/{exam['id']}/{started['submission_id']}/")
    assert re.fullmatch(r"proctor/\d+/\d+/[0-9a-f]{32}\.webp", snapshot.file_path)
    assert snapshot.file_size and snapshot.file_size > 0
    assert snapshot.ip
    # 文件确实落盘：鉴权接口内部会校验路径存在且未越界
    assert client.get(f"/api/exam/proctor/snapshots/{snapshot_id}/file").status_code == 200


# ---------------- 保留期清理（规划书 11.11 的合规承诺） ----------------


async def test_purge_snapshots_removes_only_expired_ones(
    client: TestClient, db: AsyncSession
) -> None:
    """超过保留期的抓拍连记录带文件一起删掉，未超期的原样保留。

    护栏对应知情同意文案里的「考试结束后 30 天内自动删除」。
    """
    setup_account(client)
    exam = _setup_exam(client)
    started = _started(client, exam)
    token = started["submission_token"]

    old_id = _upload_snapshot(client, exam["token"], token).json()["data"]["id"]
    new_id = _upload_snapshot(client, exam["token"], token).json()["data"]["id"]

    old = await get_snapshot(db, old_id)
    assert old is not None
    old_file = settings.upload_path.resolve() / old.file_path
    assert old_file.is_file()

    # 把其中一张回拨到 40 天前
    old.captured_at = utc_now_naive() - timedelta(days=40)
    await db.commit()

    result = await proctor_service.purge_expired_snapshots(db, days=30)

    assert result["snapshots"] == 1
    assert result["files"] == 1
    assert result["skipped"] == 0
    assert result["bytes"] > 0
    # 超期的：记录与文件都没了
    assert await get_snapshot(db, old_id) is None
    assert not old_file.exists()
    # 未超期的：原样保留，仍可正常取图
    assert await get_snapshot(db, new_id) is not None
    assert client.get(f"/api/exam/proctor/snapshots/{new_id}/file").status_code == 200


async def test_purge_snapshots_removes_record_when_file_already_gone(
    client: TestClient, db: AsyncSession
) -> None:
    """文件已不在磁盘上时记录照删——否则会留下永远找不到文件的孤儿行。"""
    setup_account(client)
    exam = _setup_exam(client)
    started = _started(client, exam)

    snapshot_id = _upload_snapshot(client, exam["token"], started["submission_token"]).json()[
        "data"
    ]["id"]
    snapshot = await get_snapshot(db, snapshot_id)
    assert snapshot is not None

    (settings.upload_path.resolve() / snapshot.file_path).unlink()
    snapshot.captured_at = utc_now_naive() - timedelta(days=40)
    await db.commit()

    result = await proctor_service.purge_expired_snapshots(db, days=30)

    assert result["snapshots"] == 1
    assert result["files"] == 0  # 没有文件可删
    assert await get_snapshot(db, snapshot_id) is None


async def test_purge_snapshots_rejects_negative_days(client: TestClient, db: AsyncSession) -> None:
    """负天数会把 cutoff 推到未来、一次删光所有抓拍——必须挡住。"""
    setup_account(client)

    with pytest.raises(ValueError):
        await proctor_service.purge_expired_snapshots(db, days=-1)


def test_snapshot_of_worst_case_noise_still_saves(client: TestClient) -> None:
    """最坏情况（不可压缩噪点）整条阶梯都超 30KB，也必须照常保存。"""
    setup_account(client)
    exam = _setup_exam(client)
    started = _started(client, exam)

    body = _upload_snapshot(
        client, exam["token"], started["submission_token"], data=_noisy_jpeg()
    ).json()

    assert body["code"] == 0
    assert body["data"]["size"] > 30 * 1024  # 目标未达成
    # 已降级到阶梯末位，但绝不拒收
    assert _row(_monitor(client, exam["id"]), "20260001")["snapshot_count"] == 1


def test_snapshot_limit_is_enforced(client: TestClient) -> None:
    setup_account(client)
    exam = _setup_exam(client)
    started = _started(client, exam)
    token = started["submission_token"]
    payload = _screen_like_jpeg()

    for _ in range(PROCTOR_SNAPSHOT_LIMIT):
        assert _upload_snapshot(client, exam["token"], token, data=payload).json()["code"] == 0

    response = _upload_snapshot(client, exam["token"], token, data=payload)

    assert response.status_code == 429
    assert response.json()["code"] == 33009


def test_snapshot_records_event_with_reason(client: TestClient) -> None:
    setup_account(client)
    exam = _setup_exam(client)
    started = _started(client, exam)

    _upload_snapshot(client, exam["token"], started["submission_token"], reason="tab_hidden")

    row = _row(_monitor(client, exam["id"]), "20260001")
    # 抓拍本身不计异常，但切屏补抓的语义由 snapshot 事件的 payload.reason 承载
    assert row["snapshot_count"] == 1
    assert row["anomaly_count"] == 0


def test_snapshot_rejects_non_image(client: TestClient) -> None:
    setup_account(client)
    exam = _setup_exam(client)
    started = _started(client, exam)

    response = _upload_snapshot(
        client,
        exam["token"],
        started["submission_token"],
        data=b"not an image at all",
    )

    assert response.status_code == 400
    assert "不是有效的图片" in response.json()["message"]


def test_snapshot_rejected_after_submission(client: TestClient) -> None:
    setup_account(client)
    exam = _setup_exam(client)
    ids = _question_ids(client, exam["id"])
    started = _started(client, exam)
    token = started["submission_token"]
    client.post(
        f"{TAKE}/{exam['token']}/save",
        json={"submission_token": token, "question_id": ids[0], "user_answer": "A"},
    )
    client.post(f"{TAKE}/{exam['token']}/submit", json={"submission_token": token})

    response = _upload_snapshot(client, exam["token"], token)

    assert response.status_code == 409
    assert response.json()["code"] == 33004


async def test_static_access_to_proctor_files_is_blocked(
    client: TestClient, db: AsyncSession
) -> None:
    """抓拍含考生屏幕内容，/uploads/proctor/** 直连必须被拦掉。"""
    setup_account(client)
    exam = _setup_exam(client)
    started = _started(client, exam)
    snapshot_id = _upload_snapshot(client, exam["token"], started["submission_token"]).json()[
        "data"
    ]["id"]
    snapshot = await get_snapshot(db, snapshot_id)
    assert snapshot is not None

    response = client.get(f"/uploads/{snapshot.file_path}")

    assert response.status_code == 404
    assert response.json()["code"] == 10002


def test_snapshot_file_requires_login(client: TestClient) -> None:
    setup_account(client)
    exam = _setup_exam(client)
    started = _started(client, exam)
    snapshot_id = _upload_snapshot(client, exam["token"], started["submission_token"]).json()[
        "data"
    ]["id"]

    client.cookies.clear()
    response = client.get(f"/api/exam/proctor/snapshots/{snapshot_id}/file")

    assert response.status_code == 401
    assert response.json()["code"] == 20000


def test_snapshot_file_is_served_after_login(client: TestClient) -> None:
    setup_account(client)
    exam = _setup_exam(client)
    started = _started(client, exam)
    snapshot_id = _upload_snapshot(client, exam["token"], started["submission_token"]).json()[
        "data"
    ]["id"]

    response = client.get(f"/api/exam/proctor/snapshots/{snapshot_id}/file")

    assert response.status_code == 200
    assert response.headers["content-type"] == "image/webp"
    assert response.headers["cache-control"] == "private, max-age=300"
    # WebP 容器魔数：RIFF....WEBP
    assert response.content[:4] == b"RIFF"
    assert response.content[8:12] == b"WEBP"
    with Image.open(io.BytesIO(response.content)) as image:
        assert image.size == (640, 360)


def test_unknown_snapshot_file_returns_404(client: TestClient) -> None:
    setup_account(client)

    response = client.get("/api/exam/proctor/snapshots/999999/file")

    assert response.status_code == 404
    assert response.json()["code"] == 33010


def test_snapshot_list_for_submission(client: TestClient) -> None:
    setup_account(client)
    exam = _setup_exam(client)
    started = _started(client, exam)
    for _ in range(3):
        _upload_snapshot(client, exam["token"], started["submission_token"])

    body = client.get(f"/api/exam/submissions/{started['submission_id']}/snapshots").json()

    assert body["code"] == 0
    assert len(body["data"]["items"]) == 3
    assert all(item["url"].endswith("/file") for item in body["data"]["items"])


def test_snapshot_list_unknown_submission_returns_404(client: TestClient) -> None:
    setup_account(client)

    response = client.get("/api/exam/submissions/999999/snapshots")

    assert response.status_code == 404


# ---------------- 监控聚合 ----------------


def test_monitor_requires_login(client: TestClient) -> None:
    setup_account(client)
    exam = _setup_exam(client)
    client.cookies.clear()

    response = client.get(f"{EXAMS}/{exam['id']}/monitor")

    assert response.status_code == 401
    assert response.json()["code"] == 20000


def test_monitor_unknown_exam_returns_404(client: TestClient) -> None:
    setup_account(client)

    response = client.get(f"{EXAMS}/999999/monitor")

    assert response.status_code == 404
    assert response.json()["code"] == 33001


def test_monitor_sorts_anomalies_first(client: TestClient) -> None:
    """异常多的考生必须排在最前面，面板才能一眼看到可疑对象。"""
    setup_account(client)
    exam = _setup_exam(client)
    quiet = _started(client, exam, student_no="20260001", name="张三")
    noisy = _started(client, exam, student_no="20260002", name="李四")

    _events(
        client,
        exam["token"],
        noisy["submission_token"],
        [{"event_type": "tab_hidden"}, {"event_type": "tab_hidden"}, {"event_type": "window_blur"}],
    )
    _events(client, exam["token"], quiet["submission_token"], [{"event_type": "heartbeat"}])

    rows = _monitor(client, exam["id"])["rows"]

    assert [row["student_no"] for row in rows] == ["20260002", "20260001"]
    assert rows[0]["anomaly_count"] == 3
    assert rows[1]["anomaly_count"] == 0


def test_monitor_tracks_answer_progress(client: TestClient) -> None:
    setup_account(client)
    exam = _setup_exam(client)
    ids = _question_ids(client, exam["id"])
    started = _started(client, exam)
    client.post(
        f"{TAKE}/{exam['token']}/save",
        json={
            "submission_token": started["submission_token"],
            "question_id": ids[0],
            "user_answer": "A",
        },
    )

    row = _row(_monitor(client, exam["id"]), "20260001")

    assert row["question_count"] == 2
    assert row["answered_count"] == 1


def test_blank_answer_does_not_count_as_answered(client: TestClient) -> None:
    """只敲空格不算已答，否则面板进度会虚高。"""
    setup_account(client)
    exam = _setup_exam(client)
    ids = _question_ids(client, exam["id"])
    started = _started(client, exam)
    client.post(
        f"{TAKE}/{exam['token']}/save",
        json={
            "submission_token": started["submission_token"],
            "question_id": ids[0],
            "user_answer": "   ",
        },
    )

    assert _row(_monitor(client, exam["id"]), "20260001")["answered_count"] == 0


def test_submitted_candidate_is_not_marked_online(client: TestClient) -> None:
    """交卷后前端停发心跳，不能因为「刚发过」就仍显示在线。"""
    setup_account(client)
    exam = _setup_exam(client)
    ids = _question_ids(client, exam["id"])
    started = _started(client, exam)
    token = started["submission_token"]
    _events(client, exam["token"], token, [{"event_type": "heartbeat"}])
    client.post(
        f"{TAKE}/{exam['token']}/save",
        json={"submission_token": token, "question_id": ids[0], "user_answer": "A"},
    )
    client.post(f"{TAKE}/{exam['token']}/submit", json={"submission_token": token})

    overview = _monitor(client, exam["id"])
    row = _row(overview, "20260001")

    assert row["status_label"] == "已完成"
    assert row["online"] is False
    assert overview["summary"]["submitted_count"] == 1
    assert overview["summary"]["in_progress_count"] == 0
    assert overview["summary"]["offline_count"] == 0


def test_monitor_summary_counts_participants_without_submission(client: TestClient) -> None:
    """只有一人开始作答时，另一人仍应计入应考人数。"""
    setup_account(client)
    exam = _setup_exam(client)
    _started(client, exam, student_no="20260001", name="张三")

    summary = _monitor(client, exam["id"])["summary"]

    assert summary["participant_count"] == 2
    assert summary["submission_count"] == 1


def test_monitor_echoes_exam_metadata(client: TestClient) -> None:
    setup_account(client)
    exam = _setup_exam(client, duration_min=60)

    overview = _monitor(client, exam["id"])

    assert overview["exam"]["id"] == exam["id"]
    assert overview["exam"]["duration_min"] == 60
    assert overview["exam"]["mode"] == 2
    assert overview["server_at"]


# ---------------- 事件类型常量 ----------------


def test_anomaly_types_exclude_heartbeat_and_snapshot() -> None:
    assert ProctorEventType.HEARTBEAT not in ProctorEventType.ANOMALY_TYPES
    assert ProctorEventType.SNAPSHOT not in ProctorEventType.ANOMALY_TYPES
    assert ProctorEventType.CLIENT_INFO not in ProctorEventType.ANOMALY_TYPES
    assert ProctorEventType.TAB_HIDDEN in ProctorEventType.ANOMALY_TYPES
    assert (
        ProctorEventType.ANOMALY_TYPES
        | {
            ProctorEventType.HEARTBEAT,
            ProctorEventType.SNAPSHOT,
            ProctorEventType.CLIENT_INFO,
        }
        == ProctorEventType.ALL_TYPES
    )


@pytest.mark.parametrize(
    "header,expected",
    [
        # XFF 是追加式头：客户端可自带任意伪造段，只有我们代理追加的
        # 「最后一段」是服务端写入的、不可伪造的
        ("203.0.113.7, 10.0.0.1", "10.0.0.1"),
        ("  203.0.113.7  ", "203.0.113.7"),
        ("", None),
    ],
)
def test_resolve_client_ip_takes_last_forwarded_segment(header: str, expected: str | None) -> None:
    from app.core.utils import resolve_client_ip

    headers = {"x-forwarded-for": header} if header else {}
    assert resolve_client_ip(headers, "127.0.0.1") == (expected or "127.0.0.1")


def test_resolve_client_ip_falls_back_to_real_ip() -> None:
    from app.core.utils import resolve_client_ip

    assert resolve_client_ip({"x-real-ip": "198.51.100.9"}, "127.0.0.1") == "198.51.100.9"


def test_resolve_client_ip_prefers_real_ip_over_forgeable_forwarded() -> None:
    """考生伪造 XFF 不能污染记录：X-Real-IP（nginx 覆写）优先。"""
    from app.core.utils import resolve_client_ip

    headers = {
        "x-forwarded-for": "1.2.3.4, 5.6.7.8",
        "x-real-ip": "198.51.100.9",
    }
    assert resolve_client_ip(headers, "127.0.0.1") == "198.51.100.9"


@pytest.mark.skipif(
    not ip_region.xdb_path().exists(),
    reason="ip2region 的 ip2region_v4.xdb（约 11MB）不入库，按 ip_region.py 说明自行下载后才会跑",
)
def test_client_info_resolves_ip_region(
    client: TestClient, monkeypatch: pytest.MonkeyPatch
) -> None:
    """ip_region 由本地 ip2region 离线库解析（功能：归属地省份）。

    数据文件在 backend/data/（不入库不入发布包）；本机/内网地址
    （127.0.0.1 等）解析不出来时 ip_region 为空，属预期行为。
    """
    from pathlib import Path

    from app.core.config import settings

    monkeypatch.setattr(
        settings,
        "IP2REGION_XDB",
        str(Path(__file__).parent.parent / "data" / "ip2region_v4.xdb"),
    )
    setup_account(client)
    exam = _setup_exam(client)
    started = _started(client, exam)

    body = client.post(
        f"{TAKE}/{exam['token']}/client-info",
        json={
            "submission_token": started["submission_token"],
            "os_name": "Windows",
            "os_version": "10",
            "browser_name": "Chrome",
            "browser_version": "131.0.0.0",
            "device_type": "desktop",
            "screen": "1920x1080",
            "pixel_ratio": 1.25,
            "language": "zh-CN",
            "timezone": "Asia/Shanghai",
            "fingerprint": "fp-region-test",
        },
        headers={"X-Real-IP": "114.114.114.114"},
    ).json()
    assert body["code"] == 0

    # ip_region 在监控面板的环境信息里可见
    row = _row(_monitor(client, exam["id"]), "20260001")
    assert row["client"]["ip_region"] == "江苏省"


def test_snapshot_file_is_removed_when_db_write_fails(
    client: TestClient, monkeypatch: pytest.MonkeyPatch
) -> None:
    """写库失败时必须把刚落盘的文件删掉。

    `proctor/` 被孤儿清理刻意排除（走独立的 30 天保留策略），
    所以「落盘成功、入库失败」的那张图没有任何人会回收——除非这里删。
    """
    from app.modules.exam import proctor_repository, proctor_service
    from app.modules.upload import cleanup

    setup_account(client)
    exam = _setup_exam(client)
    started = _started(client, exam)

    before = set(cleanup.iter_proctor_files())

    async def boom(*args, **kwargs):
        raise RuntimeError("模拟写库失败")

    monkeypatch.setattr(proctor_repository, "add_snapshot", boom)

    # TestClient 默认把服务端异常重新抛出，所以这里直接接住 RuntimeError，
    # 而不是断言 500 响应
    with pytest.raises(RuntimeError, match="模拟写库失败"):
        _upload_snapshot(client, exam["token"], started["submission_token"])

    # 抓拍目录里不该多出任何文件
    assert set(cleanup.iter_proctor_files()) == before
    assert proctor_service  # 保持导入，避免被 lint 当作未使用


def test_client_info_report_is_idempotent(client: TestClient) -> None:
    """刷新页面会重新上报环境信息：同一答卷只保留一行，且取最后一次的值。

    改写成原生 upsert 后，两个标签页同时上报不会再撞
    `uq_exam_client_info_submission` 变成 500。
    """
    setup_account(client)
    exam = _setup_exam(client)
    started = _started(client, exam)
    payload = {
        "submission_token": started["submission_token"],
        "os_name": "Windows",
        "browser_name": "Chrome",
        "screen": "1920x1080",
    }

    first = client.post(f"{TAKE}/{exam['token']}/client-info", json=payload)
    second = client.post(
        f"{TAKE}/{exam['token']}/client-info",
        json={**payload, "os_name": "Linux", "screen": "2560x1440"},
    )

    assert first.status_code == 200
    assert second.status_code == 200

    row = _row(_monitor(client, exam["id"]), "20260001")
    assert row["client"]["os_name"] == "Linux"
    assert row["client"]["screen"] == "2560x1440"


def test_proctor_event_rejects_oversized_payload(client: TestClient) -> None:
    """单条监考事件 payload 超过 4KB 应被参数校验挡下。"""
    setup_account(client)
    exam = _setup_exam(client)
    started = _started(client, exam)

    response = _events(
        client,
        exam["token"],
        started["submission_token"],
        [{"event_type": "heartbeat", "payload": {"blob": "x" * 5000}}],
    )

    assert response.status_code == 400
    assert response.json()["code"] == 10001
