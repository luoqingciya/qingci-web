use std::collections::{BTreeMap, HashMap};
use std::str::FromStr;

use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use rust_decimal::prelude::ToPrimitive;
use rust_decimal::{Decimal, MathematicalOps, RoundingStrategy};
use serde::{Deserialize, Serialize};

const SCORE_BANDS: &[(&str, f64, f64)] = &[
    ("＜60%", 0.0, 60.0),
    ("60–69%", 60.0, 70.0),
    ("70–79%", 70.0, 80.0),
    ("80–89%", 80.0, 90.0),
    ("≥90%", 90.0, 100.0),
];

pub(crate) type ScoreSummaryTuple = (
    usize,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Vec<usize>,
);

#[derive(Debug, Deserialize)]
struct QuestionInput {
    id: i64,
    order_no: i64,
    #[serde(rename = "type")]
    q_type: i32,
    score: String,
    #[serde(default)]
    knowledge_tags: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct AnswerInput {
    question_id: i64,
    score: String,
    answered: bool,
    time_spent_sec: Option<i64>,
}

#[derive(Debug, Deserialize)]
struct SubmissionInput {
    submission_id: i64,
    participant_id: i64,
    student_no: String,
    name: String,
    status: i32,
    total_score: String,
    submitted_at: Option<String>,
    #[serde(default)]
    answers: Vec<AnswerInput>,
}

#[derive(Debug, Serialize)]
struct BandOut {
    label: &'static str,
    low: f64,
    high: f64,
    count: usize,
}

#[derive(Debug, Serialize)]
struct SummaryOut {
    participant_count: usize,
    submitted_count: usize,
    pending_review_count: usize,
    participation_rate: Option<f64>,
    max_score: f64,
    pass_score: f64,
    pass_rate: Option<f64>,
    passed_count: usize,
    avg_score: Option<f64>,
    median_score: Option<f64>,
    std_score: Option<f64>,
    highest_score: Option<f64>,
    lowest_score: Option<f64>,
    score_distribution: Vec<BandOut>,
}

#[derive(Debug, Serialize)]
struct QuestionStatOut {
    question_id: i64,
    order_no: i64,
    #[serde(rename = "type")]
    q_type: i32,
    type_label: &'static str,
    score: f64,
    knowledge_tags: Vec<String>,
    answered_count: usize,
    correct_count: usize,
    correct_rate: Option<f64>,
    avg_score: Option<f64>,
    avg_score_rate: Option<f64>,
    discrimination: Option<f64>,
}

#[derive(Debug, Serialize)]
struct KnowledgeOut {
    tag: String,
    question_count: usize,
    answered_count: usize,
    max_score: f64,
    earned: f64,
    mastery: Option<f64>,
}

#[derive(Debug, Serialize)]
struct ExamStatisticsOut {
    summary: SummaryOut,
    questions: Vec<QuestionStatOut>,
    knowledge: Vec<KnowledgeOut>,
}

#[derive(Debug, Serialize)]
struct RankingOut {
    rank: usize,
    percentile: Option<f64>,
    total_students: usize,
}

#[derive(Debug, Serialize)]
struct StudentAnswerOut {
    question_id: i64,
    order_no: i64,
    #[serde(rename = "type")]
    q_type: i32,
    score: f64,
    knowledge_tags: Vec<String>,
    answered: bool,
    earned: f64,
    time_spent_sec: Option<i64>,
}

#[derive(Debug, Serialize)]
struct StudentKnowledgeOut {
    tag: String,
    max_score: f64,
    earned: f64,
    mastery: Option<f64>,
}

#[derive(Debug, Serialize)]
struct StudentDistributionOut {
    segment: &'static str,
    count: usize,
    mine: bool,
}

#[derive(Debug, Serialize)]
struct StudentReportOut {
    submission_id: i64,
    participant_id: i64,
    student_no: String,
    name: String,
    status: i32,
    total_score: f64,
    max_score: f64,
    rank: usize,
    total_students: usize,
    percentile: Option<f64>,
    submitted_at: Option<String>,
    answers: Vec<StudentAnswerOut>,
    knowledge: Vec<StudentKnowledgeOut>,
    time_spent_sec: i64,
    distribution: Vec<StudentDistributionOut>,
}

struct ParsedQuestion {
    id: i64,
    order_no: i64,
    q_type: i32,
    score: Decimal,
    knowledge_tags: Vec<String>,
}

struct ParsedAnswer {
    question_id: i64,
    score: Decimal,
    answered: bool,
    time_spent_sec: Option<i64>,
}

struct ParsedSubmission {
    submission_id: i64,
    participant_id: i64,
    student_no: String,
    name: String,
    status: i32,
    total_score: Decimal,
    submitted_at: Option<String>,
    answers: Vec<ParsedAnswer>,
}

fn parse_dec(raw: &str, label: &str) -> Result<Decimal, String> {
    Decimal::from_str(raw.trim()).map_err(|e| format!("invalid {label} '{raw}': {e}"))
}

fn round2(val: Decimal) -> Decimal {
    val.round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero)
}

