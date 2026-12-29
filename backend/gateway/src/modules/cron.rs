use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration as StdDuration, Instant};

use axum::extract::{Path, State};
use axum::http::{Method, StatusCode};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use chrono::{NaiveDateTime, Timelike, Utc};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::auth::AuthUser;
use crate::response::{ok, to_iso8601, to_iso8601_opt, ApiError};
use crate::AppState;

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct CronJobRow {
    pub id: i64,
    pub name: String,
    pub enabled: bool,
    pub schedule_type: String,
    pub interval_minutes: i32,
    pub daily_hour: i32,
    pub daily_minute: i32,
    pub method: String,
    pub url: String,
    pub headers_json: String,
    pub body: String,
    pub timeout_secs: i32,
    pub expected_status: i32,
    pub notify_on_failure: bool,
    pub last_run_at: Option<NaiveDateTime>,
    pub last_status: String,
    pub last_http_code: Option<i32>,
    pub last_duration_ms: Option<i32>,
    pub last_error: String,
    pub created_at: NaiveDateTime,
    pub updated_at: NaiveDateTime,
}

type CronLogRow = (
    i64,
    i64,
    String,
    bool,
    Option<i32>,
    i32,
    String,
    String,
    NaiveDateTime,
);

fn is_blocked_url(raw: &str) -> Result<String, ApiError> {
    let trimmed = raw.trim();
    let lower = trimmed.to_ascii_lowercase();
    if !(lower.starts_with("http://") || lower.starts_with("https://")) {
        return Err(ApiError::param_invalid(
            "任务 URL 必须以 http:// 或 https:// 开头",
        ));
    }
    if lower.contains("169.254.169.254") || lower.contains("metadata.google.internal") {
        return Err(ApiError::param_invalid("禁止访问云元数据地址"));
    }
    Ok(trimmed.to_string())
}

fn job_to_json(r: CronJobRow) -> Value {
    json!({
        "id": r.id,
        "name": r.name,
        "enabled": r.enabled,
        "schedule_type": r.schedule_type,
        "interval_minutes": r.interval_minutes,
        "daily_hour": r.daily_hour,
        "daily_minute": r.daily_minute,
        "method": r.method,
        "url": r.url,
        "headers_json": r.headers_json,
        "body": r.body,
        "timeout_secs": r.timeout_secs,
        "expected_status": r.expected_status,
        "notify_on_failure": r.notify_on_failure,
        "last_run_at": to_iso8601_opt(r.last_run_at),
        "last_status": r.last_status,
        "last_http_code": r.last_http_code,
        "last_duration_ms": r.last_duration_ms,
        "last_error": r.last_error,
        "created_at": to_iso8601(r.created_at),
        "updated_at": to_iso8601(r.updated_at),
    })
}

fn log_to_json(r: CronLogRow) -> Value {
    json!({
        "id": r.0,
        "job_id": r.1,
        "trigger": r.2,
        "success": r.3,
        "http_code": r.4,
        "duration_ms": r.5,
        "response_snippet": r.6,
        "error_message": r.7,
        "created_at": to_iso8601(r.8),
    })
}

fn default_true() -> bool {
    true
}
fn default_sched() -> String {
    "interval".to_string()
}
fn default_interval() -> i32 {
    60
}
fn default_method() -> String {
    "GET".to_string()
}
fn default_headers() -> String {
    "{}".to_string()
}
fn default_timeout() -> i32 {
    15
}
fn default_expected() -> i32 {
    200
}

#[derive(Debug, Deserialize)]
struct CronCreate {
    name: String,
    #[serde(default = "default_true")]
    enabled: bool,
    #[serde(default = "default_sched")]
    schedule_type: String,
    #[serde(default = "default_interval")]
    interval_minutes: i32,
    #[serde(default)]
    daily_hour: i32,
    #[serde(default)]
    daily_minute: i32,
    #[serde(default = "default_method")]
    method: String,
    url: String,
    #[serde(default = "default_headers")]
    headers_json: String,
    #[serde(default)]
    body: String,
    #[serde(default = "default_timeout")]
    timeout_secs: i32,
    #[serde(default = "default_expected")]
    expected_status: i32,
    #[serde(default = "default_true")]
    notify_on_failure: bool,
}

