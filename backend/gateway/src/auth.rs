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

/// 仅由需要认证的处理器写入，响应返回时再刷新浏览器 Cookie。
#[derive(Clone, Default)]
struct Renewal(Arc<std::sync::OnceLock<HeaderValue>>);

fn trusted_write(state: &AppState, headers: &HeaderMap) -> bool {
    let Some(raw) = headers.get(header::ORIGIN) else {
        return headers.get("sec-fetch-site").is_none_or(|value| {
            value.to_str().is_ok_and(|s| {
                !matches!(
                    s.trim().to_ascii_lowercase().as_str(),
                    "same-site" | "cross-site"
                )
            })
        });
    };
    let Ok(raw) = raw.to_str() else { return false };
    let origin = raw.trim_end_matches('/').to_ascii_lowercase();
    if state.config.cors_origins.contains(&origin) {
        return true;
    }
    let Some(host) = headers.get(header::HOST).and_then(|v| v.to_str().ok()) else {
        return false;
    };
    let scheme = headers
        .get("x-forwarded-proto")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.split(',').next())
        .unwrap_or("http")
        .trim()
        .to_ascii_lowercase();
    matches!(scheme.as_str(), "http" | "https")
        && origin == format!("{scheme}://{}", host.to_ascii_lowercase())
}

pub async fn guard(
    State(state): State<Arc<AppState>>,
    mut request: axum::extract::Request,
    next: axum::middleware::Next,
) -> Result<Response, ApiError> {
    if matches!(
        request.method().as_str(),
        "PUT" | "POST" | "DELETE" | "PATCH"
    ) && !trusted_write(&state, request.headers())
    {
        return Err(ApiError::forbidden("跨站请求已被拒绝"));
    }
    if !request.headers().contains_key(header::COOKIE) {
        return Ok(next.run(request).await);
    }
    let renewal = Renewal::default();
    request.extensions_mut().insert(renewal.clone());
    let mut response = next.run(request).await;
    if let Some(cookie) = renewal
        .0
        .get()
        .filter(|_| !response.headers().contains_key(header::SET_COOKIE))
    {
        response
            .headers_mut()
            .append(header::SET_COOKIE, cookie.clone());
        response.headers_mut().insert(
            header::CACHE_CONTROL,
            HeaderValue::from_static("private, no-store"),
        );
    }
    Ok(response)
}

pub fn session_cookie(state: &AppState, token: &str, age: i64) -> Result<HeaderValue, ApiError> {
    let secure = if state.config.is_production() {
        "; Secure"
    } else {
        ""
    };
    let mut value = HeaderValue::from_str(&format!(
        "{SESSION_COOKIE_NAME}={token}; Path=/; HttpOnly; SameSite=Lax; Max-Age={age}{secure}"
    ))
    .map_err(|_| ApiError::internal("invalid session cookie"))?;
    value.set_sensitive(true);
    Ok(value)
}

#[derive(sqlx::FromRow)]
struct Session {
    id: i64,
    username: String,
    display_name: String,
    created_at: chrono::NaiveDateTime,
    expires_at: chrono::NaiveDateTime,
    last_seen_at: Option<chrono::NaiveDateTime>,
}

async fn session_user(
    state: &AppState,
    headers: &HeaderMap,
    renewal: Option<&Renewal>,
) -> Result<Option<AuthUser>, ApiError> {
    let Some(token) = extract_cookie(headers, SESSION_COOKIE_NAME) else {
        return Ok(None);
    };
    let hash = sha256_hex(&token);
    let row: Option<Session> = sqlx::query_as(
        "SELECT u.id, u.username, u.display_name, s.created_at, s.expires_at, s.last_seen_at
         FROM sessions s INNER JOIN users u ON u.id = s.user_id
         WHERE s.token_hash = ? LIMIT 1",
    )
    .bind(&hash)
    .fetch_optional(&state.db)
    .await
    .map_err(|e| ApiError::internal(format!("session lookup failed: {e}")))?;
    let Some(s) = row else { return Ok(None) };
    let now = chrono::Utc::now().naive_utc();
    let absolute = s.created_at + chrono::Duration::days(state.config.session_max_age_days);
    if s.expires_at <= now || now >= absolute {
        return Ok(None);
    }

    // SSO 子请求不能回写浏览器 Cookie，因此只校验，不单独延长数据库有效期。
    if let Some(refresh) = renewal {
        let window = chrono::Duration::days(state.config.session_expire_days);
        let limit = (now + window).min(absolute);
        let renew = s.expires_at - now < window / 2 && limit > s.expires_at;
        if renew
            || s.last_seen_at
                .is_none_or(|t| now - t > chrono::Duration::minutes(5))
        {
            let expiry = if renew { limit } else { s.expires_at };
            let result = sqlx::query(
                "UPDATE sessions SET last_seen_at = ?, expires_at = GREATEST(expires_at, ?)
                 WHERE token_hash = ? AND user_id = ? AND expires_at > ?",
            )
            .bind(now)
            .bind(expiry)
            .bind(hash)
            .bind(s.id)
            .bind(now)
            .execute(&state.db)
            .await
            .map_err(|e| ApiError::internal(format!("refresh session: {e}")))?;
            if result.rows_affected() == 0 {
                return Ok(None);
            }
            if renew {
                let _ = refresh.0.set(session_cookie(
                    state,
                    &token,
                    (expiry - now).num_seconds().max(1),
                )?);
            }
        }
    }
    Ok(Some(AuthUser {
        id: s.id,
        username: s.username,
        display_name: s.display_name,
    }))
}

pub async fn resolve_session_user(state: &AppState, headers: &HeaderMap) -> Option<AuthUser> {
    session_user(state, headers, None).await.unwrap_or_default()
}

/// 长连接只核验登录状态，不刷新 Cookie 和过期时间。数据库不可用时不保留终端权限。
pub(crate) async fn session_active(state: &AppState, user_id: i64, hash: &str) -> bool {
    sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM sessions WHERE user_id=? AND token_hash=?
         AND expires_at>UTC_TIMESTAMP() AND created_at>TIMESTAMPADD(DAY,?,UTC_TIMESTAMP()))",
    )
    .bind(user_id)
    .bind(hash)
    .bind(-state.config.session_max_age_days)
    .fetch_one(&state.db)
    .await
    .unwrap_or(false)
}

impl<S> FromRequestParts<S> for AuthUser
where
    Arc<AppState>: FromRef<S>,
    S: Send + Sync,
{
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let app = Arc::<AppState>::from_ref(state);
        session_user(&app, &parts.headers, parts.extensions.get::<Renewal>())
            .await?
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