fn fmt2(val: Decimal) -> String {
    format!("{:.2}", round2(val))
}

fn dec_to_f64(val: Decimal) -> f64 {
    val.to_f64().unwrap_or(0.0)
}

fn opt_float(val: Option<Decimal>) -> Option<f64> {
    val.map(|v| dec_to_f64(round2(v)))
}

fn question_type_label(q_type: i32) -> &'static str {
    match q_type {
        1 => "单选",
        2 => "多选",
        3 => "判断",
        4 => "填空",
        5 => "代码",
        6 => "简答",
        _ => "未知",
    }
}

fn band_index(score: Decimal, max_score: Decimal) -> usize {
    if max_score <= Decimal::ZERO {
        return 0;
    }
    let pct = score / max_score * Decimal::from(100);
    if pct >= Decimal::from(90) {
        4
    } else if pct >= Decimal::from(80) {
        3
    } else if pct >= Decimal::from(70) {
        2
    } else if pct >= Decimal::from(60) {
        1
    } else {
        0
    }
}

fn mean_dec(values: &[Decimal]) -> Option<Decimal> {
    if values.is_empty() {
        return None;
    }
    let sum = values.iter().copied().fold(Decimal::ZERO, |a, b| a + b);
    Some(round2(sum / Decimal::from(values.len())))
}

fn median_dec(values: &[Decimal]) -> Option<Decimal> {
    if values.is_empty() {
        return None;
    }
    let mut sorted = values.to_vec();
    sorted.sort();
    let mid = sorted.len() / 2;
    let val = if sorted.len() % 2 == 1 {
        sorted[mid]
    } else {
        (sorted[mid - 1] + sorted[mid]) / Decimal::from(2)
    };
    Some(round2(val))
}

fn population_std_dec(values: &[Decimal]) -> Result<Option<Decimal>, String> {
    if values.len() < 2 {
        return Ok(None);
    }
    let avg = match mean_dec(values) {
        Some(v) => v,
        None => return Ok(None),
    };
    let sq_sum = values
        .iter()
        .copied()
        .map(|v| {
            let d = v - avg;
            d * d
        })
        .fold(Decimal::ZERO, |a, b| a + b);
    let variance = sq_sum / Decimal::from(values.len());
    let std = variance
        .sqrt()
        .ok_or_else(|| "variance sqrt overflow".to_string())?;
    Ok(Some(round2(std)))
}

fn rate_dec(numerator: Decimal, denominator: Decimal) -> Option<Decimal> {
    if denominator == Decimal::ZERO {
        return None;
    }
    Some(round2(numerator / denominator * Decimal::from(100)))
}

fn resolve_pass_score_dec(exam_pass_score: Option<Decimal>, max_score: Decimal) -> Decimal {
    if let Some(explicit) = exam_pass_score {
        return round2(explicit);
    }
    if max_score <= Decimal::ZERO {
        return Decimal::ZERO;
    }
    round2(max_score * Decimal::new(6, 1))
}

fn discrimination_group_size_core(count: usize, ratio: Decimal) -> usize {
    if count < 2 {
        return 0;
    }
    let raw = (Decimal::from(count) * ratio).ceil();
    let mut size = raw.to_usize().unwrap_or(0).max(1);
    if size * 2 > count {
        size = count / 2;
    }
    size
}

fn score_buckets(scores: &[Decimal], max_score: Decimal) -> Vec<usize> {
    let mut buckets = vec![0usize; SCORE_BANDS.len()];
    for &s in scores {
        buckets[band_index(s, max_score)] += 1;
    }
    buckets
}

