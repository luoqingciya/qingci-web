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

import csv
import io
import json
import zipfile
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
    if len(payload) > MAX_QUESTION_ROWS:
        raise _fail(f"单次最多导入 {MAX_QUESTION_ROWS} 道题，请拆分文件后分次导入")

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


# xlsx 本质是个 ZIP：压缩比极高的小文件能解出几个 GB。
# 这里限制「解压后总大小」与单表行数，避免一次导入把内存和 CPU 吃光。
MAX_XLSX_UNCOMPRESSED_BYTES = 64 * 1024 * 1024
MAX_QUESTION_ROWS = 500
MAX_PARTICIPANT_ROWS = 5_000


def _ensure_xlsx_safe(data: bytes) -> None:
    """打开之前先看 ZIP 目录：解压后总大小超限直接拒收。

    ``zipfile`` 只读中央目录、不解压，成本极低；等 openpyxl 真去解压再发现
    就晚了——那时内存已经被吃掉。
    """
    try:
        with zipfile.ZipFile(BytesIO(data)) as archive:
            total = sum(item.file_size for item in archive.infolist())
    except zipfile.BadZipFile as exc:
        raise _fail("Excel 文件无法解析，请确认是 .xlsx 且未加密") from exc
    if total > MAX_XLSX_UNCOMPRESSED_BYTES:
        raise _fail(
            f"Excel 解压后过大（{total // (1024 * 1024)} MB），"
            f"上限 {MAX_XLSX_UNCOMPRESSED_BYTES // (1024 * 1024)} MB"
        )


def parse_questions_from_xlsx(data: bytes) -> list[dict[str, Any]]:
    """解析 Excel 题目（读取第一个工作表）。"""
    _ensure_xlsx_safe(data)
    try:
        workbook = load_workbook(BytesIO(data), read_only=True, data_only=True)
    except Exception as exc:
        raise _fail("Excel 文件无法解析，请确认是 .xlsx 且未加密") from exc

    try:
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
        option_columns = [
            f"option_{chr(ord('a') + offset)}" for offset in range(MAX_OPTION_COLUMNS)
        ]

        questions: list[dict[str, Any]] = []
        for row_number, row in enumerate(rows, start=2):
            if row_number - 1 > MAX_QUESTION_ROWS:
                raise _fail(f"单次最多导入 {MAX_QUESTION_ROWS} 道题，请拆分文件后分次导入")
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
    finally:
        workbook.close()


def parse_questions(filename: str | None, data: bytes) -> list[dict[str, Any]]:
    """按扩展名选择解析器。"""
    name = (filename or "").lower()
    if name.endswith(".json"):
        return parse_questions_from_json(data)
    if name.endswith(".xlsx"):
        return parse_questions_from_xlsx(data)
    if name.endswith(".xlsm"):
        # 宏启用工作簿：我们从不执行宏，但也没理由接收别人的宏载体
        raise _fail("不支持 .xlsm（宏启用工作簿），请另存为 .xlsx 后再导入")
    raise _fail("仅支持 .json 与 .xlsx 格式的题目文件")


# ---------------- 考生名单 ----------------


#: 名单列的别名（兼容中文表头）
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


def _decode_text(data: bytes) -> str:
    """解码文本文件。

    先试 UTF-8（带 BOM 兼容），失败再试 GBK——国内用户从 Excel 另存的 CSV
    通常是 GBK 编码，只按 UTF-8 解会直接报错。
    """
    for encoding in ("utf-8-sig", "gbk"):
        try:
            return data.decode(encoding)
        except UnicodeDecodeError:
            continue
    raise _fail("文件编码无法识别，请另存为 UTF-8 或改用 .xlsx")


def _canonical_columns(header: Sequence[Any]) -> dict[str, int]:
    """把表头映射为「规范列名 → 下标」。"""
    mapping: dict[str, int] = {}
    for position, cell in enumerate(header):
        if cell is None:
            continue
        key = str(cell).strip().lower().replace(" ", "")
        canonical = PARTICIPANT_ALIASES.get(key)
        if canonical and canonical not in mapping:
            mapping[canonical] = position
    return mapping


def _build_participant_rows(
    rows: Sequence[Sequence[Any]], mapping: dict[str, int], *, start_row: int
) -> list[dict[str, Any]]:
    missing = [column for column in ("name", "student_no") if column not in mapping]
    if missing:
        raise _fail(f"名单缺少必需列：{', '.join(missing)}（可用中文表头 姓名 / 学号）")

    participants: list[dict[str, Any]] = []
    for offset, row in enumerate(rows):
        if row is None:
            continue
        name_index = mapping["name"]
        student_index = mapping["student_no"]
        name = row[name_index] if name_index < len(row) else None
        student_no = row[student_index] if student_index < len(row) else None
        if name is None and student_no is None:
            continue  # 跳过空行
        row_number = start_row + offset
        name_text = str(name).strip() if name else ""
        student_no_text = str(student_no).strip() if student_no else ""
        if not name_text:
            raise _fail(f"第 {row_number} 行缺少姓名")
        if len(name_text) > 64:
            raise _fail(f"第 {row_number} 行姓名长度不能超过 64 个字符")
        if not student_no_text:
            raise _fail(f"第 {row_number} 行缺少学号")
        if len(student_no_text) > 64:
            raise _fail(f"第 {row_number} 行学号长度不能超过 64 个字符")
        participants.append(
            {
                "name": name_text,
                "student_no": student_no_text,
                "_row": row_number,
            }
        )
    return participants


def parse_participants_from_csv(data: bytes) -> list[dict[str, Any]]:
    """解析 CSV 名单。"""
    text = _decode_text(data)
    reader = csv.reader(io.StringIO(text))
    try:
        header = next(reader)
    except StopIteration as exc:
        raise _fail("CSV 内容为空") from exc

    mapping = _canonical_columns(header)
    rows: list[list[str]] = []
    for row in reader:
        if len(rows) >= MAX_PARTICIPANT_ROWS:
            raise _fail(f"单次最多导入 {MAX_PARTICIPANT_ROWS} 人，请拆分文件后分次导入")
        rows.append(row)
    return _build_participant_rows(rows, mapping, start_row=2)


def parse_participants_from_xlsx(data: bytes) -> list[dict[str, Any]]:
    """解析 Excel 名单（第一个工作表）。"""
    _ensure_xlsx_safe(data)
    try:
        workbook = load_workbook(BytesIO(data), read_only=True, data_only=True)
    except Exception as exc:
        raise _fail("Excel 文件无法解析，请确认是 .xlsx 且未加密") from exc

    try:
        sheet = workbook.worksheets[0]
        rows = sheet.iter_rows(values_only=True)
        try:
            header = next(rows)
        except StopIteration as exc:
            raise _fail("Excel 内容为空") from exc

        mapping = _canonical_columns(header)
        # 一次性物化整个工作表最容易被撑爆：先计数，超限就不往下走
        body: list[list[Any]] = []
        for row in rows:
            if len(body) >= MAX_PARTICIPANT_ROWS:
                raise _fail(f"单次最多导入 {MAX_PARTICIPANT_ROWS} 人，请拆分文件后分次导入")
            body.append(list(row))
        return _build_participant_rows(body, mapping, start_row=2)
    finally:
        workbook.close()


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
