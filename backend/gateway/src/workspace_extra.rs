//! 工作台 AI、数据库巡检和按需提醒。
mod ai;
mod maintenance;
mod orphans;

use crate::{
    auth::AuthUser,
    operations,
    response::{private_response, to_iso8601, ApiError},
    AppState,
};
use axum::{
    extract::State,
    http::StatusCode,
    response::Response,
    routing::{get, post},
    Json, Router,
};
use chrono::{Duration, NaiveDateTime, Utc};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

pub(crate) use maintenance::run_maintenance;
pub use maintenance::{maintain, start};
pub use orphans::purge_orphans;

type App = State<Arc<AppState>>;
type Result<T = Response> = std::result::Result<T, ApiError>;

pub fn router() -> Router<Arc<AppState>> {
    Router::new()
        .route("/ws/ai/status", get(ai::status))
        .route("/ws/ai/parse-todo", post(ai::parse_todo))
        .route("/ws/ai/summarize", post(ai::summarize))
        .route("/ws/maintenance", get(maintenance::status))
        .route("/ws/maintenance/run", post(maintenance::run))
}

pub async fn remind(state: &AppState) -> Result<Value> {
    remind_at_offset(state, -480).await
}

// CLI 手动提醒沿用浏览器 UTC - 本地时间的偏移约定。自动邮件、Webhook 由 ops 定时任务统一发送。
pub async fn remind_at_offset(state: &AppState, tz_offset_minutes: i32) -> Result<Value> {
    if !(-840..=840).contains(&tz_offset_minutes) {
        return Err(ApiError::param_invalid("时区偏移超出范围"));
    }
    let offset = Duration::minutes(tz_offset_minutes.into());
    let now = Utc::now().naive_utc();
    let end = (now - offset)
        .date()
        .succ_opt()
        .and_then(|d| d.and_hms_opt(0, 0, 0))
        .ok_or_else(|| ApiError::internal("invalid date"))?
        + offset;
    let items: Vec<(String, NaiveDateTime)> = sqlx::query_as(
        "SELECT title,due_at FROM todos WHERE status=0 AND due_at<? ORDER BY due_at",
    )
    .bind(end)
    .fetch_all(&state.db)
    .await?;
    if items.is_empty() {
        return Ok(json!({"sent":false,"total":0}));
    }
    let overdue = items.iter().filter(|(_, at)| *at < now).count();
    let subject = format!(
        "[{}] 待办提醒：今日到期 {} · 已逾期 {overdue}",
        state.config.app_name,
        items.len() - overdue
    );
    let mut body = String::from("以下是今天需要关注的待办：\n");
    for (title, at) in &items {
        let status = if *at < now {
            "已逾期"
        } else {
            "今日到期"
        };
        body.push_str(&format!(
            "\n- [{status}] {title}（{}）",
            (*at - offset).format("%m-%d %H:%M")
        ));
    }
    let sent = operations::send_email(&subject, &body).await;
    Ok(json!({"sent":sent,"total":items.len(),"overdue":overdue}))
}
