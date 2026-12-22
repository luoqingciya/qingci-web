"""题目与名单导入薄封装：JSON / CSV(UTF-8/GBK) / XLSX 解析与安全校验由 Rust `qingci_accel` 实现。"""

from __future__ import annotations

import json
from typing import Any

from app.core import accel
from app.core.errors import BizError, ErrorCode

#: 题型别名 → 数字（保留常量供外部引用）
TYPE_ALIASES: dict[str, int] = {
    "1": 1,
    "2": 2,
    "3": 3,
    "4": 4,
    "5": 5,
    "6": 6,
    "单选": 1,
    "多选": 2,
    "判断": 3,
    "填空": 4,
    "代码": 5,
    "简答": 6,
    "single": 1,
    "multiple": 2,
    "judge": 3,
    "blank": 4,
    "code": 5,
    "essay": 6,
}

PARTICIPANT_ALIASES: dict[str, str] = {
    "name": "name",
    "姓名": "name",
    "名字": "name",
    "student_no": "student_no",
    "studentno": "student_no",
    "学号": "student_no",
    "考号": "student_no",
    "编号": "student_no",
}

MAX_OPTION_COLUMNS = 8
MAX_XLSX_UNCOMPRESSED_BYTES = 64 * 1024 * 1024
MAX_QUESTION_ROWS = 500
MAX_PARTICIPANT_ROWS = 5_000


def _fail(message: str, detail: Any = None) -> BizError:
    return BizError(ErrorCode.EXAM_IMPORT_INVALID, message, detail=detail)


def _raise_import_error(exc: ValueError) -> BizError:
    raw = str(exc)
    try:
        payload = json.loads(raw)
        if isinstance(payload, dict) and "message" in payload:
            return _fail(str(payload["message"]), detail=payload.get("detail"))
    except (json.JSONDecodeError, TypeError):
        pass
    return _fail(raw)


def parse_questions_from_json(data: bytes | str) -> list[dict[str, Any]]:
    """解析 JSON 题目。"""
    raw = data.encode("utf-8") if isinstance(data, str) else data
    try:
        return json.loads(accel.parse_questions_from_json(raw, MAX_QUESTION_ROWS))  # type: ignore[no-any-return]
    except ValueError as exc:
        raise _raise_import_error(exc) from exc


def parse_questions_from_xlsx(data: bytes) -> list[dict[str, Any]]:
    """解析 Excel 题目（读取第一个工作表）。"""
    try:
        return json.loads(  # type: ignore[no-any-return]
            accel.parse_questions_from_xlsx(data, MAX_XLSX_UNCOMPRESSED_BYTES, MAX_QUESTION_ROWS)
        )
    except ValueError as exc:
        raise _raise_import_error(exc) from exc


def parse_questions(filename: str | None, data: bytes) -> list[dict[str, Any]]:
    """按扩展名选择解析器。"""
    name = (filename or "").lower()
    if name.endswith(".json"):
        return parse_questions_from_json(data)
    if name.endswith(".xlsx"):
        return parse_questions_from_xlsx(data)
    if name.endswith(".xlsm"):
        raise _fail("不支持 .xlsm（宏启用工作簿），请另存为 .xlsx 后再导入")
    raise _fail("仅支持 .json 与 .xlsx 格式的题目文件")


def parse_participants_from_csv(data: bytes) -> list[dict[str, Any]]:
    """解析 CSV 名单。"""
    try:
        return json.loads(accel.parse_participants_from_csv(data, MAX_PARTICIPANT_ROWS))  # type: ignore[no-any-return]
    except ValueError as exc:
        raise _raise_import_error(exc) from exc


def parse_participants_from_xlsx(data: bytes) -> list[dict[str, Any]]:
    """解析 Excel 名单（第一个工作表）。"""
    try:
        return json.loads(  # type: ignore[no-any-return]
            accel.parse_participants_from_xlsx(
                data, MAX_XLSX_UNCOMPRESSED_BYTES, MAX_PARTICIPANT_ROWS
            )
        )
    except ValueError as exc:
        raise _raise_import_error(exc) from exc


def parse_participants(filename: str | None, data: bytes) -> list[dict[str, Any]]:
    """按扩展名选择名单解析器。"""
    name = (filename or "").lower()
    if name.endswith(".csv"):
        return parse_participants_from_csv(data)
    if name.endswith(".xlsx"):
        return parse_participants_from_xlsx(data)
    if name.endswith(".xlsm"):
        raise _fail("不支持 .xlsm（宏启用工作簿），请另存为 .xlsx 后再导入")
    raise _fail("名单仅支持 .csv 与 .xlsx 格式")
