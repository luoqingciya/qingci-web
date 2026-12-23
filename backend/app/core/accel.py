"""Rust 原生扩展桥接层（`qingci_accel` 为必选原生依赖）。"""

from __future__ import annotations

from decimal import Decimal
from typing import Any

import qingci_accel as _rust  # type: ignore[import-not-found]


class AccelImageBombError(ValueError):
    """图片像素超过安全阈值（解压炸弹防护）。"""


class AccelInvalidImageError(ValueError):
    """图片内容无法解码或格式损坏。"""


def accel_info() -> dict[str, Any]:
    """供 `/api/health` 观测当前运行的原生扩展版本。"""
    return {
        "enabled": True,
        "backend": "rust",
        "version": getattr(_rust, "__version__", None),
    }


def is_rust_available() -> bool:
    return True


def process_static_image(
    data: bytes,
    *,
    max_edge: int,
    qualities: tuple[int, ...],
    max_output_bytes: int | None,
    thumb_max_edge: int | None,
    max_pixels: int,
) -> tuple[bytes, bytes | None, int]:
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


def sanitize_svg(data: bytes) -> bytes:
    return bytes(_rust.sanitize_svg(data))


def derive_summary(content: str, limit: int) -> str:
    return str(_rust.derive_summary(content, int(limit)))


def highlight_html(text: str, keyword: str) -> str:
    return str(_rust.highlight_html(text, keyword))


def extract_snippet(content: str, keyword: str, *, width: int) -> str:
    return str(_rust.extract_snippet(content, keyword, int(width)))


def neutralize_formula(value: str) -> str:
    return str(_rust.neutralize_formula(value))


def ip2region_resolve_buffer(buffer: bytes, ip: str) -> str | None:
    result = _rust.ip2region_resolve_buffer(buffer, ip)
    return str(result) if result is not None else None


def ip2region_resolve_file(path: str, ip: str) -> str | None:
    result = _rust.ip2region_resolve_file(path, ip)
    return str(result) if result is not None else None


def ip2region_clear_cache() -> None:
    _rust.ip2region_clear_cache()


def normalize_judge_answer(value: str) -> str:
    return str(_rust.normalize_judge_answer(value))


def judge_answer(
    *,
    question_type: int,
    reference_answer: str | None,
    score: str | None,
    user_answer: str | None,
) -> tuple[bool, bool | None, Decimal, bool]:
    auto_scored, correct, score_s, needs_manual = _rust.judge_answer(
        int(question_type),
        reference_answer,
        score,
        user_answer,
    )
    return (
        bool(auto_scored),
        bool(correct) if correct is not None else None,
        Decimal(score_s),
        bool(needs_manual),
    )


def stats_mean(values: list[str]) -> Decimal | None:
    res = _rust.stats_mean(values)
    return Decimal(res) if res is not None else None


def stats_median(values: list[str]) -> Decimal | None:
    res = _rust.stats_median(values)
    return Decimal(res) if res is not None else None


def stats_population_std(values: list[str]) -> Decimal | None:
    res = _rust.stats_population_std(values)
    return Decimal(res) if res is not None else None


def stats_rate(numerator: str, denominator: str) -> Decimal | None:
    res = _rust.stats_rate(numerator, denominator)
    return Decimal(res) if res is not None else None


def stats_resolve_pass_score(exam_pass_score: str | None, max_score: str) -> Decimal:
    return Decimal(_rust.stats_resolve_pass_score(exam_pass_score, max_score))


def stats_score_distribution_json(scores: list[str], max_score: str) -> str:
    return str(_rust.stats_score_distribution_json(scores, max_score))


def stats_discrimination_group_size(count: int, ratio: str) -> int:
    return int(_rust.stats_discrimination_group_size(int(count), ratio))


def build_exam_statistics_json(
    questions_json: str,
    submissions_json: str,
    participant_count: int,
    exam_pass_score: str | None,
) -> str:
    return str(
        _rust.build_exam_statistics_json(
            questions_json,
            submissions_json,
            int(participant_count),
            exam_pass_score,
        )
    )


def knowledge_mastery_json(questions_json: str, submissions_json: str) -> str:
    return str(_rust.knowledge_mastery_json(questions_json, submissions_json))


def rank_submissions_json(submissions_json: str) -> str:
    return str(_rust.rank_submissions_json(submissions_json))