#[derive(Debug, Deserialize)]
struct CronUpdate {
    name: Option<String>,
    enabled: Option<bool>,
    schedule_type: Option<String>,
    interval_minutes: Option<i32>,
    daily_hour: Option<i32>,
    daily_minute: Option<i32>,
    method: Option<String>,
    url: Option<String>,
    headers_json: Option<String>,
    body: Option<String>,
    timeout_secs: Option<i32>,
    expected_status: Option<i32>,
    notify_on_failure: Option<bool>,
}

pub fn router() -> Router<Arc<AppState>> {
    Router::new()
        .route("/platform/cron", get(list_jobs).post(create_job))
        .route("/platform/cron/{id}", put(update_job).delete(delete_job))
        .route("/platform/cron/{id}/run", post(run_job_now))
        .route("/platform/cron/{id}/logs", get(list_job_logs))
}

const JOB_SELECT: &str =
    "SELECT id, name, enabled, schedule_type, interval_minutes, daily_hour, daily_minute, \
     method, url, headers_json, body, timeout_secs, expected_status, notify_on_failure, \
     last_run_at, last_status, last_http_code, last_duration_ms, last_error, created_at, updated_at \
     FROM platform_cron_jobs";

async fn list_jobs(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Result<Json<Value>, ApiError> {
    let rows: Vec<CronJobRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{JOB_SELECT} ORDER BY id DESC"
    )))
    .fetch_all(&state.db)
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?;
    let items: Vec<Value> = rows.into_iter().map(job_to_json).collect();
    Ok(ok(items))
}

async fn create_job(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
    Json(body): Json<CronCreate>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let name: String = body.name.trim().chars().take(80).collect();
    if name.is_empty() {
        return Err(ApiError::param_invalid("任务名称不能为空"));
    }
    let url = is_blocked_url(&body.url)?;
    let sched = if body.schedule_type == "daily" {
        "daily".to_string()
    } else {
        "interval".to_string()
    };
    let interval_m = body.interval_minutes.clamp(1, 10080);
    let daily_h = body.daily_hour.clamp(0, 23);
    let daily_m = body.daily_minute.clamp(0, 59);
    let method = normalize_method(&body.method);
    let timeout_s = body.timeout_secs.clamp(3, 60);
    let expected = body.expected_status.clamp(100, 599);
    let headers_json = validate_headers_json(&body.headers_json)?;
    let now = Utc::now().naive_utc();

    let res = sqlx::query(
        "INSERT INTO platform_cron_jobs \
         (name, enabled, schedule_type, interval_minutes, daily_hour, daily_minute, method, url, \
          headers_json, body, timeout_secs, expected_status, notify_on_failure, last_status, \
          last_error, created_at, updated_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 'pending', '', ?, ?)",
    )
    .bind(&name)
    .bind(body.enabled)
    .bind(&sched)
    .bind(interval_m)
    .bind(daily_h)
    .bind(daily_m)
    .bind(&method)
    .bind(&url)
    .bind(&headers_json)
    .bind(&body.body)
    .bind(timeout_s)
    .bind(expected)
    .bind(body.notify_on_failure)
    .bind(now)
    .bind(now)
    .execute(&state.db)
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?;

    let row = CronJobRow {
        id: res.last_insert_id() as i64,
        name,
        enabled: body.enabled,
        schedule_type: sched,
        interval_minutes: interval_m,
        daily_hour: daily_h,
        daily_minute: daily_m,
        method,
        url,
        headers_json,
        body: body.body,
        timeout_secs: timeout_s,
        expected_status: expected,
        notify_on_failure: body.notify_on_failure,
        last_run_at: None,
        last_status: "pending".to_string(),
        last_http_code: None,
        last_duration_ms: None,
        last_error: String::new(),
        created_at: now,
        updated_at: now,
    };
    Ok((StatusCode::CREATED, ok(job_to_json(row))))
}

