use std::collections::BTreeSet;
use std::str::FromStr;

use pyo3::prelude::*;
use rust_decimal::Decimal;

const QUESTION_SINGLE: i32 = 1;
const QUESTION_MULTIPLE: i32 = 2;
const QUESTION_JUDGE: i32 = 3;
const QUESTION_BLANK: i32 = 4;
const QUESTION_CODE: i32 = 5;
const QUESTION_ESSAY: i32 = 6;

const TRUE_TOKENS: &[&str] = &["对", "正确", "是", "true", "t", "yes", "y", "1", "√"];
const FALSE_TOKENS: &[&str] = &["错", "错误", "否", "false", "f", "no", "n", "0", "×", "x"];

/// `(auto_scored, correct, score_str, needs_manual_review)`
pub(crate) type JudgeTuple = (bool, Option<bool>, String, bool);

fn normalize_single(value: &str) -> String {
    if let Some(ch) = value.to_uppercase().chars().find(char::is_ascii_alphabetic) {
        return ch.to_string();
    }
    value.trim().to_string()
}

fn normalize_multiple(value: &str) -> String {
    let letters: BTreeSet<char> = value
        .to_uppercase()
        .chars()
        .filter(char::is_ascii_alphabetic)
        .collect();
    letters.into_iter().collect()
}

pub(crate) fn normalize_judge_answer_core(value: &str) -> String {
    let token = value.trim().to_lowercase();
    if TRUE_TOKENS.contains(&token.as_str()) {
        "对".to_string()
    } else if FALSE_TOKENS.contains(&token.as_str()) {
        "错".to_string()
    } else {
        token
    }
}

fn normalize_text(value: &str) -> String {
    value
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

fn normalize(question_type: i32, value: &str) -> String {
    match question_type {
        QUESTION_SINGLE => normalize_single(value),
        QUESTION_MULTIPLE => normalize_multiple(value),
        QUESTION_JUDGE => normalize_judge_answer_core(value),
        _ => normalize_text(value),
    }
}

pub(crate) fn judge_answer_core(
    question_type: i32,
    reference_answer: Option<&str>,
    score: Option<&str>,
    user_answer: Option<&str>,
) -> JudgeTuple {
    let full_score = score
        .and_then(|s| Decimal::from_str(s.trim()).ok())
        .unwrap_or(Decimal::ZERO);

    let submitted = user_answer.unwrap_or("").trim();
    if submitted.is_empty() {
        return (true, Some(false), "0".to_string(), false);
    }

    if question_type == QUESTION_ESSAY
        || !matches!(
            question_type,
            QUESTION_SINGLE | QUESTION_MULTIPLE | QUESTION_JUDGE | QUESTION_BLANK | QUESTION_CODE
        )
    {
        return (false, None, "0".to_string(), true);
    }

    let matched = normalize(question_type, submitted)
        == normalize(question_type, reference_answer.unwrap_or(""));

    if matches!(
        question_type,
        QUESTION_SINGLE | QUESTION_MULTIPLE | QUESTION_JUDGE
    ) {
        let earned = if matched {
            full_score.to_string()
        } else {
            "0".to_string()
        };
        return (true, Some(matched), earned, false);
    }

    // 填空 / 代码：一致给满分，不一致转人工（允许部分给分）
    if matched {
        (true, Some(true), full_score.to_string(), false)
    } else {
        (false, None, "0".to_string(), true)
    }
}

#[pyfunction]
pub fn normalize_judge_answer(value: &str) -> String {
    normalize_judge_answer_core(value)
}

#[pyfunction]
#[pyo3(signature = (question_type, reference_answer=None, score=None, user_answer=None))]
pub fn judge_answer(
    question_type: i32,
    reference_answer: Option<&str>,
    score: Option<&str>,
    user_answer: Option<&str>,
) -> JudgeTuple {
    judge_answer_core(question_type, reference_answer, score, user_answer)
}
