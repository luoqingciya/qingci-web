use std::sync::Arc;

use axum::extract::{FromRef, FromRequestParts, State};
use axum::http::request::Parts;
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use sha2::{Digest, Sha256};

use crate::response::ApiError;
use crate::AppState;

pub const SESSION_COOKIE_NAME: &str = "qingci_session";

#[derive(Debug, Clone)]
pub struct AuthUser {
    pub id: i64,
    pub username: String,
    pub display_name: String,
}

#[derive(Debug, Clone)]
pub struct OptionalAuthUser(pub Option<AuthUser>);

pub fn extract_cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    let raw = headers.get(header::COOKIE)?.to_str().ok()?;
    for part in raw.split(';') {
        let trimmed = part.trim();
        if let Some((k, v)) = trimmed.split_once('=') {
            if k.trim() == name {
                let val = v.trim();
                if !val.is_empty() {
                    return Some(val.to_string());
                }
            }
        }
    }
    None
}

pub fn sha256_hex(value: &str) -> String {
    let digest = Sha256::digest(value.as_bytes());
    hex::encode(digest)
}

pub async fn resolve_session_user(state: &AppState, headers: &HeaderMap) -> Option<AuthUser> {
    let token = extract_cookie(headers, SESSION_COOKIE_NAME)?;
    let token_hash = sha256_hex(&token);

    let row: Option<(i64, String, String)> = sqlx::query_as(
        "SELECT u.id, u.username, u.display_name \
         FROM sessions s \
         INNER JOIN users u ON u.id = s.user_id \
         WHERE s.token_hash = ? AND s.expires_at > UTC_TIMESTAMP() \
         LIMIT 1",
    )
    .bind(token_hash)
    .fetch_optional(&state.db)
    .await
    .ok()
    .flatten();

    row.map(|(id, username, display_name)| AuthUser {
        id,
        username,
        display_name,
    })
}

impl<S> FromRequestParts<S> for AuthUser
where
    Arc<AppState>: FromRef<S>,
    S: Send + Sync,
{
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let app = Arc::<AppState>::from_ref(state);
        resolve_session_user(&app, &parts.headers)
            .await
            .ok_or_else(ApiError::unauthenticated)
    }
}

impl<S> FromRequestParts<S> for OptionalAuthUser
where
    Arc<AppState>: FromRef<S>,
    S: Send + Sync,
{
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let app = Arc::<AppState>::from_ref(state);
        Ok(OptionalAuthUser(
            resolve_session_user(&app, &parts.headers).await,
        ))
    }
}

/// Nginx `auth_request` 子请求鉴权入口：有效会话返回 200 并附带 X-Qingci-User。
pub async fn verify_auth_request(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> Response {
    match resolve_session_user(&state, &headers).await {
        Some(user) => {
            let mut resp = StatusCode::OK.into_response();
            if let Ok(val) = HeaderValue::from_str(&user.username) {
                resp.headers_mut().insert("X-Qingci-User", val);
            }
            resp
        }
        None => StatusCode::UNAUTHORIZED.into_response(),
    }
}

pub fn login_redirect_url(state: &AppState, next_path: &str) -> String {
    let encoded: String = next_path
        .bytes()
        .flat_map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'/' => {
                vec![b as char]
            }
            other => format!("%{other:02X}").chars().collect(),
        })
        .collect();
    if state.config.is_production() {
        let (scheme, host) = match state.config.site_url.split_once("://") {
            Some((s, h)) => (s, h),
            None => ("https", state.config.site_url.as_str()),
        };
        let base = ["www.", "blog.", "share.", "admin.", "exam."]
            .iter()
            .find_map(|p| host.strip_prefix(p))
            .unwrap_or(host);
        format!("{scheme}://admin.{base}/login?redirect={encoded}")
    } else {
        format!("/admin/login?redirect={encoded}")
    }
}