async fn update_job(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
    Path(id): Path<i64>,
    Json(body): Json<CronUpdate>,
) -> Result<Json<Value>, ApiError> {
    let existing: Option<CronJobRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{JOB_SELECT} WHERE id = ? LIMIT 1"
    )))
    .bind(id)
    .fetch_optional(&state.db)
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?;
    let Some(mut r) = existing else {
        return Err(ApiError::not_found("定时任务不存在"));
    };

    if let Some(v) = body.name {
        let trimmed: String = v.trim().chars().take(80).collect();
        if !trimmed.is_empty() {
            r.name = trimmed;
        }
    }
    if let Some(v) = body.enabled {
        r.enabled = v;
    }
    if let Some(v) = body.schedule_type {
        r.schedule_type = if v == "daily" {
            "daily".to_string()
        } else {
            "interval".to_string()
        };
    }
    if let Some(v) = body.interval_minutes {
        r.interval_minutes = v.clamp(1, 10080);
    }
    if let Some(v) = body.daily_hour {
        r.daily_hour = v.clamp(0, 23);
    }
    if let Some(v) = body.daily_minute {
        r.daily_minute = v.clamp(0, 59);
    }
    if let Some(v) = body.method {
        r.method = normalize_method(&v);
    }
    if let Some(v) = body.url {
        r.url = is_blocked_url(&v)?;
    }
    if let Some(v) = body.headers_json {
        r.headers_json = validate_headers_json(&v)?;
    }
    if let Some(v) = body.body {
        r.body = v;
    }
    if let Some(v) = body.timeout_secs {
        r.timeout_secs = v.clamp(3, 60);
    }
    if let Some(v) = body.expected_status {
        r.expected_status = v.clamp(100, 599);
    }
    if let Some(v) = body.notify_on_failure {
        r.notify_on_failure = v;
    }
    r.updated_at = Utc::now().naive_utc();

    sqlx::query(
        "UPDATE platform_cron_jobs \
         SET name=?, enabled=?, schedule_type=?, interval_minutes=?, daily_hour=?, daily_minute=?, \
         method=?, url=?, headers_json=?, body=?, timeout_secs=?, expected_status=?, \
         notify_on_failure=?, updated_at=? WHERE id=?",
    )
    .bind(&r.name)
    .bind(r.enabled)
    .bind(&r.schedule_type)
    .bind(r.interval_minutes)
    .bind(r.daily_hour)
    .bind(r.daily_minute)
    .bind(&r.method)
    .bind(&r.url)
    .bind(&r.headers_json)
    .bind(&r.body)
    .bind(r.timeout_secs)
    .bind(r.expected_status)
    .bind(r.notify_on_failure)
    .bind(r.updated_at)
    .bind(id)
    .execute(&state.db)
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?;

    Ok(ok(job_to_json(r)))
}

async fn delete_job(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
    Path(id): Path<i64>,
) -> Result<Json<Value>, ApiError> {
    let res = sqlx::query("DELETE FROM platform_cron_jobs WHERE id = ?")
        .bind(id)
        .execute(&state.db)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    if res.rows_affected() == 0 {
        return Err(ApiError::not_found("定时任务不存在"));
    }
    Ok(ok(json!({ "deleted_id": id })))
}

async fn list_job_logs(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
    Path(id): Path<i64>,
) -> Result<Json<Value>, ApiError> {
    let rows: Vec<CronLogRow> = sqlx::query_as(
        "SELECT id, job_id, `trigger`, success, http_code, duration_ms, response_snippet, error_message, created_at \
         FROM platform_cron_logs WHERE job_id = ? ORDER BY id DESC LIMIT 50",
    )
    .bind(id)
    .fetch_all(&state.db)
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?;
    let items: Vec<Value> = rows.into_iter().map(log_to_json).collect();
    Ok(ok(items))
}

