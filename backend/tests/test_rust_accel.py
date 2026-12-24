"""Rust 原生扩展（qingci_accel）能力验证：无纯 Python 兜底路径。"""

from __future__ import annotations

import gzip
import io
import struct
from decimal import Decimal

import pytest
from fastapi.testclient import TestClient
from PIL import Image

from app import __version__
from app.core import accel
from app.modules.blog.service import derive_summary
from app.modules.exam import export, grading, statistics
from app.modules.exam.models import QuestionType
from app.modules.exam.statistics import AnswerInfo, QuestionInfo, SubmissionInfo
from app.modules.search.service import _highlight, _snippet
from app.modules.upload.scenes import SCENES
from app.modules.upload.service import _sanitize_svg, _store_image


def _make_png(size: tuple[int, int] = (480, 240), *, rgba: bool = False) -> bytes:
    mode = "RGBA" if rgba else "RGB"
    color = (60, 140, 200, 180) if rgba else (60, 140, 200)
    buf = io.BytesIO()
    Image.new(mode, size, color).save(buf, format="PNG")
    return buf.getvalue()


def _build_synthetic_xdb() -> bytes:
    """构造最小合法 IPv4 XDB content-buffer（包含 114.114.*.* 江苏省网段）。"""
    header = 256
    vec_len = 256 * 256 * 8
    data_offset = header + vec_len
    region = "中国|江苏省|南京市|0|CN".encode()
    index_offset = data_offset + len(region)

    buf = bytearray(index_offset + 14)
    buf[data_offset:index_offset] = region

    start_ip = int.from_bytes(bytes([114, 114, 0, 0]), "big")
    end_ip = int.from_bytes(bytes([114, 114, 255, 255]), "big")
    struct.pack_into("<IIHI", buf, index_offset, start_ip, end_ip, len(region), data_offset)

    vec_offset = header + (114 * 256 + 114) * 8
    struct.pack_into("<II", buf, vec_offset, index_offset, index_offset)
    return bytes(buf)


def test_rust_extension_is_loaded_and_reported_by_health(client: TestClient) -> None:
    assert accel.is_rust_available() is True
    info = accel.accel_info()
    assert info["enabled"] is True
    assert info["backend"] == "rust"
    assert info["version"] == __version__

    body = client.get("/api/health").json()["data"]
    assert body["accel"] == info


def test_image_resize_and_thumb_via_rust(tmp_path, monkeypatch: pytest.MonkeyPatch) -> None:
    from app.core.config import settings

    monkeypatch.setattr(settings, "UPLOAD_DIR", str(tmp_path))
    spec = SCENES["blog_image"]
    expected_edge = spec.max_edge or settings.IMAGE_MAX_EDGE
    raw = _make_png((2400, 1200), rgba=True)

    rust_res = _store_image(spec, raw, tmp_path, "rust_img", "png")
    assert rust_res["mime"] == "image/webp"
    assert rust_res["thumb_url"] is not None
    with Image.open(tmp_path / "rust_img.webp") as img:
        assert max(img.size) == expected_edge
    with Image.open(tmp_path / "rust_img_thumb.webp") as thumb:
        assert max(thumb.size) == 400


def test_svg_sanitizer_via_rust() -> None:
    evil = (
        b'<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink">'
        b'<script>alert(1)</script><rect width="8" height="8" onload="alert(2)" '
        b'style="fill:red;background:url(https://evil.example)" />'
        b'<a xlink:href="javascript:alert(3)"><text>hello</text></a></svg>'
    )
    cleaned = _sanitize_svg(evil)
    assert b"<script" not in cleaned
    assert b"onload" not in cleaned
    assert b"javascript:" not in cleaned
    assert b"url(" not in cleaned
    assert b"<rect" in cleaned
    assert b"<text>hello</text>" in cleaned
    assert _sanitize_svg(cleaned) == cleaned


def test_text_helpers_via_rust() -> None:
    markdown = "# 标题\n\n![alt](img.webp) [点此查看](https://example.com) ```py\nprint(1)\n``` **正文** <em>hi</em>"
    assert derive_summary(markdown, 80) == "标题 点此查看 正文 hi"
    assert _highlight("<b>Python</b> & python", "python") == (
        "&lt;b&gt;<em>Python</em>&lt;/b&gt; &amp; <em>python</em>"
    )
    assert _snippet("a   b\n  Python   tail   content", "python", width=18) == "a b Python tail co"


def test_ip2region_resolve_buffer_via_rust() -> None:
    xdb = _build_synthetic_xdb()
    assert accel.ip2region_resolve_buffer(xdb, "114.114.114.114") == "江苏省"
    assert accel.ip2region_resolve_buffer(xdb, "8.8.8.8") is None
    assert accel.ip2region_resolve_buffer(xdb, "2001:db8::1") is None


