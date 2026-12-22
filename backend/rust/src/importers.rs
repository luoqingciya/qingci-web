use std::collections::HashMap;
use std::io::Cursor;

use calamine::{Data, Reader, Xlsx};
use encoding_rs::GBK;
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use serde_json::{json, Map, Value};
use zip::ZipArchive;

const MAX_OPTION_COLUMNS: usize = 8;
const REQUIRED_QUESTION_COLS: &[&str] = &["type", "stem"];

fn import_err(message: impl Into<String>) -> String {
    json!({ "message": message.into(), "detail": Value::Null }).to_string()
}

fn import_err_detail(message: impl Into<String>, detail: Value) -> String {
    json!({ "message": message.into(), "detail": detail }).to_string()
}

fn lookup_type_alias(key: &str) -> Option<i64> {
    match key {
        "1" | "单选" | "single" => Some(1),
        "2" | "多选" | "multiple" => Some(2),
        "3" | "判断" | "judge" => Some(3),
        "4" | "填空" | "blank" => Some(4),
        "5" | "代码" | "code" => Some(5),
        "6" | "简答" | "essay" => Some(6),
        _ => None,
    }
}

fn lookup_participant_alias(key: &str) -> Option<&'static str> {
    match key {
        "name" | "姓名" | "名字" => Some("name"),
        "student_no" | "studentno" | "学号" | "考号" | "编号" => Some("student_no"),
        _ => None,
    }
}

fn json_value_to_string(v: &Value) -> String {
    match v {
        Value::Null => "None".to_string(),
        Value::Bool(true) => "True".to_string(),
        Value::Bool(false) => "False".to_string(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

fn parse_type_value(v: &Value) -> Result<i64, String> {
    let key = json_value_to_string(v).trim().to_lowercase();
    lookup_type_alias(&key)
        .ok_or_else(|| import_err_detail(format!("无法识别的题型：{v}"), json!({ "type": v })))
}

fn split_tags_value(v: Option<&Value>) -> Vec<String> {
    match v {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(items)) => items
            .iter()
            .map(|it| json_value_to_string(it).trim().to_string())
            .filter(|s| !s.is_empty())
            .collect(),
        Some(other) => json_value_to_string(other)
            .replace('、', ",")
            .split(',')
            .map(|p| p.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect(),
    }
}

fn parse_options_value(raw: Option<&Value>, row_label: &str) -> Result<Vec<Value>, String> {
    let Some(val) = raw else {
        return Ok(Vec::new());
    };
    if val.is_null() {
        return Ok(Vec::new());
    }
    let Some(arr) = val.as_array() else {
        return Err(import_err_detail(
            format!("{row_label} 的 options 必须是数组"),
            json!({ "options": val }),
        ));
    };
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let Some(obj) = item.as_object() else {
            return Err(import_err_detail(
                format!("{row_label} 的每个选项都需要 key 与 text 字段"),
                json!({ "option": item }),
            ));
        };
        let (Some(key), Some(text)) = (obj.get("key"), obj.get("text")) else {
            return Err(import_err_detail(
                format!("{row_label} 的每个选项都需要 key 与 text 字段"),
                json!({ "option": item }),
            ));
        };
        out.push(json!({
            "key": json_value_to_string(key).trim(),
            "text": json_value_to_string(text),
        }));
    }
    Ok(out)
}

fn cell_to_json(cell: &Data) -> Value {
    match cell {
        Data::Empty => Value::Null,
        Data::String(s) => Value::String(s.clone()),
        Data::Int(i) => json!(i),
        Data::Float(f) => {
            if f.is_finite() && f.fract() == 0.0 && *f >= i64::MIN as f64 && *f <= i64::MAX as f64 {
                json!(*f as i64)
            } else {
                json!(f)
            }
        }
        Data::Bool(b) => Value::Bool(*b),
        Data::DateTime(dt) => Value::String(dt.to_string()),
        Data::DateTimeIso(s) | Data::DurationIso(s) => Value::String(s.clone()),
        Data::Error(e) => Value::String(format!("{e:?}")),
    }
}

fn cell_to_trimmed_string(cell: &Data) -> Option<String> {
    match cell {
        Data::Empty => None,
        Data::String(s) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            }
        }
        other => {
            let s = json_value_to_string(&cell_to_json(other));
            let trimmed = s.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            }
        }
    }
}

fn cell_is_blank(cell: Option<&Data>) -> bool {
    match cell {
        None | Some(Data::Empty) => true,
        Some(other) => json_value_to_string(&cell_to_json(other)).trim().is_empty(),
    }
}