fn build_bands(buckets: &[usize]) -> Vec<BandOut> {
    SCORE_BANDS
        .iter()
        .enumerate()
        .map(|(i, &(label, low, high))| BandOut {
            label,
            low,
            high,
            count: buckets[i],
        })
        .collect()
}

fn parse_questions(questions_json: &str) -> Result<Vec<ParsedQuestion>, String> {
    let raw: Vec<QuestionInput> =
        serde_json::from_str(questions_json).map_err(|e| format!("invalid questions_json: {e}"))?;
    raw.into_iter()
        .map(|q| {
            Ok(ParsedQuestion {
                id: q.id,
                order_no: q.order_no,
                q_type: q.q_type,
                score: parse_dec(&q.score, "question score")?,
                knowledge_tags: q.knowledge_tags,
            })
        })
        .collect()
}

fn parse_submissions(submissions_json: &str) -> Result<Vec<ParsedSubmission>, String> {
    let raw: Vec<SubmissionInput> = serde_json::from_str(submissions_json)
        .map_err(|e| format!("invalid submissions_json: {e}"))?;
    raw.into_iter()
        .map(|s| {
            let answers = s
                .answers
                .into_iter()
                .map(|a| {
                    Ok(ParsedAnswer {
                        question_id: a.question_id,
                        score: parse_dec(&a.score, "answer score")?,
                        answered: a.answered,
                        time_spent_sec: a.time_spent_sec,
                    })
                })
                .collect::<Result<Vec<_>, String>>()?;
            Ok(ParsedSubmission {
                submission_id: s.submission_id,
                participant_id: s.participant_id,
                student_no: s.student_no,
                name: s.name,
                status: s.status,
                total_score: parse_dec(&s.total_score, "total_score")?,
                submitted_at: s.submitted_at,
                answers,
            })
        })
        .collect()
}

fn build_answer_maps(
    submissions: &[ParsedSubmission],
) -> HashMap<i64, HashMap<i64, &ParsedAnswer>> {
    submissions
        .iter()
        .map(|sub| {
            let map = sub.answers.iter().map(|a| (a.question_id, a)).collect();
            (sub.submission_id, map)
        })
        .collect()
}

fn compute_question_stats(
    questions: &[ParsedQuestion],
    submissions: &[ParsedSubmission],
    answer_maps: &HashMap<i64, HashMap<i64, &ParsedAnswer>>,
) -> Vec<QuestionStatOut> {
    let total = submissions.len();
    let total_dec = Decimal::from(total);
    let mut order: Vec<usize> = (0..total).collect();
    order.sort_by(|&a, &b| {
        submissions[b]
            .total_score
            .cmp(&submissions[a].total_score)
            .then_with(|| {
                submissions[b]
                    .submission_id
                    .cmp(&submissions[a].submission_id)
            })
    });

    let group_size = discrimination_group_size_core(total, Decimal::new(27, 2));
    let high_group = &order[..group_size];
    let low_group = if group_size > 0 {
        &order[total - group_size..]
    } else {
        &[]
    };

    let group_rate = |indices: &[usize], question_id: i64, full: Decimal| -> Decimal {
        let earned = indices
            .iter()
            .filter_map(|&idx| {
                answer_maps
                    .get(&submissions[idx].submission_id)
                    .and_then(|m| m.get(&question_id))
                    .map(|a| a.score)
            })
            .fold(Decimal::ZERO, |a, b| a + b);
        earned / (full * Decimal::from(indices.len()))
    };

    questions
        .iter()
        .map(|q| {
            let full = q.score;
            let mut answered = 0usize;
            let mut correct = 0usize;
            let mut earned = Decimal::ZERO;

            for sub in submissions {
                if let Some(ans) = answer_maps
                    .get(&sub.submission_id)
                    .and_then(|m| m.get(&q.id))
                {
                    if ans.answered {
                        answered += 1;
                    }
                    if full > Decimal::ZERO && ans.score >= full {
                        correct += 1;
                    }
                    earned += ans.score;
                }
            }

            let discrimination =
                if !high_group.is_empty() && !low_group.is_empty() && full > Decimal::ZERO {
                    let diff =
                        group_rate(high_group, q.id, full) - group_rate(low_group, q.id, full);
                    Some(dec_to_f64(round2(diff * Decimal::from(100))))
                } else {
                    None
                };

            let avg_score = if total > 0 {
                opt_float(Some(earned / total_dec))
            } else {
                None
            };
            let avg_score_rate = if total > 0 {
                opt_float(rate_dec(earned, full * total_dec))
            } else {
                None
            };

            QuestionStatOut {
                question_id: q.id,
                order_no: q.order_no,
                q_type: q.q_type,
                type_label: question_type_label(q.q_type),
                score: dec_to_f64(full),
                knowledge_tags: q.knowledge_tags.clone(),
                answered_count: answered,
                correct_count: correct,
                correct_rate: opt_float(rate_dec(Decimal::from(correct), total_dec)),
                avg_score,
                avg_score_rate,
                discrimination,
            }
        })
        .collect()
}

