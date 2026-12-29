//! Shared administrative runtime. All handlers require an authenticated admin.
use crate::identity::Client;
mod alerts;
mod certificates;
mod deployment;
mod jobs;
mod logbook;
mod nginx;
mod protection;
pub use protection::load_protection;
mod status;

use crate::{
    auth::AuthUser,
    response::{ok, to_iso8601, ApiError},
    secrets::{decrypt, encrypt},
    AppState,
};
use axum::{
    extract::{Path, Query, State},
    routing::{get, post, put},
    Json, Router,
};
use chrono::{NaiveDateTime, Utc};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::{mysql::MySqlRow, Column, Row, TypeInfo, ValueRef};
use std::{
    sync::{Arc, LazyLock},
    time::Duration,
};
use tokio::sync::Mutex;

pub use alerts::{alert, send_email};
pub use certificates::{bootstrap_tls, refresh_certs};
pub use jobs::record_job;
pub use logbook::audit;

type Shared = Arc<AppState>;
type ResultJson = Result<Json<Value>, ApiError>;
type ResultValue = Result<Value, ApiError>;

pub fn router() -> Router<Shared> {
    Router::new()
        .merge(alerts::router())
        .merge(certificates::router())
        .merge(deployment::router())
        .merge(jobs::router())
        .merge(logbook::router())
        .merge(nginx::router())
        .merge(protection::router())
        .merge(status::router())
        .route("/ops/runtime-settings", get(settings).put(save_settings))
}

pub fn start(state: Shared) {
    logbook::start_rotation();
    status::schedule(state.clone());
    alerts::schedule(state.clone());
    certificates::schedule(state);
}
fn bad(msg: impl Into<String>) -> ApiError {
    ApiError::param_invalid(msg)
}
fn fail(msg: impl Into<String>) -> ApiError {
    ApiError::internal(msg)
}
fn missing() -> ApiError {
    ApiError::not_found("记录不存在")
}
fn val(v: &Value) -> &str {
    v.as_str().unwrap_or("").trim()
}
fn boolean(v: &Value) -> bool {
    v.as_bool().unwrap_or(false)
}
fn num(v: &Value) -> i64 {
    v.as_i64().unwrap_or_default()
}
fn env(k: &str) -> String {
    std::env::var(k).unwrap_or_default()
}
fn enabled(k: &str) -> bool {
    matches!(
        env(k).to_ascii_lowercase().as_str(),
        "true" | "yes" | "1" | "on"
    )
}
fn env_num(k: &str, default: i64) -> i64 {
    env(k).parse().unwrap_or(default)
}
fn range(v: &Value, min: i64, max: i64) -> Result<i64, ApiError> {
    v.as_i64()
        .filter(|n| (min..=max).contains(n))
        .ok_or_else(|| bad(format!("请输入 {min} 到 {max} 之间的整数")))
}
fn required(v: &Value, max: usize) -> Result<&str, ApiError> {
    let s = val(v);
    if s.is_empty() || s.chars().count() > max {
        return Err(bad(format!("请输入 1 到 {max} 个字符")));
    }
    Ok(s)
}
fn update_fields(v: &mut Value, input: &Value, fields: &[&str]) {
    for &k in fields {
        if !input[k].is_null() {
            v[k] = input[k].clone()
        }
    }
}

/// Scalar SELECT projections, with BOOLEAN columns and UTC timestamps.
fn row_json(r: &MySqlRow) -> ResultValue {
    let mut out = json!({});
    for (i, c) in r.columns().iter().enumerate() {
        out[c.name()] = if r.try_get_raw(i)?.is_null() {
            Value::Null
        } else {
            match c.type_info().name() {
                "BOOLEAN" | "TINYINT" | "TINYINT UNSIGNED" => json!(r.try_get::<bool, _>(i)?),
                "INT" | "SMALLINT" | "BIGINT" | "MEDIUMINT" => json!(r.try_get::<i64, _>(i)?),
                "INT UNSIGNED" | "BIGINT UNSIGNED" => json!(r.try_get::<u64, _>(i)?),
                "DATETIME" | "TIMESTAMP" => json!(to_iso8601(r.try_get::<NaiveDateTime, _>(i)?)),
                _ => json!(r.try_get::<String, _>(i)?),
            }
        };
    }
    Ok(out)
}
pub(crate) async fn kv(s: &AppState, key: &str) -> ResultValue {
    let raw: Option<String> =
        sqlx::query_scalar("SELECT value_json FROM ops_kv_state WHERE `key`=?")
            .bind(key)
            .fetch_optional(&s.db)
            .await?;
    match raw {
        Some(raw) => serde_json::from_str::<Value>(&raw)
            .ok()
            .filter(Value::is_object)
            .ok_or_else(|| fail("运行配置格式无效")),
        None => Ok(json!({})),
    }
}
pub(crate) async fn set_kv(
    conn: &mut sqlx::MySqlConnection,
    key: &str,
    value: &Value,
) -> Result<(), ApiError> {
    sqlx::query("INSERT INTO ops_kv_state (`key`,value_json,updated_at) VALUES (?,?,UTC_TIMESTAMP()) ON DUPLICATE KEY UPDATE value_json=?,updated_at=UTC_TIMESTAMP()").bind(key).bind(value.to_string()).bind(value.to_string()).execute(conn).await?;
    Ok(())
}
const RUNTIME: &str = "runtime_app_settings";

