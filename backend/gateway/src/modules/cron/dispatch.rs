//! Reserve an attempt before sending, never holding a pool connection across HTTP.
//! A failed completion write must not immediately replay a POST or DELETE.
use super::{lock_job, ApiError, AppState, CronJobRow};
use crate::response::to_iso8601;
use axum::http::Method;
use chrono::{NaiveDateTime, Timelike, Utc};
use futures_util::{stream, Stream, StreamExt};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    future::{pending, Future},
    time::{Duration as StdDuration, Instant},
};

const CONCURRENCY: usize = 4;
// Request timeout is capped at 60s. Allow another 30s to commit the result.
// A crashed worker's pending marker must not permanently disable the job.
const CLAIM_SECONDS: i64 = 90;

#[derive(sqlx::FromRow)]
struct Schedule {
    id: i64,
    schedule_type: String,
    interval_minutes: i32,
    daily_hour: i32,
    daily_minute: i32,
    last_run_at: Option<NaiveDateTime>,
}

impl Schedule {
    fn due(&self, now: NaiveDateTime) -> bool {
        if self.schedule_type == "daily" {
            (now.hour() as i32, now.minute() as i32) >= (self.daily_hour, self.daily_minute)
                && self.last_run_at.is_none_or(|last| last.date() < now.date())
        } else {
            self.last_run_at.is_none_or(|last| {
                (now - last).num_minutes() >= i64::from(self.interval_minutes.max(1))
            })
        }
    }
}

