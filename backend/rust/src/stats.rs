use std::str::FromStr;

use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use rust_decimal::{Decimal, MathematicalOps, RoundingStrategy};

pub(crate) type ScoreSummaryTuple = (
    usize,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Vec<usize>,
);

fn round2(val: Decimal) -> Decimal {
    val.round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero)
}

fn fmt2(val: Decimal) -> String {
    format!("{:.2}", round2(val))
}

pub(crate) fn neutralize_formula_core(value: &str) -> String {
    let trimmed = value.trim_start();
    if trimmed.starts_with(['=', '+', '-', '@']) || value.starts_with(['\t', '\r']) {
        format!("'{value}")
    } else {
        value.to_string()
    }
}

pub(crate) fn compute_score_summary_core(
    scores: &[String],
    max_score: &str,
    pass_score: &str,
) -> Result<ScoreSummaryTuple, String> {
    let max_d = Decimal::from_str(max_score.trim())
        .map_err(|e| format!("invalid max_score '{max_score}': {e}"))?;
    let pass_d = Decimal::from_str(pass_score.trim())
        .map_err(|e| format!("invalid pass_score '{pass_score}': {e}"))?;

    let mut parsed: Vec<Decimal> = Vec::with_capacity(scores.len());
    for raw in scores {
        let val =
            Decimal::from_str(raw.trim()).map_err(|e| format!("invalid score '{raw}': {e}"))?;
        parsed.push(val);
    }

    let mut buckets = vec![0usize; 5];
    let hundred = Decimal::from(100);
    let b60 = Decimal::from(60);
    let b70 = Decimal::from(70);
    let b80 = Decimal::from(80);
    let b90 = Decimal::from(90);

    let mut passed_count = 0usize;
    let mut sum = Decimal::ZERO;
    for &s in &parsed {
        if s >= pass_d {
            passed_count += 1;
        }
        sum += s;

        let bucket_idx = if max_d <= Decimal::ZERO {
            0
        } else {
            let pct = s / max_d * hundred;
            if pct >= b90 {
                4
            } else if pct >= b80 {
                3
            } else if pct >= b70 {
                2
            } else if pct >= b60 {
                1
            } else {
                0
            }
        };
        buckets[bucket_idx] += 1;
    }

    if parsed.is_empty() {
        return Ok((0, None, None, None, None, None, buckets));
    }

    let n = Decimal::from(parsed.len());
    let avg_exact = sum / n;
    let avg_rounded = round2(avg_exact);
    let avg_str = fmt2(avg_exact);

    let mut sorted = parsed.clone();
    sorted.sort();
    let mid = sorted.len() / 2;
    let median_val = if sorted.len() % 2 == 1 {
        sorted[mid]
    } else {
        (sorted[mid - 1] + sorted[mid]) / Decimal::from(2)
    };
    let median_str = fmt2(median_val);

    let highest_str = fmt2(*sorted.last().expect("non-empty"));
    let lowest_str = fmt2(*sorted.first().expect("non-empty"));

    let std_str = if parsed.len() < 2 {
        None
    } else {
        let mut sq_sum = Decimal::ZERO;
        for &s in &parsed {
            let diff = s - avg_rounded;
            sq_sum += diff * diff;
        }
        let variance = sq_sum / n;
        let std_val = variance
            .sqrt()
            .ok_or_else(|| "variance sqrt overflow".to_string())?;
        Some(fmt2(std_val))
    };

    Ok((
        passed_count,
        Some(avg_str),
        Some(median_str),
        std_str,
        Some(highest_str),
        Some(lowest_str),
        buckets,
    ))
}

#[pyfunction]
pub fn neutralize_formula(value: &str) -> String {
    neutralize_formula_core(value)
}

#[pyfunction]
pub fn compute_score_summary(
    scores: Vec<String>,
    max_score: String,
    pass_score: String,
) -> PyResult<ScoreSummaryTuple> {
    compute_score_summary_core(&scores, &max_score, &pass_score).map_err(PyValueError::new_err)
}