fn defaults() -> Value {
    json!({"ai_enabled":enabled("AI_ENABLED"),"ai_base_url":env("AI_BASE_URL"),"has_ai_api_key":!env("AI_API_KEY").is_empty(),"ai_model":env("AI_MODEL"),"ai_timeout":env("AI_TIMEOUT").parse::<f64>().unwrap_or(30.0),"upload_max_size_mb":env_num("UPLOAD_MAX_SIZE_MB",12),"image_max_edge":env_num("IMAGE_MAX_EDGE",1920),"image_quality":env_num("IMAGE_QUALITY",80),"db_maintenance_interval_hours":env_num("DB_MAINTENANCE_INTERVAL_HOURS",6),"snapshot_retain_days":env_num("SNAPSHOT_RETAIN_DAYS",30)})
}
pub(crate) async fn runtime_values(s: &AppState) -> ResultValue {
    let mut data = kv(s, RUNTIME).await?;
    for (k, x) in defaults().as_object().unwrap() {
        if data[k].is_null() || data[k] == "" {
            data[k] = x.clone()
        }
    }
    Ok(data)
}
pub async fn runtime(s: &AppState) -> ResultValue {
    let mut data = runtime_values(s).await?;
    let encrypted = val(&data["ai_api_key_encrypted"]);
    data["ai_api_key"] = json!(if encrypted.is_empty() {
        env("AI_API_KEY")
    } else {
        decrypt(encrypted)?
    });
    data.as_object_mut().unwrap().remove("ai_api_key_encrypted");
    Ok(data)
}
fn public_settings(v: &Value) -> Value {
    let defaults = defaults();
    let mut out =
        json!({"defaults":defaults,"has_ai_api_key":!val(&v["ai_api_key_encrypted"]).is_empty()});
    for k in defaults.as_object().unwrap().keys() {
        if k != "has_ai_api_key" {
            out[k] = if v[k].is_null() && defaults[k].is_string() {
                json!("")
            } else {
                v[k].clone()
            }
        }
    }
    out
}
async fn settings(_: AuthUser, State(s): State<Shared>) -> ResultJson {
    Ok(ok(public_settings(&kv(&s, RUNTIME).await?)))
}
fn validate_url(url: &str) -> Result<(), ApiError> {
    let parsed = reqwest::Url::parse(url).map_err(|_| bad("网址格式无效"))?;
    if !matches!(parsed.scheme(), "http" | "https")
        || parsed.host().is_none()
        || !parsed.username().is_empty()
        || parsed.password().is_some()
    {
        return Err(bad("请输入有效的 HTTP 或 HTTPS 地址"));
    }
    Ok(())
}
async fn save_settings(
    user: AuthUser,
    State(s): State<Shared>,
    client: Client,
    Json(input): Json<Value>,
) -> ResultJson {
    let mut data = kv(&s, RUNTIME).await?;
    for (k, min, max) in [
        ("upload_max_size_mb", 1, 200),
        ("image_max_edge", 320, 4096),
        ("image_quality", 40, 95),
        ("db_maintenance_interval_hours", 0, 168),
        ("snapshot_retain_days", 1, 365),
    ] {
        if let Some(v) = input.get(k) {
            if !v.is_null() {
                range(v, min, max)?;
            }
            data[k] = v.clone()
        }
    }
    for k in ["ai_enabled", "ai_base_url", "ai_model", "ai_timeout"] {
        if let Some(v) = input.get(k) {
            data[k] = v.clone()
        }
    }
    if !data["ai_enabled"].is_null() && !data["ai_enabled"].is_boolean() {
        return Err(bad("AI 开关格式错误"));
    }
    if !data["ai_timeout"].is_null()
        && !data["ai_timeout"]
            .as_f64()
            .is_some_and(|n| (5.0..=180.0).contains(&n))
    {
        return Err(bad("超时范围为 5 至 180 秒"));
    }
    if !val(&data["ai_base_url"]).is_empty() {
        validate_url(required(&data["ai_base_url"], 500)?)?
    }
    if val(&data["ai_model"]).len() > 120 {
        return Err(bad("模型名称过长"));
    }
    if boolean(&input["clear_ai_api_key"]) {
        data["ai_api_key_encrypted"] = Value::Null
    } else if !val(&input["ai_api_key"]).is_empty() {
        data["ai_api_key_encrypted"] = json!(encrypt(required(&input["ai_api_key"], 500)?)?)
    }
    set_kv(&mut *s.db.acquire().await?, RUNTIME, &data).await?;
    audit(
        &s,
        "ops",
        "runtime_settings_update",
        &user.username,
        &client.ip,
        RUNTIME,
        "更新运行参数",
    )
    .await;
    Ok(ok(public_settings(&data)))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn public_settings_omit_credentials() {
        let d = public_settings(&json!({"ai_api_key_encrypted":"test-value","extra":"test-value"}));
        assert_eq!(d["has_ai_api_key"], true);
        assert!(!d.to_string().contains("test-value"));
    }
}
