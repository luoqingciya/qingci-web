//! 复用原站点的会话表。凭据验证和签发仍由登录服务处理。
use std::sync::Arc;

use axum::extract::State;
use axum::http::{header, HeaderMap};
use axum::response::{IntoResponse, Response};
use chrono::NaiveDateTime;
use serde_json::{json, Value};

use crate::auth::{extract_cookie, session_cookie, sha256_hex, AuthUser, SESSION_COOKIE_NAME};
use crate::response::{ok, private_response, to_iso8601, to_iso8601_opt, ApiError};
use crate::AppState;

pub async fn setup_status(State(state): State<Arc<AppState>>) -> Result<Response, ApiError> {
    let (users, keys): (i64, i64) = sqlx::query_as(
        "SELECT (SELECT COUNT(*) FROM users), (SELECT COUNT(*) FROM passkey_credentials)",
    )
    .fetch_one(&state.db)
    .await
    .map_err(|e| ApiError::internal(format!("setup status: {e}")))?;
    Ok(private_response(json!({
        "initialized": users > 0,
        "has_passkey": users > 0 && keys > 0,
        "requires_token": state.config.setup_requires_token
    })))
}

#[derive(sqlx::FromRow)]
struct Account {
    created_at: NaiveDateTime,
    password_changed_at: Option<NaiveDateTime>,
    password_set: i64,
    passkeys: i64,
    totp: i64,
    remaining: i64,
}

pub async fn me(State(state): State<Arc<AppState>>, user: AuthUser) -> Result<Response, ApiError> {
    let a: Account = sqlx::query_as(
        "SELECT u.created_at, u.password_changed_at,
         CAST(COALESCE(LENGTH(u.password_hash), 0) > 0 AS SIGNED) AS password_set,
         (SELECT COUNT(*) FROM passkey_credentials WHERE user_id = u.id) AS passkeys,
         (SELECT COUNT(*) FROM totp_secrets WHERE user_id = u.id AND confirmed) AS totp,
         (SELECT COUNT(*) FROM recovery_codes WHERE user_id = u.id AND NOT used) AS remaining
         FROM users u WHERE u.id = ?",
    )
    .bind(user.id)
    .fetch_optional(&state.db)
    .await
    .map_err(|e| ApiError::internal(format!("account state: {e}")))?
    .ok_or_else(ApiError::unauthenticated)?;
    Ok(private_response(json!({
        "id": user.id, "username": user.username, "display_name": user.display_name,
        "created_at": to_iso8601(a.created_at),
        "password_changed_at": to_iso8601_opt(a.password_changed_at),
        "password_set": a.password_set != 0,
        "passkey_count": a.passkeys, "totp_enabled": a.totp > 0,
        "recovery_codes_remaining": a.remaining,
    })))
}

pub async fn logout(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    if let Some(token) = extract_cookie(&headers, SESSION_COOKIE_NAME) {
        sqlx::query("DELETE FROM sessions WHERE token_hash = ?")
            .bind(sha256_hex(&token))
            .execute(&state.db)
            .await
            .map_err(|e| ApiError::internal(format!("logout: {e}")))?;
    }
    Ok((
        [(header::SET_COOKIE, session_cookie(&state, "", 0)?)],
        ok(Value::Null),
    )
        .into_response())
}
