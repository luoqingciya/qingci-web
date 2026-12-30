//! Inference uses its own credentials. Only the site session can manage routes or issue keys.
mod access;
mod adapter;
mod admin;
mod relay;
mod stream;

use crate::{
    auth::{self, AuthUser},
    crypto::random_code,
    identity::Client,
    operations,
    response::{ok, ApiError},
    secrets, AppState,
};
use axum::{
    body::Body,
    extract::{DefaultBodyLimit, Path, Query, State},
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{delete, get, post},
    Json, Router,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::Semaphore;

type Shared = Arc<AppState>;
type App = State<Shared>;
type Result<T = Json<Value>> = std::result::Result<T, ApiError>;
const SETTINGS: &str = "ai_gateway";
const REQUEST_LIMIT: usize = 16 * 1024 * 1024;

pub(crate) struct Runtime {
    http: reqwest::Client,
    slots: Arc<Semaphore>,
    access: access::Registry,
}
impl Default for Runtime {
    fn default() -> Self {
        Self {
            http: reqwest::Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .connect_timeout(Duration::from_secs(10))
                .pool_max_idle_per_host(2)
                .build()
                .expect("AI HTTP client"),
            slots: Arc::new(Semaphore::new(4)),
            access: Default::default(),
        }
    }
}
pub fn router() -> Router<Shared> {
    Router::new()
        .route("/health", get(async || Json(json!({"status":"ok"}))))
        .route("/client/{file}", get(client_source))
        .route("/models", get(access::models))
        .route("/chat/completions", post(relay::chat))
        .route("/ask", post(relay::ask))
        .route("/ask/{*model}", post(relay::ask_model))
        .route("/logout", post(access::logout))
        .layer(DefaultBodyLimit::max(REQUEST_LIMIT))
        .nest("/admin", admin::router())
}
#[derive(sqlx::FromRow, Serialize)]
struct Provider {
    id: i64,
    name: String,
    provider_type: String,
    base_url: String,
    #[serde(skip)]
    api_key_encrypted: String,
    timeout_sec: i32,
    enabled: bool,
    notes: String,
}
#[derive(sqlx::FromRow, Serialize)]
struct Route {
    id: i64,
    alias: String,
    provider_id: i64,
    upstream_model: String,
    system_prompt: String,
    default_max_tokens: Option<i32>,
    default_temperature: Option<f64>,
    is_default: bool,
    enabled: bool,
}
#[derive(sqlx::FromRow, Serialize)]
struct Key {
    id: i64,
    name: String,
    prefix: String,
    route_ids: sqlx::types::Json<Vec<i64>>,
    rate_limit_rpm: i32,
    enabled: bool,
    created_at: chrono::NaiveDateTime,
    last_used_at: Option<chrono::NaiveDateTime>,
}
fn invalid(s: &str) -> ApiError {
    ApiError::param_invalid(s)
}
fn missing() -> ApiError {
    ApiError::not_found("记录已删除，请刷新")
}

#[derive(Debug)]
struct Failure(StatusCode, &'static str, &'static str);
type Inference<T> = std::result::Result<T, Failure>;
fn bad(text: &'static str) -> Failure {
    Failure(StatusCode::BAD_REQUEST, "invalid_request_error", text)
}
fn upstream() -> Failure {
    Failure(
        StatusCode::BAD_GATEWAY,
        "upstream_error",
        "上游请求失败，请检查服务地址、模型和凭据",
    )
}
impl Failure {
    fn json(&self) -> Value {
        json!({"error":{"message":self.2,"type":self.1,"code":self.1,"param":null}})
    }
}
impl IntoResponse for Failure {
    fn into_response(self) -> Response {
        let mut response = (self.0, Json(self.json())).into_response();
        if self.0 == StatusCode::TOO_MANY_REQUESTS {
            response
                .headers_mut()
                .insert(header::RETRY_AFTER, "60".parse().unwrap());
        }
        response
    }
}
impl From<sqlx::Error> for Failure {
    fn from(e: sqlx::Error) -> Self {
        let _ = ApiError::from(e);
        Self(
            StatusCode::INTERNAL_SERVER_ERROR,
            "server_error",
            "网关存储异常",
        )
    }
}
pub(crate) async fn assistant_enabled(s: &AppState) -> Result<bool> {
    Ok(operations::kv(s, SETTINGS).await?["assistant"] == true)
}
pub(crate) async fn assist(
    s: &Shared,
    system: &str,
    input: &str,
    temperature: f32,
) -> Result<String> {
    relay::assist(s, system, input, temperature)
        .await
        .map_err(|e| ApiError::new(e.0, 32004, e.2))
}

async fn client_source(Path(file): Path<String>) -> Result<&'static str> {
    Ok(match file.as_str() {
        "Cargo.toml" => include_str!("../../client/Cargo.toml"),
        "Cargo.lock" => include_str!("../../client/Cargo.lock"),
        "main.rs" => include_str!("../../client/src/main.rs"),
        "install.sh" => include_str!("../../client/install.sh"),
        "install.ps1" => include_str!("../../client/install.ps1"),
        _ => return Err(missing()),
    })
}
