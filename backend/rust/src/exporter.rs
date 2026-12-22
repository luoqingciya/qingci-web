use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use rust_xlsxwriter::{Color, Format, FormatAlign, Workbook, Worksheet};
use serde_json::Value;

use crate::stats::neutralize_formula_core;

const UTF8_BOM: &[u8] = b"\xef\xbb\xbf";

const SCORE_HEADERS: &[&str] = &[
    "学号",
    "姓名",
    "总分",
    "满分",
    "排名",
    "百分位",
    "切屏次数",
    "抓拍次数",
    "提交时间",
];

const QUESTION_HEADERS: &[&str] = &[
    "题号",
    "题型",
    "满分",
    "平均分",
    "正确率",
    "区分度",
    "作答人数",
];

const KNOWLEDGE_HEADERS: &[&str] = &[
    "知识点",
    "题目数",
    "参考人数",
    "满分合计",
    "得分合计",
    "掌握度",
];

const BEHAVIOR_HEADERS: &[&str] = &[
    "学号",
    "姓名",
    "切屏次数",
    "抓拍图片链接",
    "IP",
    "浏览器",
    "操作系统",
    "失焦次数",
    "异常合计",
    "设备指纹",
];

const BEHAVIOR_WIDTHS: &[f64] = &[12.0, 10.0, 10.0, 46.0, 16.0, 22.0, 20.0, 10.0, 10.0, 20.0];

fn neutralize_cell_str(value: &str) -> String {
    if value.is_empty() {
        return String::new();
    }
    if (value.starts_with('+') || value.starts_with('-'))
        && value.trim().parse::<f64>().is_ok_and(f64::is_finite)
    {
        return value.to_string();
    }
    neutralize_formula_core(value)
}

fn value_as_f64(v: Option<&Value>) -> Option<f64> {
    match v {
        Some(Value::Number(n)) => n.as_f64(),
        Some(Value::String(s)) => s.trim().parse::<f64>().ok().filter(|f| f.is_finite()),
        _ => None,
    }
}

fn format_percent(v: Option<&Value>) -> String {
    match value_as_f64(v) {
        Some(num) => format!("{num:.2}%"),
        None => "—".to_string(),
    }
}

fn format_number(v: Option<&Value>) -> String {
    match v {
        None | Some(Value::Null) => "—".to_string(),
        Some(Value::Number(n)) => n.to_string(),
        Some(Value::String(s)) => s.clone(),
        Some(Value::Bool(true)) => "True".to_string(),
        Some(Value::Bool(false)) => "False".to_string(),
        Some(other) => other.to_string(),
    }
}

fn get_str<'a>(obj: &'a Value, key: &str) -> &'a str {
    obj.get(key).and_then(Value::as_str).unwrap_or("")
}

fn get_i64_or_zero(obj: &Value, key: &str) -> i64 {
    obj.get(key).and_then(Value::as_i64).unwrap_or(0)
}

fn csv_cell(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::Bool(true) => "True".to_string(),
        Value::Bool(false) => "False".to_string(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => neutralize_cell_str(s),
        other => neutralize_cell_str(&other.to_string()),
    }
}

fn build_score_rows(payload: &Value) -> Vec<Vec<Value>> {
    let Some(students) = payload.get("students").and_then(Value::as_array) else {
        return Vec::new();
    };
    students
        .iter()
        .map(|row| {
            vec![
                Value::String(get_str(row, "student_no").to_string()),
                Value::String(get_str(row, "name").to_string()),
                row.get("total_score").cloned().unwrap_or(Value::Null),
                row.get("max_score").cloned().unwrap_or(Value::Null),
                row.get("rank").cloned().unwrap_or(Value::Null),
                Value::String(format_percent(row.get("percentile"))),
                Value::from(get_i64_or_zero(row, "tab_hidden_count")),
                Value::from(get_i64_or_zero(row, "snapshot_count")),
                Value::String(get_str(row, "submitted_at").to_string()),
            ]
        })
        .collect()
}