async fn run_job_now(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
    Path(id): Path<i64>,
) -> Result<Json<Value>, ApiError> {
    let existing: Option<CronJobRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{JOB_SELECT} WHERE id = ? LIMIT 1"
    )))
    .bind(id)
    .fetch_optional(&state.db)
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?;
    let Some(job) = existing else {
        return Err(ApiError::not_found("定时任务不存在"));
    };
    let result = execute_job(&state, &job, "manual").await?;
    Ok(ok(result))
}

fn normalize_method(raw: &str) -> String {
    match raw.trim().to_ascii_uppercase().as_str() {
        "POST" => "POST".to_string(),
        "PUT" => "PUT".to_string(),
        "HEAD" => "HEAD".to_string(),
        "DELETE" => "DELETE".to_string(),
        _ => "GET".to_string(),
    }
}

fn validate_headers_json(raw: &str) -> Result<String, ApiError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok("{}".to_string());
    }
    let parsed: HashMap<String, String> = serde_json::from_str(trimmed)
        .map_err(|_| ApiError::param_invalid("headers_json 必须是键值均为字符串的 JSON 对象"))?;
    serde_json::to_string(&parsed).map_err(|e| ApiError::internal(e.to_string()))
}

// UTF-8 的一个字符最多占 4 字节。先拼接有限的字节，再解码跨分块的字符。
async fn response_snippet(mut response: reqwest::Response) -> Result<String, reqwest::Error> {
    const CHARS: usize = 480;
    const LIMIT: usize = CHARS * 4;
    let mut bytes = Vec::with_capacity(LIMIT);
    while let Some(chunk) = response.chunk().await? {
        bytes.extend_from_slice(&chunk[..chunk.len().min(LIMIT - bytes.len())]);
        if bytes.len() == LIMIT {
            break;
        }
    }
    Ok(String::from_utf8_lossy(&bytes)
        .chars()
        .take(CHARS)
        .collect())
}

