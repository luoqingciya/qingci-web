"""题目导入（规划书 11.2）：JSON 与 Excel 两种格式。

题目直接属于某场考试，通过模板一次性导入，不设独立题库。

**JSON 格式**（顶层可以是数组，也可以是 ``{"questions": [...]}``）::

    [
      {
        "type": 1,
        "stem": "以下哪个是 Python 的包管理工具？",
        "options": [
          {"key": "A", "text": "pip"},
          {"key": "B", "text": "npm"}
        ],
        "answer": "A",
        "analysis": "pip 是 Python 的包管理工具。",
        "knowledge_tags": ["Python"],
        "score": 5
      }
    ]

**Excel 格式**（首行表头，列名不区分大小写）::

    type | stem | option_a | option_b | option_c | option_d | answer | analysis | knowledge_tags | score

``type`` 支持数字或中文标签（单选/多选/判断/填空/代码/简答）；
``knowledge_tags`` 用逗号分隔。

解析失败一律抛 ``EXAM_IMPORT_INVALID``，``detail`` 里带行号，便于作者定位。
"""

from __future__ import annotations

import json
from collections.abc import Sequence
from io import BytesIO
from typing import Any

from openpyxl import load_workbook

from app.core.errors import BizError, ErrorCode

#: 题型别名 → 数字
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

#: Excel 里选项列的最大数量（option_a … option_h）
MAX_OPTION_COLUMNS = 8

_REQUIRED_COLUMNS = ("type", "stem")


def _fail(message: str, detail: Any = None) -> BizError:
    return BizError(ErrorCode.EXAM_IMPORT_INVALID, message, detail=detail)


def _parse_type(value: Any) -> int:
    key = str(value).strip().lower()
    if key in TYPE_ALIASES:
        return TYPE_ALIASES[key]
    raise _fail(f"无法识别的题型：{value!r}", detail={"type": value})


def _split_tags(value: Any) -> list[str]:
    if value is None:
        return []
    if isinstance(value, list):
        return [str(item).strip() for item in value if str(item).strip()]
    return [part.strip() for part in str(value).replace("、", ",").split(",") if part.strip()]


def _parse_options(raw: Any, row_label: str) -> list[dict[str, str]]:
    if raw is None:
        return []
    if not isinstance(raw, list):
        raise _fail(f"{row_label} 的 options 必须是数组", detail={"options": raw})
    options: list[dict[str, str]] = []
    for item in raw:
        if not isinstance(item, dict) or "key" not in item or "text" not in item:
            raise _fail(f"{row_label} 的每个选项都需要 key 与 text 字段", detail={"option": item})
        options.append({"key": str(item["key"]).strip(), "text": str(item["text"])})
    return options


def parse_questions_from_json(data: bytes | str) -> list[dict[str, Any]]:
    """解析 JSON 题目。"""
    if isinstance(data, bytes):
        try:
            data = data.decode("utf-8-sig")
        except UnicodeDecodeError as exc:
            raise _fail("JSON 文件不是有效的 UTF-8 编码") from exc

    try:
        payload = json.loads(data)
    except json.JSONDecodeError as exc:
        raise _fail(f"JSON 解析失败：{exc.msg}（第 {exc.lineno} 行）") from exc

    if isinstance(payload, dict):
        payload = payload.get("questions")
    if not isinstance(payload, list):
        raise _fail("JSON 顶层应为数组，或含 questions 数组的对象")

    questions: list[dict[str, Any]] = []
    for index, item in enumerate(payload, start=1):
        if not isinstance(item, dict):
            raise _fail(f"第 {index} 项不是对象", detail={"index": index})
        questions.append(
            {
                "type": _parse_type(item.get("type")),
                "stem": item.get("stem"),
                "options": _parse_options(item.get("options"), f"第 {index} 项"),
                "answer": item.get("answer"),
                "analysis": item.get("analysis"),
                "knowledge_tags": _split_tags(item.get("knowledge_tags")),
                "score": item.get("score", 0),
                "order_no": item.get("order_no"),
            }
        )
    return questions


def _cell(row: Sequence[Any], index_of: dict[str, int], name: str) -> Any:
    """按列名取单元格值；列不存在或该行较短时返回 ``None``。"""
    position = index_of.get(name)
    if position is None or position >= len(row):
        return None
    return row[position]


def parse_questions_from_xlsx(data: bytes) -> list[dict[str, Any]]:
    """解析 Excel 题目（读取第一个工作表）。"""
    try:
        workbook = load_workbook(BytesIO(data), read_only=True, data_only=True)
    except Exception as exc:
        raise _fail("Excel 文件无法解析，请确认是 .xlsx 且未加密") from exc

    sheet = workbook.worksheets[0]
    rows = sheet.iter_rows(values_only=True)
    try:
        header_row = next(rows)
    except StopIteration as exc:
        raise _fail("Excel 内容为空") from exc

    header = [str(cell).strip().lower() if cell is not None else "" for cell in header_row]
    missing = [column for column in _REQUIRED_COLUMNS if column not in header]
    if missing:
        raise _fail(
            f"Excel 缺少必需列：{', '.join(missing)}",
            detail={"header": header, "required": list(_REQUIRED_COLUMNS)},
        )

    index_of = {name: position for position, name in enumerate(header)}
    option_columns = [f"option_{chr(ord('a') + offset)}" for offset in range(MAX_OPTION_COLUMNS)]

    questions: list[dict[str, Any]] = []
    for row_number, row in enumerate(rows, start=2):
        if row is None or all(cell is None or str(cell).strip() == "" for cell in row):
            continue  # 跳过空行

        options = [
            {
                "key": chr(ord("A") + offset),
                "text": str(_cell(row, index_of, column)).strip(),
            }
            for offset, column in enumerate(option_columns)
            if _cell(row, index_of, column) is not None
            and str(_cell(row, index_of, column)).strip()
        ]

        score = _cell(row, index_of, "score")
        questions.append(
            {
                "type": _parse_type(_cell(row, index_of, "type")),
                "stem": _cell(row, index_of, "stem"),
                "options": options,
                "answer": _cell(row, index_of, "answer"),
                "analysis": _cell(row, index_of, "analysis"),
                "knowledge_tags": _split_tags(_cell(row, index_of, "knowledge_tags")),
                "score": 0 if score is None else score,
                "order_no": None,
                "_row": row_number,
            }
        )
    return questions


def parse_questions(filename: str | None, data: bytes) -> list[dict[str, Any]]:
    """按扩展名选择解析器。"""
    name = (filename or "").lower()
    if name.endswith(".json"):
        return parse_questions_from_json(data)
    if name.endswith((".xlsx", ".xlsm")):
        return parse_questions_from_xlsx(data)
    raise _fail("仅支持 .json 与 .xlsx 格式的题目文件")