fn build_question_rows(payload: &Value) -> Vec<Vec<Value>> {
    let Some(questions) = payload.get("questions").and_then(Value::as_array) else {
        return Vec::new();
    };
    questions
        .iter()
        .map(|row| {
            let type_cell = row
                .get("type_label")
                .filter(|v| !v.is_null() && v.as_str() != Some(""))
                .cloned()
                .or_else(|| row.get("type").cloned())
                .unwrap_or(Value::Null);
            vec![
                row.get("order_no").cloned().unwrap_or(Value::Null),
                type_cell,
                row.get("score").cloned().unwrap_or(Value::Null),
                Value::String(format_number(row.get("avg_score"))),
                Value::String(format_percent(row.get("correct_rate"))),
                Value::String(format_number(row.get("discrimination"))),
                row.get("answered_count").cloned().unwrap_or(Value::Null),
            ]
        })
        .collect()
}

fn build_knowledge_rows(payload: &Value) -> Vec<Vec<Value>> {
    let Some(items) = payload.get("knowledge").and_then(Value::as_array) else {
        return Vec::new();
    };
    items
        .iter()
        .map(|row| {
            vec![
                row.get("tag").cloned().unwrap_or(Value::Null),
                row.get("question_count").cloned().unwrap_or(Value::Null),
                row.get("answered_count").cloned().unwrap_or(Value::Null),
                row.get("max_score").cloned().unwrap_or(Value::Null),
                row.get("earned").cloned().unwrap_or(Value::Null),
                Value::String(format_percent(row.get("mastery"))),
            ]
        })
        .collect()
}

fn build_behavior_rows(payload: &Value, site_url: &str) -> Vec<Vec<Value>> {
    let base = site_url.trim_end_matches('/');
    let Some(students) = payload.get("students").and_then(Value::as_array) else {
        return Vec::new();
    };
    students
        .iter()
        .map(|row| {
            let links = row
                .get("snapshot_ids")
                .and_then(Value::as_array)
                .map(|ids| {
                    ids.iter()
                        .map(|id| {
                            format!(
                                "{base}/api/exam/proctor/snapshots/{}/file",
                                format_number(Some(id))
                            )
                        })
                        .collect::<Vec<_>>()
                        .join("\n")
                })
                .unwrap_or_default();
            vec![
                Value::String(get_str(row, "student_no").to_string()),
                Value::String(get_str(row, "name").to_string()),
                Value::from(get_i64_or_zero(row, "tab_hidden_count")),
                Value::String(links),
                Value::String(get_str(row, "ip").to_string()),
                Value::String(get_str(row, "browser").to_string()),
                Value::String(get_str(row, "os").to_string()),
                Value::from(get_i64_or_zero(row, "window_blur_count")),
                Value::from(get_i64_or_zero(row, "anomaly_count")),
                Value::String(get_str(row, "fingerprint").to_string()),
            ]
        })
        .collect()
}

fn write_cell_value(
    sheet: &mut Worksheet,
    row: u32,
    col: u16,
    value: &Value,
    format: Option<&Format>,
    neutralize: bool,
) -> Result<(), String> {
    let res = match value {
        Value::Null => return Ok(()),
        Value::Bool(b) => match format {
            Some(fmt) => sheet.write_boolean_with_format(row, col, *b, fmt),
            None => sheet.write_boolean(row, col, *b),
        },
        Value::Number(n) => {
            let f = n.as_f64().unwrap_or(0.0);
            match format {
                Some(fmt) => sheet.write_number_with_format(row, col, f, fmt),
                None => sheet.write_number(row, col, f),
            }
        }
        Value::String(s) => {
            let text = if neutralize {
                neutralize_cell_str(s)
            } else {
                s.clone()
            };
            match format {
                Some(fmt) => sheet.write_string_with_format(row, col, &text, fmt),
                None => sheet.write_string(row, col, &text),
            }
        }
        other => {
            let raw = other.to_string();
            let text = if neutralize {
                neutralize_cell_str(&raw)
            } else {
                raw
            };
            match format {
                Some(fmt) => sheet.write_string_with_format(row, col, &text, fmt),
                None => sheet.write_string(row, col, &text),
            }
        }
    };
    res.map(|_| ()).map_err(|e| e.to_string())
}

