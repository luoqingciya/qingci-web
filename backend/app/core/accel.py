"""Rust 原生加速桥接层（`qingci_accel`），未编译原生扩展时透明回退纯 Python。"""

from __future__ import annotations

from decimal import Decimal
from typing import Any

try:
    import qingci_accel as _rust  # type: ignore[import-not-found]
except ImportError:  # pragma: no cover - 未构建扩展时的兜底环境
    _rust = None


class AccelImageBombError(ValueError):
    """图片像素超过安全阈值（解压炸弹防护）。"""


class AccelInvalidImageError(ValueError):
    """图片内容无法解码或格式损坏。"""


def accel_info() -> dict[str, Any]:
    """供 `/api/health` 观测当前运行的加速后端。"""
    return {
        "enabled": _rust is not None,
        "backend": "rust" if _rust is not None else "python",
        "version": getattr(_rust, "__version__", None) if _rust is not None else None,
    }


def is_rust_available() -> bool:
    return _rust is not None


def process_static_image(
    data: bytes,
    *,
    max_edge: int,
    qualities: tuple[int, ...],
    max_output_bytes: int | None,
    thumb_max_edge: int | None,
    max_pixels: int,
) -> tuple[bytes, bytes | None, int] | None:
    if _rust is None:
        return None
    try:
        main_bytes, thumb_bytes, used_quality = _rust.process_static_image(
            data,
            int(max_edge),
            [int(q) for q in qualities],
            max_output_bytes,
            thumb_max_edge,
            int(max_pixels),
        )
    except ValueError as exc:
        msg = str(exc)
        if msg.startswith("DECOMPRESSION_BOMB:"):
            raise AccelImageBombError(msg) from exc
        raise AccelInvalidImageError(msg) from exc
    return (
        bytes(main_bytes),
        bytes(thumb_bytes) if thumb_bytes is not None else None,
        int(used_quality),
    )


def sanitize_svg(data: bytes) -> bytes | None:
    if _rust is None:
        return None
    return bytes(_rust.sanitize_svg(data))


def derive_summary(content: str, limit: int) -> str | None:
    if _rust is None:
        return None
    return str(_rust.derive_summary(content, int(limit)))


def highlight_html(text: str, keyword: str) -> str | None:
    if _rust is None:
        return None
    return str(_rust.highlight_html(text, keyword))


def extract_snippet(content: str, keyword: str, *, width: int) -> str | None:
    if _rust is None:
        return None
    return str(_rust.extract_snippet(content, keyword, int(width)))


def neutralize_formula(value: str) -> str | None:
    if _rust is None:
        return None
    return str(_rust.neutralize_formula(value))


def compute_score_summary(scores: list[Decimal], max_score: Decimal, pass_score: Decimal) -> (
    tuple[
        int,
        Decimal | None,
        Decimal | None,
        Decimal | None,
        Decimal | None,
        Decimal | None,
        list[int],
    ]
    | None
):
    if _rust is None:
        return None
    passed_count, avg_s, med_s, std_s, hi_s, lo_s, buckets = _rust.compute_score_summary(
        [str(item) for item in scores],
        str(max_score),
        str(pass_score),
    )
    return (
        int(passed_count),
        Decimal(avg_s) if avg_s is not None else None,
        Decimal(med_s) if med_s is not None else None,
        Decimal(std_s) if std_s is not None else None,
        Decimal(hi_s) if hi_s is not None else None,
        Decimal(lo_s) if lo_s is not None else None,
        [int(b) for b in buckets],
    )