async fn execute_job(state: &AppState, job: &CronJobRow, trigger: &str) -> Result<Value, ApiError> {
    let method = match job.method.as_str() {
        "POST" => Method::POST,
        "PUT" => Method::PUT,
        "HEAD" => Method::HEAD,
        "DELETE" => Method::DELETE,
        _ => Method::GET,
    };
    let mut req = state
        .http_client
        .request(method, &job.url)
        .timeout(StdDuration::from_secs(job.timeout_secs.clamp(3, 60) as u64));

    if let Ok(hdrs) = serde_json::from_str::<HashMap<String, String>>(&job.headers_json) {
        for (k, v) in hdrs {
            req = req.header(k, v);
        }
    }
    if !job.body.is_empty() && matches!(job.method.as_str(), "POST" | "PUT") {
        req = req.body(job.body.clone());
    }

    let start = Instant::now();
    let (success, http_code, snippet, err_msg) = match req.send().await {
        Ok(resp) => {
            let code = resp.status().as_u16() as i32;
            let snip = response_snippet(resp).await.unwrap_or_default();
            let ok_code = code == job.expected_status
                || (job.expected_status == 200 && (200..300).contains(&code));
            let err = if ok_code {
                String::new()
            } else {
                format!("HTTP 状态码 {code}，期望 {}", job.expected_status)
            };
            (ok_code, Some(code), snip, err)
        }
        Err(e) => (
            false,
            None,
            String::new(),
            e.to_string().chars().take(480).collect(),
        ),
    };
    let duration_ms = start.elapsed().as_millis() as i32;
    let now = Utc::now().naive_utc();
    let status = if success { "ok" } else { "failed" };

    // Record the run before logging so a log failure cannot cause an automatic
    // replay of a request that already reached its destination.
    sqlx::query(
        "UPDATE platform_cron_jobs \
         SET last_run_at=?, last_status=?, last_http_code=?, last_duration_ms=?, last_error=?, updated_at=? \
         WHERE id=?",
    )
    .bind(now)
    .bind(status)
    .bind(http_code)
    .bind(duration_ms)
    .bind(&err_msg)
    .bind(now)
    .bind(job.id)
    .execute(&state.db)
    .await?;

    sqlx::query(
        "INSERT INTO platform_cron_logs \
         (job_id, `trigger`, success, http_code, duration_ms, response_snippet, error_message, created_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(job.id)
    .bind(trigger)
    .bind(success)
    .bind(http_code)
    .bind(duration_ms)
    .bind(&snippet)
    .bind(&err_msg)
    .bind(now)
    .execute(&state.db)
    .await?;

    // 保留最近 50 条日志
    if let Err(error) = sqlx::query(
        "DELETE FROM platform_cron_logs WHERE job_id = ? AND id NOT IN \
         (SELECT id FROM (SELECT id FROM platform_cron_logs WHERE job_id = ? ORDER BY id DESC LIMIT 50) t)",
    )
    .bind(job.id)
    .bind(job.id)
    .execute(&state.db)
    .await
    {
        tracing::warn!(job_id = job.id, %error, "清理旧任务日志失败");
    }

    if !success && job.notify_on_failure {
        crate::operations::alert(
            state,
            &format!("http_job_{}", job.id),
            "HTTP 定时任务未通过检查",
            &format!(
                "任务 #{}（{}）执行失败，请在运维中心检查运行记录。",
                job.id, job.name
            ),
        )
        .await;
        let _ = sqlx::query(
            "INSERT INTO ops_audit_logs (module, action, level, actor, ip_address, target, detail, created_at) \
             VALUES ('cron', 'job_failed', 'warning', 'rust-gateway', '', ?, ?, ?)",
        )
        .bind(&job.name)
        .bind(&err_msg)
        .bind(now)
        .execute(&state.db)
        .await;
    }

    Ok(json!({
        "job_id": job.id,
        "success": success,
        "status": status,
        "http_code": http_code,
        "duration_ms": duration_ms,
        "response_snippet": snippet,
        "error_message": err_msg,
        "run_at": to_iso8601(now),
    }))
}

pub async fn run_due_jobs(state: &AppState) {
    let rows: Vec<CronJobRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{JOB_SELECT} WHERE enabled = 1"
    )))
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

    let now = Utc::now().naive_utc();
    for job in rows {
        let due = match job.schedule_type.as_str() {
            "daily" => {
                let target_reached = now.hour() as i32 > job.daily_hour
                    || (now.hour() as i32 == job.daily_hour
                        && now.minute() as i32 >= job.daily_minute);
                let ran_today = job
                    .last_run_at
                    .map(|last| last.date() == now.date())
                    .unwrap_or(false);
                target_reached && !ran_today
            }
            _ => match job.last_run_at {
                None => true,
                Some(last) => {
                    (now - last).num_seconds() >= (job.interval_minutes.max(1) as i64) * 60
                }
            },
        };
        if due {
            if let Err(error) = execute_job(state, &job, "schedule").await {
                tracing::error!(job_id = job.id, ?error, "记录定时任务执行结果失败");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::response_snippet;
    use futures_util::stream;

    #[tokio::test]
    async fn snippet_handles_split_utf8_and_stops_before_the_next_chunk() {
        let text = "🟢".repeat(480);
        let bytes = text.as_bytes().to_vec();
        let chunks = stream::iter([
            Ok(bytes[..3].to_vec()),
            Ok(bytes[3..].to_vec()),
            Err(std::io::Error::other(
                "should not read the rest of the body",
            )),
        ]);
        let body = reqwest::Body::wrap_stream(chunks);
        let response = axum::http::Response::new(body).into();
        assert_eq!(response_snippet(response).await.unwrap(), text);
    }
}