fn write_sheet(
    sheet: &mut Worksheet,
    headers: &[&str],
    rows: &[Vec<Value>],
    widths: Option<&[f64]>,
    header_fmt: &Format,
    wrap_fmt: &Format,
) -> Result<(), String> {
    let link_col = headers.iter().position(|&h| h == "抓拍图片链接");
    for (col_idx, &h) in headers.iter().enumerate() {
        sheet
            .write_string_with_format(0, col_idx as u16, h, header_fmt)
            .map_err(|e| e.to_string())?;
        let w = widths
            .and_then(|arr| arr.get(col_idx).copied())
            .unwrap_or_else(|| ((h.chars().count() * 2 + 6) as f64).clamp(10.0, 28.0));
        sheet
            .set_column_width(col_idx as u16, w)
            .map_err(|e| e.to_string())?;
    }

    for (r_idx, row) in rows.iter().enumerate() {
        let excel_row = (r_idx + 1) as u32;
        for (c_idx, val) in row.iter().enumerate() {
            let fmt = if link_col == Some(c_idx) {
                Some(wrap_fmt)
            } else {
                None
            };
            write_cell_value(sheet, excel_row, c_idx as u16, val, fmt, true)?;
        }
    }

    sheet.set_freeze_panes(1, 0).map_err(|e| e.to_string())?;
    if !rows.is_empty() && !headers.is_empty() {
        sheet
            .autofilter(0, 0, rows.len() as u32, (headers.len() - 1) as u16)
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

pub(crate) fn export_exam_csv_core(payload_json: &str) -> Result<Vec<u8>, String> {
    let payload: Value =
        serde_json::from_str(payload_json).map_err(|e| format!("invalid payload_json: {e}"))?;
    let mut out = Vec::from(UTF8_BOM);
    {
        let mut writer = csv::WriterBuilder::new()
            .terminator(csv::Terminator::CRLF)
            .from_writer(&mut out);
        writer
            .write_record(SCORE_HEADERS)
            .map_err(|e| e.to_string())?;
        for row in build_score_rows(&payload) {
            let fields: Vec<String> = row.iter().map(csv_cell).collect();
            writer.write_record(fields).map_err(|e| e.to_string())?;
        }
        writer.flush().map_err(|e| e.to_string())?;
    }
    Ok(out)
}

pub(crate) fn export_exam_xlsx_core(payload_json: &str, site_url: &str) -> Result<Vec<u8>, String> {
    let payload: Value =
        serde_json::from_str(payload_json).map_err(|e| format!("invalid payload_json: {e}"))?;
    let summary = payload.get("summary").unwrap_or(&Value::Null);
    let exam = payload.get("exam").unwrap_or(&Value::Null);

    let header_fmt = Format::new()
        .set_bold()
        .set_background_color(Color::RGB(0xE8EEF9))
        .set_align(FormatAlign::VerticalCenter);
    let bold_fmt = Format::new().set_bold();
    let wrap_fmt = Format::new().set_text_wrap().set_align(FormatAlign::Top);

    let mut workbook = Workbook::new();

    // Sheet 1: 总成绩 + 底部统计摘要
    let score_data = build_score_rows(&payload);
    {
        let sheet = workbook.add_worksheet();
        sheet.set_name("总成绩").map_err(|e| e.to_string())?;
        write_sheet(
            sheet,
            SCORE_HEADERS,
            &score_data,
            None,
            &header_fmt,
            &wrap_fmt,
        )?;

        let data_last_row = score_data.len() as u32;
        let start_row = data_last_row + 2;
        sheet
            .write_string_with_format(start_row, 0, "统计摘要", &bold_fmt)
            .map_err(|e| e.to_string())?;

        let mut lines: Vec<(&str, Value)> = vec![
            ("考试", Value::String(get_str(exam, "title").to_string())),
            (
                "应考人数",
                Value::from(get_i64_or_zero(summary, "participant_count")),
            ),
            (
                "已交卷",
                Value::from(get_i64_or_zero(summary, "submitted_count")),
            ),
            (
                "参考率",
                Value::String(format_percent(summary.get("participation_rate"))),
            ),
            (
                "平均分",
                Value::String(format_number(summary.get("avg_score"))),
            ),
            (
                "中位数",
                Value::String(format_number(summary.get("median_score"))),
            ),
            (
                "标准差",
                Value::String(format_number(summary.get("std_score"))),
            ),
            (
                "最高分",
                Value::String(format_number(summary.get("highest_score"))),
            ),
            (
                "最低分",
                Value::String(format_number(summary.get("lowest_score"))),
            ),
            (
                "及格线",
                Value::String(format_number(summary.get("pass_score"))),
            ),
            (
                "及格率",
                Value::String(format_percent(summary.get("pass_rate"))),
            ),
        ];
        let pending = get_i64_or_zero(summary, "pending_review_count");
        if pending > 0 {
            lines.push(("待评判答卷", Value::from(pending)));
        }

        for (offset, (label, val)) in lines.iter().enumerate() {
            let r = start_row + 1 + offset as u32;
            sheet
                .write_string(r, 0, *label)
                .map_err(|e| e.to_string())?;
            write_cell_value(sheet, r, 1, val, None, true)?;
        }

        // 筛选范围必须排除摘要块
        sheet
            .autofilter(0, 0, data_last_row, (SCORE_HEADERS.len() - 1) as u16)
            .map_err(|e| e.to_string())?;
    }

    // Sheet 2: 题目分析
    let question_data = build_question_rows(&payload);
    {
        let sheet = workbook.add_worksheet();
        sheet.set_name("题目分析").map_err(|e| e.to_string())?;
        write_sheet(
            sheet,
            QUESTION_HEADERS,
            &question_data,
            None,
            &header_fmt,
            &wrap_fmt,
        )?;
    }

    // Sheet 3: 知识点分析
    let knowledge_data = build_knowledge_rows(&payload);
    {
        let sheet = workbook.add_worksheet();
        sheet.set_name("知识点分析").map_err(|e| e.to_string())?;
        write_sheet(
            sheet,
            KNOWLEDGE_HEADERS,
            &knowledge_data,
            None,
            &header_fmt,
            &wrap_fmt,
        )?;
    }

    // Sheet 4: 行为异常
    let behavior_data = build_behavior_rows(&payload, site_url);
    {
        let sheet = workbook.add_worksheet();
        sheet.set_name("行为异常").map_err(|e| e.to_string())?;
        write_sheet(
            sheet,
            BEHAVIOR_HEADERS,
            &behavior_data,
            Some(BEHAVIOR_WIDTHS),
            &header_fmt,
            &wrap_fmt,
        )?;
    }

    workbook.save_to_buffer().map_err(|e| e.to_string())
}

pub(crate) fn export_simple_xlsx_core(
    sheet_name: &str,
    rows_json: &str,
) -> Result<Vec<u8>, String> {
    let rows: Vec<Vec<Value>> =
        serde_json::from_str(rows_json).map_err(|e| format!("invalid rows_json: {e}"))?;
    let mut workbook = Workbook::new();
    let sheet = workbook.add_worksheet();
    sheet.set_name(sheet_name).map_err(|e| e.to_string())?;
    for (r_idx, row) in rows.iter().enumerate() {
        for (c_idx, val) in row.iter().enumerate() {
            write_cell_value(sheet, r_idx as u32, c_idx as u16, val, None, false)?;
        }
    }
    workbook.save_to_buffer().map_err(|e| e.to_string())
}

#[pyfunction]
pub fn export_exam_csv(py: Python<'_>, payload_json: &str) -> PyResult<Vec<u8>> {
    let owned = payload_json.to_string();
    py.detach(|| export_exam_csv_core(&owned))
        .map_err(PyValueError::new_err)
}

#[pyfunction]
pub fn export_exam_xlsx(py: Python<'_>, payload_json: &str, site_url: &str) -> PyResult<Vec<u8>> {
    let owned = payload_json.to_string();
    let url = site_url.to_string();
    py.detach(|| export_exam_xlsx_core(&owned, &url))
        .map_err(PyValueError::new_err)
}

#[pyfunction]
pub fn export_simple_xlsx(py: Python<'_>, sheet_name: &str, rows_json: &str) -> PyResult<Vec<u8>> {
    let name = sheet_name.to_string();
    let rows = rows_json.to_string();
    py.detach(|| export_simple_xlsx_core(&name, &rows))
        .map_err(PyValueError::new_err)
}