fn ensure_xlsx_safe(data: &[u8], max_uncompressed: u64) -> Result<(), String> {
    let mut archive = ZipArchive::new(Cursor::new(data))
        .map_err(|_| import_err("Excel 文件无法解析，请确认是 .xlsx 且未加密"))?;
    let mut total: u64 = 0;
    for i in 0..archive.len() {
        let entry = archive
            .by_index_raw(i)
            .map_err(|_| import_err("Excel 文件无法解析，请确认是 .xlsx 且未加密"))?;
        total = total.saturating_add(entry.size());
    }
    if total > max_uncompressed {
        return Err(import_err(format!(
            "Excel 解压后过大（{} MB），上限 {} MB",
            total / (1024 * 1024),
            max_uncompressed / (1024 * 1024)
        )));
    }
    Ok(())
}

fn open_first_sheet(data: &[u8], max_uncompressed: u64) -> Result<calamine::Range<Data>, String> {
    ensure_xlsx_safe(data, max_uncompressed)?;
    let mut workbook: Xlsx<_> = Xlsx::new(Cursor::new(data))
        .map_err(|_| import_err("Excel 文件无法解析，请确认是 .xlsx 且未加密"))?;
    let Some(range_res) = workbook.worksheet_range_at(0) else {
        return Err(import_err("Excel 内容为空"));
    };
    range_res.map_err(|_| import_err("Excel 文件无法解析，请确认是 .xlsx 且未加密"))
}

pub(crate) fn parse_questions_from_json_core(
    data: &[u8],
    max_rows: usize,
) -> Result<String, String> {
    let raw_str =
        std::str::from_utf8(data).map_err(|_| import_err("JSON 文件不是有效的 UTF-8 编码"))?;
    let text = raw_str.strip_prefix('\u{feff}').unwrap_or(raw_str);
    let payload: Value = serde_json::from_str(text)
        .map_err(|e| import_err(format!("JSON 解析失败：{e}（第 {} 行）", e.line())))?;

    let list_val = match &payload {
        Value::Object(obj) => obj.get("questions"),
        other => Some(other),
    };
    let Some(items) = list_val.and_then(Value::as_array) else {
        return Err(import_err("JSON 顶层应为数组，或含 questions 数组的对象"));
    };
    if items.len() > max_rows {
        return Err(import_err(format!(
            "单次最多导入 {max_rows} 道题，请拆分文件后分次导入"
        )));
    }

    let mut questions = Vec::with_capacity(items.len());
    for (idx, item) in items.iter().enumerate() {
        let row_no = idx + 1;
        let Some(obj) = item.as_object() else {
            return Err(import_err_detail(
                format!("第 {row_no} 项不是对象"),
                json!({ "index": row_no }),
            ));
        };
        let q_type = parse_type_value(obj.get("type").unwrap_or(&Value::Null))?;
        let options = parse_options_value(obj.get("options"), &format!("第 {row_no} 项"))?;
        let score = obj.get("score").cloned().unwrap_or_else(|| json!(0));
        questions.push(json!({
            "type": q_type,
            "stem": obj.get("stem").cloned().unwrap_or(Value::Null),
            "options": options,
            "answer": obj.get("answer").cloned().unwrap_or(Value::Null),
            "analysis": obj.get("analysis").cloned().unwrap_or(Value::Null),
            "knowledge_tags": split_tags_value(obj.get("knowledge_tags")),
            "score": score,
            "order_no": obj.get("order_no").cloned().unwrap_or(Value::Null),
        }));
    }
    serde_json::to_string(&questions).map_err(|e| import_err(e.to_string()))
}

