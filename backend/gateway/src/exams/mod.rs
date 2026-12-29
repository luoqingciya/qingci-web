//! Exam endpoints share the application's MySQL tables. Admin handlers require
//! AuthUser; public handlers verify the exam token and/or the signed submission.
use crate::{
    auth::AuthUser,
    response::{
        ok, page_response, to_iso8601 as iso, to_iso8601_opt as maybe_iso, ApiError, PageParams,
        RawPageQuery,
    },
    AppState,
};
use axum::{
    extract::{DefaultBodyLimit, Multipart, Path, Query, State},
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{delete, get, post, put},
    Json, Router,
};
use chrono::{Duration, NaiveDateTime as Time, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::{FromRow, MySqlConnection as Db, Row};
use std::{collections::HashMap, sync::Arc};

mod admin;
mod practice;
mod proctor;
mod questions;
mod submission;
pub use proctor::purge_snapshots;
mod pdf;
mod report;
type App = Arc<AppState>;
type Result<T = Json<Value>> = std::result::Result<T, Error>;
type Error = ApiError;
fn internal(msg: impl std::fmt::Display) -> Error {
    ApiError::internal(format!("exam: {msg}"))
}
fn invalid(msg: impl Into<String>) -> Error {
    ApiError::param_invalid(msg)
}
fn not_found() -> Error {
    err(33001, "考试不存在或已结束")
}
fn conflict(msg: impl Into<String>) -> Error {
    err(33006, msg)
}
fn err(code: i32, msg: impl Into<String>) -> Error {
    let status = match code {
        33001 | 33002 | 33010 => StatusCode::NOT_FOUND,
        33003 => StatusCode::FORBIDDEN,
        33008 => StatusCode::BAD_REQUEST,
        33009 => StatusCode::TOO_MANY_REQUESTS,
        _ => StatusCode::CONFLICT,
    };
    ApiError::new(status, code, msg)
}
fn now() -> Time {
    Utc::now().naive_utc()
}
fn date(v: &Value) -> Result<Option<Time>> {
    if v.is_null() {
        return Ok(None);
    }
    let text = v.as_str().ok_or_else(|| invalid("时间格式错误"))?;
    Ok(Some(
        chrono::DateTime::parse_from_rfc3339(text)
            .map(|d| d.naive_utc())
            .or_else(|_| Time::parse_from_str(text, "%Y-%m-%dT%H:%M:%S%.f"))
            .or_else(|_| Time::parse_from_str(text, "%Y-%m-%dT%H:%M"))
            .map_err(|_| invalid("时间格式错误"))?,
    ))
}
fn bounded(n: &Value, max: f64) -> Result<f64> {
    n.as_f64()
        .or_else(|| n.as_str()?.parse().ok())
        .filter(|x| (0.0..=max).contains(x))
        .map(|x| (x * 100.).round() / 100.)
        .ok_or_else(|| invalid(format!("数值应在 0 到 {max} 之间")))
}
fn text_field<'a>(v: &'a Value, key: &str, limit: usize) -> Result<Option<&'a str>> {
    if v[key].is_null() {
        return Ok(None);
    }
    v[key]
        .as_str()
        .filter(|s| s.chars().count() <= limit && s.len() <= 65535)
        .map(Some)
        .ok_or_else(|| invalid(format!("{key} 长度超出限制或格式不正确")))
}
fn required<'a>(v: &'a Value, key: &str, limit: usize) -> Result<&'a str> {
    text_field(v, key, limit)?
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| invalid(format!("{key} 不能为空")))
}
fn id(v: &Value, key: &str) -> Result<i64> {
    v[key]
        .as_i64()
        .filter(|&n| n > 0)
        .ok_or_else(|| invalid(format!("{key} 格式错误")))
}
fn params(raw: &RawPageQuery) -> Result<PageParams> {
    let p = PageParams::from_raw(raw)?;
    (p.page - 1)
        .checked_mul(p.page_size)
        .ok_or_else(|| invalid("页码过大"))?;
    Ok(p)
}

#[derive(sqlx::FromRow, Serialize)]
struct Exam {
    id: i64,
    title: String,
    token: String,
    mode: i8,
    duration_min: Option<i32>,
    start_at: Option<Time>,
    end_at: Option<Time>,
    status: i8,
    pass_score: Option<f64>,
    archived: bool,
    archived_at: Option<Time>,
    deleted_at: Option<Time>,
    created_at: Time,
    question_count: i64,
}
const EXAM_SQL: &str =
    "SELECT id,title,token,mode,duration_min,start_at,end_at,status,CAST(pass_score AS
         DOUBLE) AS pass_score,archived,archived_at,deleted_at,created_at,(SELECT COUNT(*) FROM
         exam_questions q WHERE q.exam_id=exams.id) AS question_count FROM exams";