fn compute_knowledge_mastery(
    questions: &[ParsedQuestion],
    submissions: &[ParsedSubmission],
    answer_maps: &HashMap<i64, HashMap<i64, &ParsedAnswer>>,
) -> Vec<KnowledgeOut> {
    let total = Decimal::from(submissions.len());
    struct Bucket {
        tag: String,
        question_count: usize,
        answered_count: usize,
        max_score: Decimal,
        earned: Decimal,
    }
    let mut index_map: HashMap<String, usize> = HashMap::new();
    let mut buckets: Vec<Bucket> = Vec::new();

    for q in questions {
        let mut earned = Decimal::ZERO;
        let mut answered = 0usize;
        for sub in submissions {
            if let Some(ans) = answer_maps
                .get(&sub.submission_id)
                .and_then(|m| m.get(&q.id))
            {
                earned += ans.score;
                if ans.answered {
                    answered += 1;
                }
            }
        }
        for tag in &q.knowledge_tags {
            let idx = if let Some(&existing) = index_map.get(tag) {
                existing
            } else {
                let next = buckets.len();
                index_map.insert(tag.clone(), next);
                buckets.push(Bucket {
                    tag: tag.clone(),
                    question_count: 0,
                    answered_count: 0,
                    max_score: Decimal::ZERO,
                    earned: Decimal::ZERO,
                });
                next
            };
            buckets[idx].question_count += 1;
            buckets[idx].max_score += q.score * total;
            buckets[idx].earned += earned;
            buckets[idx].answered_count += answered;
        }
    }

    let mut rows: Vec<KnowledgeOut> = buckets
        .into_iter()
        .map(|b| {
            let mastery = opt_float(rate_dec(b.earned, b.max_score));
            KnowledgeOut {
                tag: b.tag,
                question_count: b.question_count,
                answered_count: b.answered_count,
                max_score: dec_to_f64(b.max_score),
                earned: dec_to_f64(b.earned),
                mastery,
            }
        })
        .collect();
    rows.sort_by(|a, b| {
        a.mastery.is_none().cmp(&b.mastery.is_none()).then_with(|| {
            a.mastery
                .unwrap_or(0.0)
                .total_cmp(&b.mastery.unwrap_or(0.0))
        })
    });
    rows
}

fn compute_rankings(submissions: &[ParsedSubmission]) -> BTreeMap<i64, RankingOut> {
    let total = submissions.len();
    if total == 0 {
        return BTreeMap::new();
    }

    let mut counts: BTreeMap<Decimal, usize> = BTreeMap::new();
    for sub in submissions {
        *counts.entry(sub.total_score).or_insert(0) += 1;
    }

    let mut rank_of: HashMap<Decimal, usize> = HashMap::new();
    let mut below_of: HashMap<Decimal, usize> = HashMap::new();
    let mut seen = 0usize;
    for (&score, &cnt) in counts.iter().rev() {
        rank_of.insert(score, seen + 1);
        below_of.insert(score, total - seen - cnt);
        seen += cnt;
    }

    let total_dec = Decimal::from(total);
    submissions
        .iter()
        .map(|sub| {
            let rank = rank_of[&sub.total_score];
            let percentile = if total >= 2 {
                opt_float(rate_dec(
                    Decimal::from(below_of[&sub.total_score]),
                    total_dec,
                ))
            } else {
                None
            };
            (
                sub.submission_id,
                RankingOut {
                    rank,
                    percentile,
                    total_students: total,
                },
            )
        })
        .collect()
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
    let max_d = parse_dec(max_score, "max_score")?;
    let pass_d = parse_dec(pass_score, "pass_score")?;

    let mut parsed: Vec<Decimal> = Vec::with_capacity(scores.len());
    for raw in scores {
        parsed.push(parse_dec(raw, "score")?);
    }

    let buckets = score_buckets(&parsed, max_d);
    let passed_count = parsed.iter().filter(|&&s| s >= pass_d).count();

    if parsed.is_empty() {
        return Ok((0, None, None, None, None, None, buckets));
    }

    let avg_str = mean_dec(&parsed).map(fmt2);
    let median_str = median_dec(&parsed).map(fmt2);
    let std_str = population_std_dec(&parsed)?.map(fmt2);
    let highest_str = parsed.iter().max().map(|&v| fmt2(v));
    let lowest_str = parsed.iter().min().map(|&v| fmt2(v));

    Ok((
        passed_count,
        avg_str,
        median_str,
        std_str,
        highest_str,
        lowest_str,
        buckets,
    ))
}

