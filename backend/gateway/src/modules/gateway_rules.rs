use std::sync::Arc;
use std::time::{Duration as StdDuration, Instant};

use axum::extract::State;
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::{NaiveDateTime, Utc};
use serde_json::{json, Value};

use crate::auth::AuthUser;
use crate::response::{ok, to_iso8601, to_iso8601_opt, ApiError};
use crate::AppState;

mod redirects;

pub fn router() -> Router<Arc<AppState>> {
    Router::new()
        .merge(redirects::router())
        .route("/platform/probes", get(list_probes))
        .route("/platform/probes/run", post(run_probes_now))
}

async fn probe_url(state: &AppState, url: &str) -> (&'static str, i32) {
    let start = Instant::now();
    // Retry only transient failures of the read-only health check. Keep a six-second budget.
    for attempt in 0..2 {
        let res = state
            .http_client
            .get(url)
            .timeout(StdDuration::from_millis(2900))
            .send()
            .await;
        match res {
            Ok(resp) if resp.status().as_u16() < 500 => {
                return ("up", start.elapsed().as_millis() as i32)
            }
            Ok(resp) if matches!(resp.status().as_u16(), 502..=504) => {}
            Err(err) if err.is_timeout() || err.is_connect() => {}
            _ => break,
        }
        if attempt == 0 {
            tokio::time::sleep(StdDuration::from_millis(150)).await;
        }
    }
    ("down", start.elapsed().as_millis() as i32)
}

pub async fn run_health_probes(state: &AppState) -> Value {
    use futures_util::{stream, StreamExt};
    static PROBING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let now = Utc::now().naive_utc();
    let Ok(_guard) = PROBING.try_lock() else {
        return json!({"checked_proxies":0,"checked_portal":0,"checked_at":to_iso8601(now),"busy":true});
    };
    let proxies: Vec<(i64, String, String, String, String)> = sqlx::query_as(
        "SELECT id, name, upstream_url, health_check_path, health_status \
         FROM ops_proxy_rules WHERE enabled = 1",
    )
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

    let checked_proxies = stream::iter(proxies).map(|(id, name, upstream, hc_path, prev_status)| async move {
        let base = upstream.trim_end_matches('/');
        let path = if hc_path.trim().is_empty() {
            ""
        } else {
            hc_path.trim()
        };
        let target = format!("{base}{path}");
        let (status, latency_ms) = probe_url(state, &target).await;
        let _ = sqlx::query(
            "UPDATE ops_proxy_rules SET health_status=?, health_latency_ms=?, last_checked_at=? WHERE id=?",
        )
        .bind(status)
        .bind(latency_ms)
        .bind(now)
        .bind(id)
        .execute(&state.db)
        .await;

        if prev_status != "unknown" && prev_status != status {
            let level = if status == "down" { "warning" } else { "info" };
            let _ = sqlx::query(
                "INSERT INTO ops_audit_logs (module, action, level, actor, ip_address, target, detail, created_at) \
                 VALUES ('gateway', 'proxy_health_change', ?, 'rust-gateway', '', ?, ?, ?)",
            )
            .bind(level)
            .bind(&name)
            .bind(format!("{prev_status} -> {status} ({latency_ms}ms)"))
            .bind(now)
            .execute(&state.db)
            .await;
        }
    }).buffer_unordered(4).count().await;

    let portal_items: Vec<(i64, String)> = sqlx::query_as(
        "SELECT id, health_check_url FROM platform_portal_items \
         WHERE enabled = 1 AND health_check_url <> ''",
    )
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

    let checked_portal = stream::iter(portal_items.into_iter().filter(|(_,hc_url)| {
        let lower = hc_url.to_ascii_lowercase();
        lower.starts_with("http://") || lower.starts_with("https://")
    })).map(|(id, hc_url)| async move {
        let (status, latency_ms) = probe_url(state, &hc_url).await;
        let _ = sqlx::query(
            "UPDATE platform_portal_items SET health_status=?, health_latency_ms=?, last_checked_at=? WHERE id=?",
        )
        .bind(status)
        .bind(latency_ms)
        .bind(now)
        .bind(id)
        .execute(&state.db)
        .await;
    }).buffer_unordered(4).count().await;

    json!({
        "checked_proxies": checked_proxies,
        "checked_portal": checked_portal,
        "checked_at": to_iso8601(now),
    })
}

#[derive(sqlx::FromRow)]
struct ProbeRow {
    id: i64,
    name: String,
    domain: String,
    upstream_url: String,
    health_status: String,
    health_latency_ms: Option<i32>,
    last_checked_at: Option<NaiveDateTime>,
}

async fn list_probes(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Result<Json<Value>, ApiError> {
    let proxies: Vec<ProbeRow> = sqlx::query_as(
        "SELECT id, name, domain, upstream_url, health_status, health_latency_ms, last_checked_at \
         FROM ops_proxy_rules WHERE enabled = 1 ORDER BY id ASC",
    )
    .fetch_all(&state.db)
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?;

    let items: Vec<Value> = proxies
        .into_iter()
        .map(|p| {
            json!({
                "id": p.id,
                "name": p.name,
                "domain": p.domain,
                "upstream_url": p.upstream_url,
                "health_status": p.health_status,
                "health_latency_ms": p.health_latency_ms,
                "last_checked_at": to_iso8601_opt(p.last_checked_at),
            })
        })
        .collect();
    Ok(ok(items))
}

async fn run_probes_now(_user: AuthUser, State(state): State<Arc<AppState>>) -> Json<Value> {
    ok(run_health_probes(&state).await)
}