pub(crate) fn parse_questions_from_xlsx_core(
    data: &[u8],
    max_uncompressed: u64,
    max_rows: usize,
) -> Result<String, String> {
    let range = open_first_sheet(data, max_uncompressed)?;
    let mut rows_iter = range.rows();
    let Some(header_row) = rows_iter.next() else {
        return Err(import_err("Excel 内容为空"));
    };

    let header: Vec<String> = header_row
        .iter()
        .map(|cell| {
            if matches!(cell, Data::Empty) {
                String::new()
            } else {
                json_value_to_string(&cell_to_json(cell))
                    .trim()
                    .to_lowercase()
            }
        })
        .collect();

    let missing: Vec<&str> = REQUIRED_QUESTION_COLS
        .iter()
        .copied()
        .filter(|col| !header.iter().any(|h| h == col))
        .collect();
    if !missing.is_empty() {
        return Err(import_err_detail(
            format!("Excel 缺少必需列：{}", missing.join(", ")),
            json!({ "header": header, "required": REQUIRED_QUESTION_COLS }),
        ));
    }

    let mut index_of: HashMap<&str, usize> = HashMap::new();
    for (pos, name) in header.iter().enumerate() {
        index_of.insert(name.as_str(), pos);
    }

    let mut questions = Vec::new();
    for (offset, row) in rows_iter.enumerate() {
        let row_number = offset + 2;
        if row_number - 1 > max_rows {
            return Err(import_err(format!(
                "单次最多导入 {max_rows} 道题，请拆分文件后分次导入"
            )));
        }
        if row.iter().all(|c| cell_is_blank(Some(c))) {
            continue;
        }

        let cell_at =
            |name: &str| -> Option<&Data> { index_of.get(name).and_then(|&pos| row.get(pos)) };

        let mut options = Vec::new();
        for opt_idx in 0..MAX_OPTION_COLUMNS {
            let col_name = format!("option_{}", (b'a' + opt_idx as u8) as char);
            if let Some(cell) = cell_at(&col_name) {
                if let Some(text) = cell_to_trimmed_string(cell) {
                    options.push(json!({
                        "key": ((b'A' + opt_idx as u8) as char).to_string(),
                        "text": text,
                    }));
                }
            }
        }

        let type_val = cell_at("type").map(cell_to_json).unwrap_or(Value::Null);
        let q_type = parse_type_value(&type_val)?;
        let score_val = cell_at("score")
            .filter(|c| !matches!(c, Data::Empty))
            .map(cell_to_json)
            .unwrap_or_else(|| json!(0));
        let tags_val = cell_at("knowledge_tags").map(cell_to_json);

        let mut obj = Map::new();
        obj.insert("type".to_string(), json!(q_type));
        obj.insert(
            "stem".to_string(),
            cell_at("stem").map(cell_to_json).unwrap_or(Value::Null),
        );
        obj.insert("options".to_string(), Value::Array(options));
        obj.insert(
            "answer".to_string(),
            cell_at("answer").map(cell_to_json).unwrap_or(Value::Null),
        );
        obj.insert(
            "analysis".to_string(),
            cell_at("analysis").map(cell_to_json).unwrap_or(Value::Null),
        );
        obj.insert(
            "knowledge_tags".to_string(),
            json!(split_tags_value(tags_val.as_ref())),
        );
        obj.insert("score".to_string(), score_val);
        obj.insert("order_no".to_string(), Value::Null);
        obj.insert("_row".to_string(), json!(row_number));
        questions.push(Value::Object(obj));
    }

    serde_json::to_string(&questions).map_err(|e| import_err(e.to_string()))
}

fn decode_text_utf8_or_gbk(data: &[u8]) -> Result<String, String> {
    if let Ok(s) = std::str::from_utf8(data) {
        return Ok(s.strip_prefix('\u{feff}').unwrap_or(s).to_string());
    }
    if let Some(decoded) = GBK.decode_without_bom_handling_and_without_replacement(data) {
        return Ok(decoded.into_owned());
    }
    Err(import_err("文件编码无法识别，请另存为 UTF-8 或改用 .xlsx"))
}

fn canonical_participant_columns(header: &[Option<String>]) -> HashMap<&'static str, usize> {
    let mut mapping = HashMap::new();
    for (pos, cell) in header.iter().enumerate() {
        let Some(raw) = cell else {
            continue;
        };
        let key = raw.trim().to_lowercase().replace(' ', "");
        if let Some(canonical) = lookup_participant_alias(&key) {
            mapping.entry(canonical).or_insert(pos);
        }
    }
    mapping
}

fn build_participant_rows(
    rows: &[Vec<Option<String>>],
    mapping: &HashMap<&'static str, usize>,
    start_row: usize,
) -> Result<String, String> {
    let missing: Vec<&str> = ["name", "student_no"]
        .into_iter()
        .filter(|col| !mapping.contains_key(col))
        .collect();
    if !missing.is_empty() {
        return Err(import_err(format!(
            "名单缺少必需列：{}（可用中文表头 姓名 / 学号）",
            missing.join(", ")
        )));
    }

    let name_idx = mapping["name"];
    let student_idx = mapping["student_no"];
    let mut out = Vec::new();
    for (offset, row) in rows.iter().enumerate() {
        let name = row.get(name_idx).and_then(Option::as_deref);
        let student_no = row.get(student_idx).and_then(Option::as_deref);
        if name.is_none() && student_no.is_none() {
            continue;
        }
        let row_number = start_row + offset;
        let name_text = name.unwrap_or("").trim();
        let student_text = student_no.unwrap_or("").trim();
        if name_text.is_empty() {
            return Err(import_err(format!("第 {row_number} 行缺少姓名")));
        }
        if name_text.chars().count() > 64 {
            return Err(import_err(format!(
                "第 {row_number} 行姓名长度不能超过 64 个字符"
            )));
        }
        if student_text.is_empty() {
            return Err(import_err(format!("第 {row_number} 行缺少学号")));
        }
        if student_text.chars().count() > 64 {
            return Err(import_err(format!(
                "第 {row_number} 行学号长度不能超过 64 个字符"
            )));
        }
        out.push(json!({
            "name": name_text,
            "student_no": student_text,
            "_row": row_number,
        }));
    }
    serde_json::to_string(&out).map_err(|e| import_err(e.to_string()))
}

