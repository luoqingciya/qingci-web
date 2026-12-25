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
        .route("/api/platform/probes", get(list_probes))
        .route("/api/platform/probes/run", post(run_probes_now))
}

const NOT_RELOADED: &str = "规则已保存，未配置 CERT_RELOAD_CMD，请在服务器应用配置";
const RELOADED: &str = "Nginx 配置已校验并热重载";

async fn reload_nginx(command: &str) -> Result<bool, String> {
    let mut parts = command.split_whitespace();
    let Some(prog) = parts.next() else {
        return Ok(false);
    };
    let mut cmd = tokio::process::Command::new(prog);
    cmd.args(parts).kill_on_drop(true);
    match tokio::time::timeout(StdDuration::from_secs(12), cmd.output()).await {
        Ok(Ok(out)) if out.status.success() => Ok(true),
        Ok(Ok(out)) => {
            let msg = String::from_utf8_lossy(&out.stderr);
            Err(format!("Nginx 重载返回非零状态: {}", msg.trim()))
        }
        Ok(Err(e)) => Err(format!("执行重载命令失败: {e}")),
        Err(_) => Err("Nginx 重载超时".to_string()),
    }
}

pub async fn trigger_nginx_reload(state: &AppState) -> String {
    match reload_nginx(&state.config.cert_reload_cmd).await {
        Ok(true) => RELOADED.into(),
        Ok(false) => NOT_RELOADED.into(),
        Err(message) => message,
    }
}

async fn probe_url(state: &AppState, url: &str) -> (&'static str, i32) {
    let start = Instant::now();
    let res = state
        .http_client
        .get(url)
        .timeout(StdDuration::from_secs(6))
        .send()
        .await;
    let latency_ms = start.elapsed().as_millis() as i32;
    match res {
        Ok(resp) if resp.status().as_u16() < 500 => ("up", latency_ms),
        _ => ("down", latency_ms),
    }
}

pub async fn run_health_probes(state: &AppState) -> Value {
    let now = Utc::now().naive_utc();
    let mut checked_proxies = 0i64;
    let mut checked_portal = 0i64;

    let proxies: Vec<(i64, String, String, String, String)> = sqlx::query_as(
        "SELECT id, name, upstream_url, health_check_path, health_status \
         FROM ops_proxy_rules WHERE enabled = 1",
    )
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

    for (id, name, upstream, hc_path, prev_status) in proxies {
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
            .bind(format!("{prev_status} -> {status} ({latency_ms}ms) [{target}]"))
            .bind(now)
            .execute(&state.db)
            .await;
        }
        checked_proxies += 1;
    }

    let portal_items: Vec<(i64, String)> = sqlx::query_as(
        "SELECT id, health_check_url FROM platform_portal_items \
         WHERE enabled = 1 AND health_check_url <> ''",
    )
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

    for (id, hc_url) in portal_items {
        let lower = hc_url.to_ascii_lowercase();
        if !(lower.starts_with("http://") || lower.starts_with("https://")) {
            continue;
        }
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
        checked_portal += 1;
    }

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