def build_student_report_json(
    questions_json: str,
    submissions_json: str,
    submission_id: int,
) -> str:
    return str(
        _rust.build_student_report_json(questions_json, submissions_json, int(submission_id))
    )


def parse_questions_from_json(data: bytes, max_rows: int) -> str:
    return str(_rust.parse_questions_from_json(data, int(max_rows)))


def parse_questions_from_xlsx(data: bytes, max_uncompressed: int, max_rows: int) -> str:
    return str(_rust.parse_questions_from_xlsx(data, int(max_uncompressed), int(max_rows)))


def parse_participants_from_csv(data: bytes, max_rows: int) -> str:
    return str(_rust.parse_participants_from_csv(data, int(max_rows)))


def parse_participants_from_xlsx(data: bytes, max_uncompressed: int, max_rows: int) -> str:
    return str(_rust.parse_participants_from_xlsx(data, int(max_uncompressed), int(max_rows)))


def export_exam_csv(payload_json: str) -> bytes:
    return bytes(_rust.export_exam_csv(payload_json))


def export_exam_xlsx(payload_json: str, site_url: str) -> bytes:
    return bytes(_rust.export_exam_xlsx(payload_json, site_url))


def export_simple_xlsx(sheet_name: str, rows_json: str) -> bytes:
    return bytes(_rust.export_simple_xlsx(sheet_name, rows_json))


def parse_propfind_xml(xml_bytes: bytes, dir_url: str) -> list[tuple[str, int, str | None]]:
    items = _rust.parse_propfind_xml(xml_bytes, dir_url)
    return [
        (str(name), int(size), str(mod) if mod is not None else None) for name, size, mod in items
    ]


def backup_safe_rel_path(rel_path: str) -> str:
    return str(_rust.backup_safe_rel_path(rel_path))


def backup_scan_uploads_dir(upload_root: str, prev_files_json: str) -> str:
    return str(_rust.backup_scan_uploads_dir(upload_root, prev_files_json))


def backup_create_archive(
    archive_path: str,
    manifest_bytes: bytes,
    changed_tables: list[tuple[str, bytes]],
    upload_root: str,
    files_changed: list[str],
) -> int:
    return int(
        _rust.backup_create_archive(
            archive_path,
            manifest_bytes,
            changed_tables,
            upload_root,
            files_changed,
        )
    )


def backup_read_manifest(archive_path: str) -> str:
    return str(_rust.backup_read_manifest(archive_path))


def backup_stage_tables(
    archive_paths: list[str],
    metadata_json: str,
    existing_tables: list[str],
) -> dict[str, str]:
    raw = _rust.backup_stage_tables(archive_paths, metadata_json, existing_tables)
    return {str(k): str(v) for k, v in raw.items()}


def backup_stage_uploads(
    archive_paths: list[str],
    target_manifest_json: str,
    staging_dir: str,
    upload_root: str,
) -> list[str]:
    return [
        str(p)
        for p in _rust.backup_stage_uploads(
            archive_paths,
            target_manifest_json,
            staging_dir,
            upload_root,
        )
    ]


def backup_apply_uploads(
    staging_dir: str,
    upload_root: str,
    needed: list[str],
) -> tuple[int, int]:
    restored, removed = _rust.backup_apply_uploads(staging_dir, upload_root, needed)
    return int(restored), int(removed)


def collect_server_status_json() -> str:
    return str(_rust.collect_server_status_json())


def collect_server_history_json(limit: int = 1440) -> str:
    return str(_rust.collect_server_history_json(int(limit)))


def start_server_history_sampler() -> bool:
    return bool(_rust.start_server_history_sampler())


def dns_verify_account_json(provider: str, credentials_json: str) -> str:
    return str(_rust.dns_verify_account_json(provider, credentials_json))


def acme_generate_account_key_pem() -> str:
    return str(_rust.acme_generate_account_key_pem())


def cert_parse_pem_json(cert_pem: str) -> str:
    return str(_rust.cert_parse_pem_json(cert_pem))


def cert_validate_pair_json(cert_pem: str, key_pem: str) -> str:
    return str(_rust.cert_validate_pair_json(cert_pem, key_pem))


def acme_issue_certificate_json(request_json: str) -> str:
    return str(_rust.acme_issue_certificate_json(request_json))