pub(crate) fn parse_participants_from_csv_core(
    data: &[u8],
    max_rows: usize,
) -> Result<String, String> {
    let text = decode_text_utf8_or_gbk(data)?;
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(false)
        .flexible(true)
        .from_reader(text.as_bytes());

    let mut records = reader.records();
    let Some(header_res) = records.next() else {
        return Err(import_err("CSV 内容为空"));
    };
    let header_rec = header_res.map_err(|e| import_err(format!("CSV 解析失败：{e}")))?;
    let header: Vec<Option<String>> = header_rec.iter().map(|s| Some(s.to_string())).collect();
    let mapping = canonical_participant_columns(&header);

    let mut rows = Vec::new();
    for rec_res in records {
        if rows.len() >= max_rows {
            return Err(import_err(format!(
                "单次最多导入 {max_rows} 人，请拆分文件后分次导入"
            )));
        }
        let rec = rec_res.map_err(|e| import_err(format!("CSV 解析失败：{e}")))?;
        rows.push(rec.iter().map(|s| Some(s.to_string())).collect());
    }
    build_participant_rows(&rows, &mapping, 2)
}

pub(crate) fn parse_participants_from_xlsx_core(
    data: &[u8],
    max_uncompressed: u64,
    max_rows: usize,
) -> Result<String, String> {
    let range = open_first_sheet(data, max_uncompressed)?;
    let mut rows_iter = range.rows();
    let Some(header_row) = rows_iter.next() else {
        return Err(import_err("Excel 内容为空"));
    };
    let header: Vec<Option<String>> = header_row
        .iter()
        .map(|cell| {
            if matches!(cell, Data::Empty) {
                None
            } else {
                Some(json_value_to_string(&cell_to_json(cell)))
            }
        })
        .collect();
    let mapping = canonical_participant_columns(&header);

    let mut rows = Vec::new();
    for row in rows_iter {
        if rows.len() >= max_rows {
            return Err(import_err(format!(
                "单次最多导入 {max_rows} 人，请拆分文件后分次导入"
            )));
        }
        let converted: Vec<Option<String>> = row
            .iter()
            .map(|cell| {
                if matches!(cell, Data::Empty) {
                    None
                } else {
                    Some(json_value_to_string(&cell_to_json(cell)))
                }
            })
            .collect();
        rows.push(converted);
    }
    build_participant_rows(&rows, &mapping, 2)
}

#[pyfunction]
pub fn parse_questions_from_json(py: Python<'_>, data: &[u8], max_rows: usize) -> PyResult<String> {
    let owned = data.to_vec();
    py.detach(|| parse_questions_from_json_core(&owned, max_rows))
        .map_err(PyValueError::new_err)
}

#[pyfunction]
pub fn parse_questions_from_xlsx(
    py: Python<'_>,
    data: &[u8],
    max_uncompressed: u64,
    max_rows: usize,
) -> PyResult<String> {
    let owned = data.to_vec();
    py.detach(|| parse_questions_from_xlsx_core(&owned, max_uncompressed, max_rows))
        .map_err(PyValueError::new_err)
}

#[pyfunction]
pub fn parse_participants_from_csv(
    py: Python<'_>,
    data: &[u8],
    max_rows: usize,
) -> PyResult<String> {
    let owned = data.to_vec();
    py.detach(|| parse_participants_from_csv_core(&owned, max_rows))
        .map_err(PyValueError::new_err)
}

#[pyfunction]
pub fn parse_participants_from_xlsx(
    py: Python<'_>,
    data: &[u8],
    max_uncompressed: u64,
    max_rows: usize,
) -> PyResult<String> {
    let owned = data.to_vec();
    py.detach(|| parse_participants_from_xlsx_core(&owned, max_uncompressed, max_rows))
        .map_err(PyValueError::new_err)
}