def test_grading_and_statistics_and_formula_via_rust() -> None:
    assert grading.normalize_judge_answer("TRUE") == "对"
    res = grading.judge_answer(
        question_type=QuestionType.MULTIPLE,
        reference_answer="A,B",
        analysis="解析",
        score=Decimal("10"),
        user_answer="b、a",
    )
    assert res.auto_scored is True
    assert res.correct is True
    assert res.score == Decimal("10")

    questions = [
        QuestionInfo(id=1, order_no=1, type=1, score=Decimal("50"), knowledge_tags=("A",)),
        QuestionInfo(id=2, order_no=2, type=1, score=Decimal("50"), knowledge_tags=("B",)),
    ]
    submissions = [
        SubmissionInfo(
            submission_id=i + 1,
            participant_id=i + 1,
            student_no=f"S{i + 1}",
            name=f"学生{i + 1}",
            status=2,
            total_score=Decimal(score),
            submitted_at=None,
            answers=(
                AnswerInfo(question_id=1, score=Decimal(score) / 2, answered=True),
                AnswerInfo(question_id=2, score=Decimal(score) / 2, answered=True),
            ),
        )
        for i, score in enumerate(["55", "65", "75", "85", "95"])
    ]
    exam_stats = statistics.build_exam_statistics(
        questions, submissions, participant_count=6, exam_pass_score=Decimal("60")
    )
    assert exam_stats["summary"]["passed_count"] == 4
    assert exam_stats["summary"]["avg_score"] == 75.0
    assert exam_stats["summary"]["std_score"] == 14.14

    assert export._neutralize("=SUM(1,2)") == "'=SUM(1,2)"
    assert export._neutralize("-0.25") == "-0.25"
    assert export._neutralize("+cmd") == "'+cmd"
    assert export._neutralize("\t1") == "'\t1"
    assert export._neutralize("@A1") == "'@A1"
    assert export._neutralize("safe") == "safe"


def test_importers_exporters_and_backup_via_rust(tmp_path) -> None:
    import json

    from app.modules.exam import importers

    # JSON & GBK CSV import
    questions = importers.parse_questions_from_json(
        '{"questions":[{"type":"单选","stem":"1+1","options":[{"key":"A","text":"2"}],"answer":"A","score":5}]}'
    )
    assert questions[0]["type"] == 1
    assert questions[0]["options"] == [{"key": "A", "text": "2"}]

    gbk_csv = "姓名,学号\n张三,20260001\n".encode("gbk")
    participants = importers.parse_participants_from_csv(gbk_csv)
    assert participants == [{"name": "张三", "student_no": "20260001", "_row": 2}]

    # CSV & XLSX export
    payload = {
        "exam": {"title": "Rust 导出测试"},
        "summary": {
            "participant_count": 2,
            "submitted_count": 1,
            "participation_rate": 50.0,
            "avg_score": 80.0,
            "pass_score": 60.0,
            "pass_rate": 100.0,
        },
        "students": [
            {
                "student_no": "=CMD()",
                "name": "张三",
                "total_score": 80.0,
                "max_score": 100.0,
                "rank": 1,
                "percentile": None,
                "tab_hidden_count": 0,
                "snapshot_count": 0,
                "snapshot_ids": [],
                "submitted_at": "2026-10-12T10:00:00Z",
            }
        ],
        "questions": [],
        "knowledge": [],
    }
    csv_bytes = export.build_scores_csv(payload)
    assert csv_bytes.startswith(b"\xef\xbb\xbf")
    assert "'=CMD()" in csv_bytes.decode("utf-8-sig")

    xlsx_bytes = export.build_workbook(payload, site_url="https://example.com")
    assert xlsx_bytes.startswith(b"PK")

    # WebDAV PROPFIND + backup archive roundtrip
    xml = (
        b'<?xml version="1.0" encoding="utf-8"?>'
        b'<D:multistatus xmlns:D="DAV:"><D:response><D:href>/dav/b/a.tar.gz</D:href>'
        b"<D:propstat><D:prop><D:getcontentlength>128</D:getcontentlength>"
        b"<D:resourcetype/></D:prop></D:propstat></D:response></D:multistatus>"
    )
    assert accel.parse_propfind_xml(xml, "https://dav.example.com/dav/b/") == [
        ("a.tar.gz", 128, None)
    ]

    uploads = tmp_path / "uploads"
    uploads.mkdir()
    (uploads / "note.txt").write_text("rust-backup", encoding="utf-8")
    snap = json.loads(accel.backup_scan_uploads_dir(str(uploads), "{}"))
    manifest = json.dumps({"backup_id": "t1", "include_uploads": True, "files": snap})
    arc = tmp_path / "t1.tar.gz"
    table = tmp_path / "todos.jsonl.gz"
    table.write_bytes(gzip.compress(b'{"id":1}\n'))
    size = accel.backup_create_archive(
        str(arc),
        manifest.encode("utf-8"),
        [("todos", str(table))],
        str(uploads),
        ["note.txt"],
    )
    assert size > 0
    assert json.loads(accel.backup_read_manifest(str(arc)))["backup_id"] == "t1"
