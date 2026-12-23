use std::sync::Arc;
use std::time::{Duration as StdDuration, Instant};

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::{get, post, put};
use axum::{Json, Router};
use chrono::{NaiveDateTime, Utc};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::auth::AuthUser;
use crate::response::{ok, to_iso8601, to_iso8601_opt, ApiError};
use crate::AppState;

type RedirectRow = (
    i64,
    String,
    String,
    String,
    String,
    i32,
    bool,
    i64,
    String,
    NaiveDateTime,
    NaiveDateTime,
);

fn is_safe_domain(d: &str) -> bool {
    if d.is_empty() {
        return true;
    }
    d.len() <= 253
        && !d.contains("..")
        && d.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
}

fn is_safe_source_path(p: &str) -> bool {
    p.starts_with('/')
        && p.len() <= 255
        && !p
            .chars()
            .any(|c| c.is_whitespace() || ";\"'{}|\\`$".contains(c))
}

fn is_safe_target_url(u: &str) -> bool {
    let lower = u.to_ascii_lowercase();
    (lower.starts_with("http://") || lower.starts_with("https://") || u.starts_with('/'))
        && u.len() <= 1000
        && !u
            .chars()
            .any(|c| c.is_whitespace() || ";\"'{}|\\`$".contains(c))
}

fn redirect_to_json(r: RedirectRow) -> Value {
    json!({
        "id": r.0,
        "name": r.1,
        "domain": r.2,
        "source_path": r.3,
        "target_url": r.4,
        "status_code": r.5,
        "enabled": r.6,
        "hits": r.7,
        "remark": r.8,
        "created_at": to_iso8601(r.9),
        "updated_at": to_iso8601(r.10),
    })
}

fn default_true() -> bool {
    true
}
fn default_code() -> i32 {
    302
}

#[derive(Debug, Deserialize)]
struct RedirectCreate {
    name: String,
    #[serde(default)]
    domain: String,
    source_path: String,
    target_url: String,
    #[serde(default = "default_code")]
    status_code: i32,
    #[serde(default = "default_true")]
    enabled: bool,
    #[serde(default)]
    remark: String,
}

#[derive(Debug, Deserialize)]
struct RedirectUpdate {
    name: Option<String>,
    domain: Option<String>,
    source_path: Option<String>,
    target_url: Option<String>,
    status_code: Option<i32>,
    enabled: Option<bool>,
    remark: Option<String>,
}

pub fn router() -> Router<Arc<AppState>> {
    Router::new()
        .route(
            "/api/platform/redirects",
            get(list_redirects).post(create_redirect),
        )
        .route(
            "/api/platform/redirects/{id}",
            put(update_redirect).delete(delete_redirect),
        )
        .route("/api/platform/probes", get(list_probes))
        .route("/api/platform/probes/run", post(run_probes_now))
}

pub async fn sync_redirects_tsv_and_reload(state: &AppState) -> String {
    let rows: Vec<(String, String, String, i32)> = sqlx::query_as(
        "SELECT domain, source_path, target_url, status_code \
         FROM platform_redirects WHERE enabled = 1 ORDER BY id ASC",
    )
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

    let mut content = String::new();
    for (domain, source_path, target_url, code) in rows {
        if !is_safe_domain(&domain)
            || !is_safe_source_path(&source_path)
            || !is_safe_target_url(&target_url)
        {
            continue;
        }
        let status = if code == 301 { 301 } else { 302 };
        content.push_str(&format!("{domain}|{source_path}|{target_url}|{status}\n"));
    }

    let _ = tokio::fs::create_dir_all(&state.config.cert_dir).await;
    let path = state.config.cert_dir.join(".redirects.tsv");
    if let Err(e) = tokio::fs::write(&path, content.as_bytes()).await {
        return format!("写入 .redirects.tsv 失败: {e}");
    }
    trigger_nginx_reload(state).await
}

pub async fn trigger_nginx_reload(state: &AppState) -> String {
    let cmd_str = state.config.cert_reload_cmd.trim().to_string();
    if cmd_str.is_empty() {
        return "规则已保存（未配置 CERT_RELOAD_CMD）".to_string();
    }
    let parts: Vec<String> = cmd_str.split_whitespace().map(str::to_string).collect();
    if parts.is_empty() {
        return "规则已保存".to_string();
    }
    let prog = parts[0].clone();
    let args = parts[1..].to_vec();
    let res = tokio::process::Command::new(prog).args(args).output().await;
    match res {
        Ok(out) if out.status.success() => "Nginx 配置已校验并热重载".to_string(),
        Ok(out) => {
            let msg = String::from_utf8_lossy(&out.stderr).trim().to_string();
            format!("Nginx 重载返回非零状态: {msg}")
        }
        Err(e) => format!("执行重载命令失败: {e}"),
    }
}