pub(crate) fn build_exam_statistics_core(
    questions_json: &str,
    submissions_json: &str,
    participant_count: usize,
    exam_pass_score: Option<&str>,
) -> Result<String, String> {
    let questions = parse_questions(questions_json)?;
    let submissions = parse_submissions(submissions_json)?;
    let explicit_pass = match exam_pass_score {
        Some(raw) => Some(parse_dec(raw, "exam_pass_score")?),
        None => None,
    };

    let max_score = questions.iter().fold(Decimal::ZERO, |acc, q| acc + q.score);
    let scores: Vec<Decimal> = submissions.iter().map(|s| s.total_score).collect();
    let pass_score = resolve_pass_score_dec(explicit_pass, max_score);

    let submitted = submissions.len();
    let pending_review = submissions.iter().filter(|s| s.status == 1).count();
    let passed = scores.iter().filter(|&&s| s >= pass_score).count();
    let buckets = score_buckets(&scores, max_score);

    let summary = SummaryOut {
        participant_count,
        submitted_count: submitted,
        pending_review_count: pending_review,
        participation_rate: opt_float(rate_dec(
            Decimal::from(submitted),
            Decimal::from(participant_count),
        )),
        max_score: dec_to_f64(max_score),
        pass_score: dec_to_f64(pass_score),
        pass_rate: opt_float(rate_dec(Decimal::from(passed), Decimal::from(submitted))),
        passed_count: passed,
        avg_score: opt_float(mean_dec(&scores)),
        median_score: opt_float(median_dec(&scores)),
        std_score: opt_float(population_std_dec(&scores)?),
        highest_score: opt_float(scores.iter().max().copied()),
        lowest_score: opt_float(scores.iter().min().copied()),
        score_distribution: build_bands(&buckets),
    };

    let answer_maps = build_answer_maps(&submissions);
    let payload = ExamStatisticsOut {
        summary,
        questions: compute_question_stats(&questions, &submissions, &answer_maps),
        knowledge: compute_knowledge_mastery(&questions, &submissions, &answer_maps),
    };

    serde_json::to_string(&payload).map_err(|e| format!("serialize exam stats failed: {e}"))
}

pub(crate) fn knowledge_mastery_core(
    questions_json: &str,
    submissions_json: &str,
) -> Result<String, String> {
    let questions = parse_questions(questions_json)?;
    let submissions = parse_submissions(submissions_json)?;
    let answer_maps = build_answer_maps(&submissions);
    let rows = compute_knowledge_mastery(&questions, &submissions, &answer_maps);
    serde_json::to_string(&rows).map_err(|e| format!("serialize knowledge mastery failed: {e}"))
}

pub(crate) fn rank_submissions_core(submissions_json: &str) -> Result<String, String> {
    let submissions = parse_submissions(submissions_json)?;
    let rankings: BTreeMap<String, RankingOut> = compute_rankings(&submissions)
        .into_iter()
        .map(|(k, v)| (k.to_string(), v))
        .collect();
    serde_json::to_string(&rankings).map_err(|e| format!("serialize rankings failed: {e}"))
}

