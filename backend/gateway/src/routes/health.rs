use std::sync::Arc;

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::Json;
use chrono::Utc;
use serde_json::json;

use crate::response::{ok, to_iso8601};
use crate::AppState;

pub async fn gateway_health() -> Json<serde_json::Value> {
    Json(json!({
        "status": "ok",
        "service": "qingci-gateway",
    }))
}

pub async fn api_health(State(state): State<Arc<AppState>>) -> Json<serde_json::Value> {
    let version = env!("CARGO_PKG_VERSION");
    ok(json!({
        "status": "ok",
        "app": state.config.app_name,
        "version": version,
        "env": state.config.app_env,
        "accel": {
            "enabled": true,
            "backend": "rust",
            "version": version,
        },
        "server": "rust",
        "time": to_iso8601(Utc::now().naive_utc()),
    }))
}

pub async fn api_health_db(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    match sqlx::query_scalar::<_, i32>("SELECT 1")
        .fetch_one(&state.db)
        .await
    {
        Ok(_) => (
            StatusCode::OK,
            ok(json!({
                "status": "ok",
                "database": "up",
                "detail": serde_json::Value::Null,
            })),
        ),
        Err(err) => {
            tracing::error!("Database health check failed: {}", err);
            let detail = if state.config.expose_error_detail {
                serde_json::Value::String(err.to_string())
            } else {
                serde_json::Value::Null
            };
            (
                StatusCode::SERVICE_UNAVAILABLE,
                ok(json!({
                    "status": "error",
                    "database": "down",
                    "detail": detail,
                })),
            )
        }
    }
}