impl From<&CronJobRow> for Schedule {
    fn from(job: &CronJobRow) -> Self {
        Self {
            id: job.id,
            schedule_type: job.schedule_type.clone(),
            interval_minutes: job.interval_minutes,
            daily_hour: job.daily_hour,
            daily_minute: job.daily_minute,
            last_run_at: job.last_run_at,
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Trigger {
    Manual,
    Scheduled,
}

pub(super) async fn manual(state: &AppState, id: i64) -> Result<Value, ApiError> {
    dispatch(state, id, Trigger::Manual)
        .await?
        .ok_or_else(|| ApiError::conflict("该任务正在执行"))
}

pub async fn run_due_jobs(state: &AppState) {
    run_due_jobs_until(state, pending::<()>()).await;
}

fn due_jobs(
    rows: Vec<Schedule>,
    now: NaiveDateTime,
    stop: impl Future,
) -> impl Stream<Item = Schedule> {
    // Stop feeding queued jobs on shutdown. Already dispatched requests must
    // still finish and commit their receipts.
    stream::iter(rows.into_iter().filter(move |job| job.due(now))).take_until(stop)
}

pub(crate) async fn run_due_jobs_until(state: &AppState, stop: impl Future) {
    // No request URLs, bodies or credentials are loaded for idle jobs.
    let rows = sqlx::query_as::<_, Schedule>(
        "SELECT id, schedule_type, interval_minutes, daily_hour, daily_minute, last_run_at \
         FROM platform_cron_jobs WHERE enabled = 1",
    )
    .fetch_all(&state.db)
    .await;
    let rows = match rows {
        Ok(rows) => rows,
        Err(error) => {
            tracing::error!(?error, "读取 HTTP 定时任务失败");
            return;
        }
    };
    due_jobs(rows, Utc::now().naive_utc(), stop)
        .for_each_concurrent(CONCURRENCY, |job| async move {
            if let Err(error) = dispatch(state, job.id, Trigger::Scheduled).await {
                tracing::error!(job_id = job.id, ?error, "HTTP 定时任务未完成");
            }
        })
        .await;
}

pub(crate) fn active_claim(
    status: &str,
    last_run: Option<NaiveDateTime>,
    now: NaiveDateTime,
) -> bool {
    status == "pending" && last_run.is_some_and(|last| (now - last).num_seconds() < CLAIM_SECONDS)
}

async fn dispatch(state: &AppState, id: i64, trigger: Trigger) -> Result<Option<Value>, ApiError> {
    let mut tx = state.db.begin().await?;
    // The earlier due list can be stale after a slow sibling or another gateway's poll.
    let Some(job) = lock_job(&mut tx, id).await? else {
        return if trigger == Trigger::Manual {
            Err(ApiError::not_found("定时任务不存在"))
        } else {
            Ok(None)
        };
    };
    let started = Utc::now().naive_utc().with_nanosecond(0).unwrap();
    if active_claim(&job.last_status, job.last_run_at, started)
        || (trigger == Trigger::Scheduled && (!job.enabled || !Schedule::from(&job).due(started)))
    {
        return Ok(None);
    }
    sqlx::query("UPDATE platform_cron_jobs SET last_run_at=?, last_status='pending', last_http_code=NULL, last_duration_ms=NULL, last_error='' WHERE id=?")
        .bind(started).bind(id).execute(&mut *tx).await?;
    tx.commit().await?;
    let label = match trigger {
        Trigger::Manual => "manual",
        Trigger::Scheduled => "schedule",
    };
    execute_job(state, &job, label, started).await.map(Some)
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

async fn execute_job(
    state: &AppState,
    job: &CronJobRow,
    trigger: &str,
    started: NaiveDateTime,
) -> Result<Value, ApiError> {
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
            e.without_url().to_string().chars().take(480).collect(),
        ),
    };
    let duration_ms = start.elapsed().as_millis() as i32;
    let now = Utc::now().naive_utc();
    let status = if success { "ok" } else { "failed" };

    // A delayed writer must not replace a newer attempt's receipt.
    let mut tx = state.db.begin().await?;
    let receipt = sqlx::query(
        "UPDATE platform_cron_jobs \
         SET last_run_at=?, last_status=?, last_http_code=?, last_duration_ms=?, last_error=?, updated_at=? \
         WHERE id=? AND last_status='pending' AND last_run_at=?",
    )
    .bind(now)
    .bind(status)
    .bind(http_code)
    .bind(duration_ms)
    .bind(&err_msg)
    .bind(now)
    .bind(job.id)
    .bind(started)
    .execute(&mut *tx)
    .await?;
    if receipt.rows_affected() != 1 {
        return Err(ApiError::conflict("定时任务已删除或已开始新的执行"));
    }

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
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;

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

#[cfg(test)]
mod tests {
    use super::{active_claim, due_jobs, response_snippet, Schedule, CLAIM_SECONDS};
    use chrono::{Duration, NaiveDate};
    use futures_util::{stream, StreamExt};

    #[tokio::test]
    async fn shutdown_stops_the_queue_without_discarding_an_inflight_job() {
        let now = chrono::Utc::now().naive_utc();
        let rows = (1..=2)
            .map(|id| Schedule {
                id,
                schedule_type: "interval".into(),
                interval_minutes: 1,
                daily_hour: 0,
                daily_minute: 0,
                last_run_at: None,
            })
            .collect();
        let (quit, stop) = tokio::sync::watch::channel(());
        let mut queue_stop = stop.clone();
        let completed = std::cell::Cell::new(0);
        due_jobs(rows, now, queue_stop.changed())
            .for_each_concurrent(1, |job| {
                assert_eq!(job.id, 1);
                async {
                    quit.send_replace(());
                    tokio::task::yield_now().await;
                    completed.set(completed.get() + 1);
                }
            })
            .await;
        assert_eq!(completed.get(), 1);
        // The worker's next poll must also see the same shutdown signal.
        assert!(stop.has_changed().unwrap());
    }

    #[test]
    fn pending_distinguishes_new_running_and_interrupted_jobs() {
        let now = NaiveDate::from_ymd_opt(2026, 4, 1)
            .unwrap()
            .and_hms_opt(8, 30, 0)
            .unwrap();
        assert!(!active_claim("pending", None, now));
        assert!(active_claim("pending", Some(now), now));
        assert!(!active_claim("ok", Some(now), now));
        assert!(!active_claim(
            "pending",
            Some(now),
            now + Duration::seconds(CLAIM_SECONDS)
        ));
    }

    #[test]
    fn daily_and_interval_jobs_only_run_when_due() {
        let now = NaiveDate::from_ymd_opt(2026, 4, 1)
            .unwrap()
            .and_hms_opt(8, 30, 0)
            .unwrap();
        let mut job = Schedule {
            id: 1,
            schedule_type: "daily".into(),
            interval_minutes: 3,
            daily_hour: 8,
            daily_minute: 30,
            last_run_at: None,
        };
        assert!(!job.due(now - Duration::seconds(1)));
        assert!(job.due(now));
        job.last_run_at = Some(now);
        assert!(!job.due(now + Duration::hours(1)));
        assert!(job.due(now + Duration::days(1)));
        job.schedule_type = "interval".into();
        assert!(!job.due(now + Duration::seconds(179)));
        assert!(job.due(now + Duration::seconds(180)));
    }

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
