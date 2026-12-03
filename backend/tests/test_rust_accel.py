"""Rust 原生加速扩展（qingci_accel）与纯 Python 兜底路径一致性验证。"""

from __future__ import annotations

import io
from decimal import Decimal

import pytest
from fastapi.testclient import TestClient
from PIL import Image

from app import __version__
from app.core import accel
from app.modules.blog.service import derive_summary
from app.modules.exam import export, statistics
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


def test_rust_extension_is_loaded_and_reported_by_health(client: TestClient) -> None:
    assert accel.is_rust_available() is True
    info = accel.accel_info()
    assert info["enabled"] is True
    assert info["backend"] == "rust"
    assert info["version"] == __version__

    body = client.get("/api/health").json()["data"]
    assert body["accel"] == info


def test_image_resize_and_thumb_match_between_rust_and_python(
    tmp_path, monkeypatch: pytest.MonkeyPatch
) -> None:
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

    monkeypatch.setattr(accel, "_rust", None)
    py_res = _store_image(spec, raw, tmp_path, "py_img", "png")
    assert py_res["mime"] == "image/webp"
    with Image.open(tmp_path / "py_img.webp") as img:
        assert max(img.size) == expected_edge


def test_svg_sanitizer_parity_between_rust_and_python(monkeypatch: pytest.MonkeyPatch) -> None:
    evil = (
        b'<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink">'
        b'<script>alert(1)</script><rect width="8" height="8" onload="alert(2)" '
        b'style="fill:red;background:url(https://evil.example)" />'
        b'<a xlink:href="javascript:alert(3)"><text>hello</text></a></svg>'
    )
    rust_clean = _sanitize_svg(evil)
    assert b"<script" not in rust_clean
    assert b"onload" not in rust_clean
    assert b"javascript:" not in rust_clean
    assert b"url(" not in rust_clean
    assert b"<rect" in rust_clean
    assert b"<text>hello</text>" in rust_clean
    assert _sanitize_svg(rust_clean) == rust_clean

    monkeypatch.setattr(accel, "_rust", None)
    py_clean = _sanitize_svg(evil)
    assert b"<script" not in py_clean
    assert b"<rect" in py_clean


def test_text_helpers_parity_between_rust_and_python(monkeypatch: pytest.MonkeyPatch) -> None:
    markdown = "# 标题\n\n![alt](img.webp) [点此查看](https://example.com) ```py\nprint(1)\n``` **正文** <em>hi</em>"
    rust_summary = derive_summary(markdown, 80)
    rust_hl = _highlight("<b>Python</b> & python", "python")
    rust_snip = _snippet("a   b\n  Python   tail   content", "python", width=18)

    monkeypatch.setattr(accel, "_rust", None)
    assert derive_summary(markdown, 80) == rust_summary
    assert _highlight("<b>Python</b> & python", "python") == rust_hl
    assert _snippet("a   b\n  Python   tail   content", "python", width=18) == rust_snip


def test_statistics_and_formula_neutralize_parity(monkeypatch: pytest.MonkeyPatch) -> None:
    questions = [
        QuestionInfo(id=1, order_no=1, type=1, score=Decimal("50"), knowledge_tags=("A",)),
        QuestionInfo(id=2, order_no=2, type=1, score=Decimal("50"), knowledge_tags=("B",)),
    ]
    submissions = [
        SubmissionInfo(
            submission_id=i + 1,
            participant_id=i + 1,
            student_no=f"S{i+1}",
            name=f"学生{i+1}",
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
    rust_stats = statistics.build_exam_statistics(
        questions, submissions, participant_count=6, exam_pass_score=Decimal("60")
    )
    rust_formulas = [
        export._neutralize(v) for v in ("=SUM(1,2)", "-0.25", "+cmd", "\t1", "@A1", "safe")
    ]

    monkeypatch.setattr(accel, "_rust", None)
    py_stats = statistics.build_exam_statistics(
        questions, submissions, participant_count=6, exam_pass_score=Decimal("60")
    )
    py_formulas = [
        export._neutralize(v) for v in ("=SUM(1,2)", "-0.25", "+cmd", "\t1", "@A1", "safe")
    ]

    assert rust_stats["summary"] == py_stats["summary"]
    assert rust_formulas == py_formulas