pub(crate) fn build_student_report_core(
    questions_json: &str,
    submissions_json: &str,
    submission_id: i64,
) -> Result<String, String> {
    let questions = parse_questions(questions_json)?;
    let submissions = parse_submissions(submissions_json)?;
    let target = match submissions
        .iter()
        .find(|s| s.submission_id == submission_id)
    {
        Some(sub) => sub,
        None => return Ok("{}".to_string()),
    };

    let rankings = compute_rankings(&submissions);
    let placement = rankings.get(&submission_id);

    let answer_map: HashMap<i64, &ParsedAnswer> =
        target.answers.iter().map(|a| (a.question_id, a)).collect();

    let details: Vec<StudentAnswerOut> = questions
        .iter()
        .map(|q| {
            let ans = answer_map.get(&q.id).copied();
            StudentAnswerOut {
                question_id: q.id,
                order_no: q.order_no,
                q_type: q.q_type,
                score: dec_to_f64(q.score),
                knowledge_tags: q.knowledge_tags.clone(),
                answered: ans.is_some_and(|a| a.answered),
                earned: ans.map_or(0.0, |a| dec_to_f64(a.score)),
                time_spent_sec: ans.and_then(|a| a.time_spent_sec),
            }
        })
        .collect();

    struct StudentBucket {
        tag: String,
        max_score: Decimal,
        earned: Decimal,
    }
    let mut k_index: HashMap<String, usize> = HashMap::new();
    let mut k_buckets: Vec<StudentBucket> = Vec::new();
    for q in &questions {
        let earned = answer_map.get(&q.id).map_or(Decimal::ZERO, |a| a.score);
        for tag in &q.knowledge_tags {
            let idx = if let Some(&existing) = k_index.get(tag) {
                existing
            } else {
                let next = k_buckets.len();
                k_index.insert(tag.clone(), next);
                k_buckets.push(StudentBucket {
                    tag: tag.clone(),
                    max_score: Decimal::ZERO,
                    earned: Decimal::ZERO,
                });
                next
            };
            k_buckets[idx].max_score += q.score;
            k_buckets[idx].earned += earned;
        }
    }
    let mut knowledge: Vec<StudentKnowledgeOut> = k_buckets
        .into_iter()
        .map(|b| StudentKnowledgeOut {
            tag: b.tag,
            max_score: dec_to_f64(b.max_score),
            earned: dec_to_f64(b.earned),
            mastery: opt_float(rate_dec(b.earned, b.max_score)),
        })
        .collect();
    knowledge.sort_by(|a, b| {
        a.mastery.is_none().cmp(&b.mastery.is_none()).then_with(|| {
            a.mastery
                .unwrap_or(0.0)
                .total_cmp(&b.mastery.unwrap_or(0.0))
        })
    });

    let max_score_dec = questions.iter().fold(Decimal::ZERO, |acc, q| acc + q.score);
    let distribution = if max_score_dec <= Decimal::ZERO {
        Vec::new()
    } else {
        let mine_idx = band_index(target.total_score, max_score_dec);
        let scores: Vec<Decimal> = submissions.iter().map(|s| s.total_score).collect();
        let buckets = score_buckets(&scores, max_score_dec);
        SCORE_BANDS
            .iter()
            .enumerate()
            .filter(|(idx, _)| buckets[*idx] > 0 || *idx == mine_idx)
            .map(|(idx, &(label, _, _))| StudentDistributionOut {
                segment: label,
                count: buckets[idx],
                mine: idx == mine_idx,
            })
            .collect()
    };

    let time_spent_sec: i64 = target
        .answers
        .iter()
        .map(|a| a.time_spent_sec.unwrap_or(0))
        .sum();

    let report = StudentReportOut {
        submission_id: target.submission_id,
        participant_id: target.participant_id,
        student_no: target.student_no.clone(),
        name: target.name.clone(),
        status: target.status,
        total_score: dec_to_f64(target.total_score),
        max_score: dec_to_f64(max_score_dec),
        rank: placement.map_or(1, |p| p.rank),
        total_students: placement.map_or(submissions.len(), |p| p.total_students),
        percentile: placement.and_then(|p| p.percentile),
        submitted_at: target.submitted_at.clone(),
        answers: details,
        knowledge,
        time_spent_sec,
        distribution,
    };

    serde_json::to_string(&report).map_err(|e| format!("serialize student report failed: {e}"))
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

#[pyfunction]
pub fn stats_mean(values: Vec<String>) -> PyResult<Option<String>> {
    let parsed: Vec<Decimal> = values
        .iter()
        .map(|s| parse_dec(s, "value"))
        .collect::<Result<_, _>>()
        .map_err(PyValueError::new_err)?;
    Ok(mean_dec(&parsed).map(fmt2))
}

#[pyfunction]
pub fn stats_median(values: Vec<String>) -> PyResult<Option<String>> {
    let parsed: Vec<Decimal> = values
        .iter()
        .map(|s| parse_dec(s, "value"))
        .collect::<Result<_, _>>()
        .map_err(PyValueError::new_err)?;
    Ok(median_dec(&parsed).map(fmt2))
}

#[pyfunction]
pub fn stats_population_std(values: Vec<String>) -> PyResult<Option<String>> {
    let parsed: Vec<Decimal> = values
        .iter()
        .map(|s| parse_dec(s, "value"))
        .collect::<Result<_, _>>()
        .map_err(PyValueError::new_err)?;
    population_std_dec(&parsed)
        .map(|opt| opt.map(fmt2))
        .map_err(PyValueError::new_err)
}

#[pyfunction]
pub fn stats_rate(numerator: String, denominator: String) -> PyResult<Option<String>> {
    let num = parse_dec(&numerator, "numerator").map_err(PyValueError::new_err)?;
    let den = parse_dec(&denominator, "denominator").map_err(PyValueError::new_err)?;
    Ok(rate_dec(num, den).map(fmt2))
}

#[pyfunction]
#[pyo3(signature = (exam_pass_score=None, max_score="0".to_string()))]
pub fn stats_resolve_pass_score(
    exam_pass_score: Option<String>,
    max_score: String,
) -> PyResult<String> {
    let explicit = exam_pass_score
        .map(|s| parse_dec(&s, "exam_pass_score"))
        .transpose()
        .map_err(PyValueError::new_err)?;
    let max_d = parse_dec(&max_score, "max_score").map_err(PyValueError::new_err)?;
    Ok(fmt2(resolve_pass_score_dec(explicit, max_d)))
}

#[pyfunction]
pub fn stats_score_distribution_json(scores: Vec<String>, max_score: String) -> PyResult<String> {
    let max_d = parse_dec(&max_score, "max_score").map_err(PyValueError::new_err)?;
    let parsed: Vec<Decimal> = scores
        .iter()
        .map(|s| parse_dec(s, "score"))
        .collect::<Result<_, _>>()
        .map_err(PyValueError::new_err)?;
    let bands = build_bands(&score_buckets(&parsed, max_d));
    serde_json::to_string(&bands).map_err(|e| PyValueError::new_err(e.to_string()))
}

#[pyfunction]
#[pyo3(signature = (count, ratio="0.27".to_string()))]
pub fn stats_discrimination_group_size(count: usize, ratio: String) -> PyResult<usize> {
    let ratio_d = parse_dec(&ratio, "ratio").map_err(PyValueError::new_err)?;
    Ok(discrimination_group_size_core(count, ratio_d))
}

#[pyfunction]
#[pyo3(signature = (questions_json, submissions_json, participant_count, exam_pass_score=None))]
pub fn build_exam_statistics_json(
    py: Python<'_>,
    questions_json: &str,
    submissions_json: &str,
    participant_count: usize,
    exam_pass_score: Option<String>,
) -> PyResult<String> {
    let q = questions_json.to_string();
    let s = submissions_json.to_string();
    py.detach(|| build_exam_statistics_core(&q, &s, participant_count, exam_pass_score.as_deref()))
        .map_err(PyValueError::new_err)
}

#[pyfunction]
pub fn knowledge_mastery_json(
    py: Python<'_>,
    questions_json: &str,
    submissions_json: &str,
) -> PyResult<String> {
    let q = questions_json.to_string();
    let s = submissions_json.to_string();
    py.detach(|| knowledge_mastery_core(&q, &s))
        .map_err(PyValueError::new_err)
}

#[pyfunction]
pub fn rank_submissions_json(py: Python<'_>, submissions_json: &str) -> PyResult<String> {
    let s = submissions_json.to_string();
    py.detach(|| rank_submissions_core(&s))
        .map_err(PyValueError::new_err)
}

#[pyfunction]
pub fn build_student_report_json(
    py: Python<'_>,
    questions_json: &str,
    submissions_json: &str,
    submission_id: i64,
) -> PyResult<String> {
    let q = questions_json.to_string();
    let s = submissions_json.to_string();
    py.detach(|| build_student_report_core(&q, &s, submission_id))
        .map_err(PyValueError::new_err)
}