impl Exam {
    fn payload(&self) -> Value {
        let mut v = json!(self);
        v["start_at"] = json!(maybe_iso(self.start_at));
        v["end_at"] = json!(maybe_iso(self.end_at));
        v["archived_at"] = json!(maybe_iso(self.archived_at));
        v["deleted_at"] = json!(maybe_iso(self.deleted_at));
        v["created_at"] = json!(iso(self.created_at));
        v
    }
    fn ended(&self) -> bool {
        self.status == 2 || self.end_at.is_some_and(|t| t <= now())
    }
    fn opened(&self, allow_ended: bool) -> Result<()> {
        if self.status == 0 || self.start_at.is_some_and(|t| t > now()) {
            return Err(err(33003, "考试尚未开始"));
        }
        if !allow_ended && self.ended() {
            return Err(not_found());
        }
        Ok(())
    }
}
async fn exam(db: &mut Db, eid: i64, write: bool) -> Result<Exam> {
    let lock = if write { "FOR UPDATE" } else { "" };
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{EXAM_SQL} WHERE id=? AND deleted_at IS NULL {lock}"
    )))
    .bind(eid)
    .fetch_optional(db)
    .await?
    .ok_or_else(not_found)
}
async fn by_token(db: &mut Db, token: &str) -> Result<Exam> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{EXAM_SQL} WHERE token=? AND deleted_at IS NULL FOR SHARE"
    )))
    .bind(token)
    .fetch_optional(db)
    .await?
    .ok_or_else(not_found)
}
async fn ensure_no_attempts(db: &mut Db, eid: i64) -> Result<()> {
    if sqlx::query_scalar::<_, i64>(
        "SELECT id FROM exam_submissions WHERE exam_id=? LIMIT 1 FOR SHARE",
    )
    .bind(eid)
    .fetch_optional(db)
    .await?
    .is_some()
    {
        return Err(conflict("已存在答卷，不能执行此操作"));
    }
    Ok(())
}

pub fn router() -> Router<App> {
    let admin = Router::new()
        .route("/exams", get(admin::list).post(admin::create))
        .route(
            "/exams/{id}",
            get(admin::show).patch(admin::edit).delete(admin::trash),
        )
        .route("/exams/{id}/archive", post(admin::archive))
        .route("/exams/{id}/restore", post(admin::restore))
        .route("/exams/{id}/token/regenerate", post(admin::regenerate))
        .route("/exams/{id}/purge-preview", get(admin::preview))
        .route("/exams/{id}/purge", post(admin::purge))
        .route("/questions/template.json", get(questions::json_template))
        .route("/questions/template.xlsx", get(questions::xlsx_template))
        .route(
            "/participants/template.xlsx",
            get(questions::participant_template),
        )
        .route("/exams/{id}/import/questions", post(questions::import))
        .route(
            "/exams/{id}/import/questions/file",
            post(questions::import_file),
        )
        .route("/exams/{id}/import/participants", post(questions::roster))
        .route(
            "/exams/{id}/questions",
            get(questions::list).post(questions::add),
        )
        .route(
            "/exams/{id}/questions/{qid}",
            put(questions::edit).delete(questions::remove),
        )
        .route("/exams/{id}/participants", get(questions::participants))
        .route(
            "/exams/{id}/participants/{pid}",
            delete(questions::remove_participant),
        )
        .route("/exams/{id}/submissions", get(submission::list))
        .route("/exams/{id}/review", get(submission::pending))
        .route("/exams/{id}/settle-expired", post(submission::settle))
        .route("/submissions/{sid}", get(submission::detail))
        .route("/submissions/{sid}/reset-session", post(submission::reset))
        .route("/answers/{id}/score", post(submission::score))
        .route("/exams/{id}/monitor", get(proctor::monitor))
        .route("/submissions/{sid}/snapshots", get(proctor::snapshots))
        .route("/proctor/snapshots/{id}/file", get(proctor::file))
        .route("/exams/{id}/stats", get(report::statistics))
        .route("/exams/{id}/report/{sid}", get(report::student))
        .route("/exams/{id}/report/{sid}/pdf", get(report::student_pdf))
        .route("/exams/{id}/export/{format}", get(report::export))
        .layer(DefaultBodyLimit::max(11 * 1024 * 1024));
    let public = Router::new()
        .route("/take/{token}", get(practice::info))
        .route("/take/{token}/questions", get(practice::questions))
        .route("/take/{token}/check", post(practice::check))
        .route("/take/{token}/start", post(submission::start))
        .route("/take/{token}/save", post(submission::save))
        .route("/take/{token}/submit", post(submission::submit))
        .route("/take/{token}/result", get(submission::result))
        .route("/take/{token}/client-info", post(proctor::client_info))
        .route("/take/{token}/events", post(proctor::events))
        .route("/take/{token}/snapshot", post(proctor::snapshot))
        .route("/wrongbook", get(practice::wrongbook))
        .route("/wrongbook/{qid}/solution", get(practice::solution))
        .route("/wrongbook/{qid}", delete(practice::remove))
        .route("/wrongbook/review", post(practice::review));
    Router::new().nest("/exam", admin.merge(public))
}