async fn list_redirects(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Result<Json<Value>, ApiError> {
    let rows: Vec<RedirectRow> = sqlx::query_as(
        "SELECT id, name, domain, source_path, target_url, status_code, enabled, hits, remark, created_at, updated_at \
         FROM platform_redirects ORDER BY id ASC",
    )
    .fetch_all(&state.db)
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?;
    let items: Vec<Value> = rows.into_iter().map(redirect_to_json).collect();
    Ok(ok(items))
}

async fn create_redirect(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
    Json(body): Json<RedirectCreate>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let name: String = body.name.trim().chars().take(80).collect();
    if name.is_empty() {
        return Err(ApiError::param_invalid("规则名称不能为空"));
    }
    let domain = body.domain.trim().to_ascii_lowercase();
    if !is_safe_domain(&domain) {
        return Err(ApiError::param_invalid("域名格式无效"));
    }
    let source_path = body.source_path.trim().to_string();
    if !is_safe_source_path(&source_path) {
        return Err(ApiError::param_invalid("源路径必须以 / 开头且不含非法字符"));
    }
    let target_url = body.target_url.trim().to_string();
    if !is_safe_target_url(&target_url) {
        return Err(ApiError::param_invalid("目标地址格式无效"));
    }
    let status_code = if body.status_code == 301 { 301 } else { 302 };
    let remark: String = body.remark.trim().chars().take(255).collect();
    let now = Utc::now().naive_utc();

    let res = sqlx::query(
        "INSERT INTO platform_redirects \
         (name, domain, source_path, target_url, status_code, enabled, hits, remark, created_at, updated_at) \
         VALUES (?, ?, ?, ?, ?, ?, 0, ?, ?, ?)",
    )
    .bind(&name)
    .bind(&domain)
    .bind(&source_path)
    .bind(&target_url)
    .bind(status_code)
    .bind(body.enabled)
    .bind(&remark)
    .bind(now)
    .bind(now)
    .execute(&state.db)
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?;

    let reload_msg = sync_redirects_tsv_and_reload(&state).await;
    let mut val = redirect_to_json((
        res.last_insert_id() as i64,
        name,
        domain,
        source_path,
        target_url,
        status_code,
        body.enabled,
        0,
        remark,
        now,
        now,
    ));
    if let Some(obj) = val.as_object_mut() {
        obj.insert("reload_message".to_string(), json!(reload_msg));
    }
    Ok((StatusCode::CREATED, ok(val)))
}

async fn update_redirect(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
    Path(id): Path<i64>,
    Json(body): Json<RedirectUpdate>,
) -> Result<Json<Value>, ApiError> {
    let existing: Option<RedirectRow> = sqlx::query_as(
        "SELECT id, name, domain, source_path, target_url, status_code, enabled, hits, remark, created_at, updated_at \
         FROM platform_redirects WHERE id = ? LIMIT 1",
    )
    .bind(id)
    .fetch_optional(&state.db)
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?;
    let Some(mut r) = existing else {
        return Err(ApiError::not_found("重定向规则不存在"));
    };

    if let Some(v) = body.name {
        let trimmed: String = v.trim().chars().take(80).collect();
        if !trimmed.is_empty() {
            r.1 = trimmed;
        }
    }
    if let Some(v) = body.domain {
        let d = v.trim().to_ascii_lowercase();
        if !is_safe_domain(&d) {
            return Err(ApiError::param_invalid("域名格式无效"));
        }
        r.2 = d;
    }
    if let Some(v) = body.source_path {
        let p = v.trim().to_string();
        if !is_safe_source_path(&p) {
            return Err(ApiError::param_invalid("源路径格式无效"));
        }
        r.3 = p;
    }
    if let Some(v) = body.target_url {
        let u = v.trim().to_string();
        if !is_safe_target_url(&u) {
            return Err(ApiError::param_invalid("目标地址格式无效"));
        }
        r.4 = u;
    }
    if let Some(v) = body.status_code {
        r.5 = if v == 301 { 301 } else { 302 };
    }
    if let Some(v) = body.enabled {
        r.6 = v;
    }
    if let Some(v) = body.remark {
        r.8 = v.trim().chars().take(255).collect();
    }
    r.10 = Utc::now().naive_utc();

    sqlx::query(
        "UPDATE platform_redirects \
         SET name=?, domain=?, source_path=?, target_url=?, status_code=?, enabled=?, remark=?, updated_at=? \
         WHERE id=?",
    )
    .bind(&r.1)
    .bind(&r.2)
    .bind(&r.3)
    .bind(&r.4)
    .bind(r.5)
    .bind(r.6)
    .bind(&r.8)
    .bind(r.10)
    .bind(id)
    .execute(&state.db)
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?;

    let reload_msg = sync_redirects_tsv_and_reload(&state).await;
    let mut val = redirect_to_json(r);
    if let Some(obj) = val.as_object_mut() {
        obj.insert("reload_message".to_string(), json!(reload_msg));
    }
    Ok(ok(val))
}

async fn delete_redirect(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
    Path(id): Path<i64>,
) -> Result<Json<Value>, ApiError> {
    let res = sqlx::query("DELETE FROM platform_redirects WHERE id = ?")
        .bind(id)
        .execute(&state.db)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    if res.rows_affected() == 0 {
        return Err(ApiError::not_found("重定向规则不存在"));
    }
    let reload_msg = sync_redirects_tsv_and_reload(&state).await;
    Ok(ok(
        json!({ "deleted_id": id, "reload_message": reload_msg }),
    ))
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
