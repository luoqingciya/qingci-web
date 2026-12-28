//! 管理员身份验证。沿用已部署数据库的 bcrypt、Fernet、会话摘要和 WebAuthn COSE 记录。
mod guard;
mod passkeys;
mod password;
mod second;
mod sessions;

use crate::auth::{extract_cookie, session_cookie, sha256_hex, AuthUser, SESSION_COOKIE_NAME};
use crate::response::{private_response, to_iso8601, to_iso8601_opt, ApiError};
use crate::AppState;
use axum::{
    body::Bytes,
    extract::{ConnectInfo, FromRequestParts, Path, State},
    http::{header, request::Parts, HeaderMap, StatusCode},
    response::Response,
    routing::{delete, get, patch, post},
    Json, Router,
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD as B64, Engine};
use chrono::{Duration, NaiveDateTime, Utc};
use rand::{rngs::OsRng, RngCore};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::{MySql, Transaction};
use std::{
    net::{IpAddr, SocketAddr},
    sync::Arc,
};
use subtle::ConstantTimeEq;

pub use password::{reset_password, verify_password};

pub fn router() -> Router<Arc<AppState>> {
    Router::new()
        .route("/auth/setup", post(password::setup))
        .route("/auth/password/login", post(password::login))
        .route("/auth/password/change", post(password::change))
        .route(
            "/auth/sessions",
            get(sessions::list).delete(sessions::revoke_others),
        )
        .route("/auth/sessions/{id}", delete(sessions::revoke))
        .route("/auth/totp/setup", post(second::setup))
        .route("/auth/totp/confirm", post(second::confirm))
        .route("/auth/totp/disable", post(second::disable))
        .route("/auth/totp/verify", post(second::verify))
        .route("/auth/recovery/regenerate", post(second::regenerate))
        .route("/auth/recovery/verify", post(second::recover))
        .route(
            "/auth/passkey/register/begin",
            post(passkeys::begin_register),
        )
        .route(
            "/auth/passkey/register/finish",
            post(passkeys::finish_register),
        )
        .route("/auth/passkey/login/begin", post(passkeys::begin_login))
        .route("/auth/passkey/login/finish", post(passkeys::finish_login))
        .route("/auth/passkey/credentials", get(passkeys::list))
        .route(
            "/auth/passkey/credentials/{id}",
            patch(passkeys::rename).delete(passkeys::remove),
        )
        .layer(axum::extract::DefaultBodyLimit::max(256 * 1024))
}

type App = State<Arc<AppState>>;
type Tx<'a> = Transaction<'a, MySql>;
type Result<T = Response> = std::result::Result<T, ApiError>;

fn db(e: sqlx::Error) -> ApiError {
    tracing::error!(
        "identity database failure: {}",
        e.as_database_error()
            .and_then(|err| err.code())
            .unwrap_or_default()
    );
    ApiError::internal("identity database operation failed")
}

fn err(code: i32, msg: impl Into<String>) -> ApiError {
    let status = match code {
        10004 | 20009 => StatusCode::TOO_MANY_REQUESTS,
        20000..=20003 | 20007 => StatusCode::UNAUTHORIZED,
        20004 | 20011 => StatusCode::CONFLICT,
        20012 => StatusCode::NOT_FOUND,
        10500 => StatusCode::INTERNAL_SERVER_ERROR,
        _ => StatusCode::BAD_REQUEST,
    };
    ApiError::new(status, code, msg)
}

fn random_token() -> String {
    let mut random = [0u8; 32];
    OsRng.fill_bytes(&mut random);
    B64.encode(random)
}

fn env(name: &str, fallback: &str) -> String {
    std::env::var(name)
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| fallback.to_owned())
}

pub(crate) struct Client {
    pub(crate) ip: String,
    agent: String,
    session_hash: Option<String>,
    max_age_days: i64,
}

impl Client {
    pub(crate) fn current_hash(&self) -> Result<&str> {
        self.session_hash
            .as_deref()
            .ok_or_else(ApiError::unauthenticated)
    }
}

pub(crate) fn client_ip(extensions: &axum::http::Extensions, headers: &HeaderMap) -> IpAddr {
    static PROXIES: std::sync::LazyLock<String> =
        std::sync::LazyLock::new(|| env("FORWARDED_ALLOW_IPS", "127.0.0.1,::1"));
    let peer = extensions
        .get::<ConnectInfo<SocketAddr>>()
        .map(|c| c.0.ip().to_canonical());
    guard::address(peer, headers, &PROXIES)
}

impl FromRequestParts<Arc<AppState>> for Client {
    type Rejection = ApiError;
    async fn from_request_parts(parts: &mut Parts, state: &Arc<AppState>) -> Result<Self> {
        Ok(Self {
            ip: client_ip(&parts.extensions, &parts.headers).to_string(),
            agent: parts
                .headers
                .get(header::USER_AGENT)
                .and_then(|a| a.to_str().ok())
                .unwrap_or_default()
                .chars()
                .take(400)
                .collect(),
            session_hash: extract_cookie(&parts.headers, SESSION_COOKIE_NAME)
                .map(|v| sha256_hex(&v)),
            max_age_days: state.config.session_max_age_days,
        })
    }
}

#[derive(sqlx::FromRow)]
struct User {
    id: i64,
    username: String,
    display_name: String,
    password_hash: Option<String>,
    locked_until: Option<NaiveDateTime>,
    failed_login_count: i32,
}

impl User {
    fn unlocked(&self) -> Result<()> {
        if let Some(until) = self.locked_until {
            let left = (until - Utc::now().naive_utc()).num_milliseconds();
            if left > 0 {
                return Err(err(
                    20009,
                    format!("验证尝试过于频繁，请在 {} 秒后重试", (left + 999) / 1000),
                ));
            }
        }
        Ok(())
    }
}

// 统一按 users → 会话和凭据 → IP 窗口顺序加锁，防止登录与改密并发造成旧密码签发新会话。
async fn locked_user(tx: &mut Tx<'_>, requester: Option<(&AuthUser, &Client)>) -> Result<User> {
    let u:User=sqlx::query_as("SELECT id,username,display_name,password_hash,locked_until,failed_login_count FROM users ORDER BY id LIMIT 1 FOR UPDATE")
        .fetch_optional(&mut **tx).await.map_err(db)?.ok_or_else(ApiError::unauthenticated)?;
    if let Some((actor, client)) = requester {
        let session: Option<i64> = sqlx::query_scalar(
            "SELECT user_id FROM sessions WHERE token_hash=? AND expires_at>UTC_TIMESTAMP()
             AND created_at>TIMESTAMPADD(DAY,?,UTC_TIMESTAMP()) FOR UPDATE",
        )
        .bind(client.current_hash()?)
        .bind(-client.max_age_days)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db)?;
        if u.id != actor.id || session != Some(actor.id) {
            return Err(ApiError::unauthenticated());
        }
    }
    Ok(u)
}

async fn reset_failures(tx: &mut Tx<'_>, uid: i64) -> Result<()> {
    sqlx::query("UPDATE users SET failed_login_count=0,locked_until=NULL WHERE id=?")
        .bind(uid)
        .execute(&mut **tx)
        .await
        .map_err(db)?;
    Ok(())
}

#[derive(Default, Deserialize)]
struct Step {
    #[serde(alias = "current_password")]
    password: Option<String>,
    totp_code: Option<String>,
}
impl Step {
    fn parse(bytes: Bytes) -> Result<Self> {
        if bytes.is_empty() {
            return Ok(Self::default());
        }
        serde_json::from_slice::<Option<Self>>(&bytes)
            .map(Option::unwrap_or_default)
            .map_err(|_| ApiError::param_invalid("请检查复核凭据格式"))
    }
}

async fn step_up<'a>(mut tx: Tx<'a>, user: &User, step: Step) -> Result<Tx<'a>> {
    user.unlocked()?;
    if let Some(pw) = step.password.filter(|p| !p.is_empty()) {
        if !password::matches(user, pw).await? {
            return Err(guard::failure(tx, user, None, 20007, "账号或密码不正确").await);
        }
    } else if let Some(code) = step.totp_code.filter(|c| !c.is_empty()) {
        if let Some(msg) = second::check_totp(&mut tx, user.id, &code).await? {
            return Err(guard::failure(tx, user, None, 20002, msg).await);
        }
    } else {
        return Err(err(20002, "该操作需要再次验证身份，请输入密码或动态码"));
    }
    reset_failures(&mut tx, user.id).await?;
    Ok(tx)
}

async fn audit(
    tx: &mut Tx<'_>,
    client: &Client,
    action: &str,
    level: &str,
    actor: &str,
    target: &str,
    note: &str,
) -> Result<()> {
    sqlx::query("INSERT INTO ops_audit_logs(module,action,level,actor,ip_address,target,detail,created_at) VALUES('auth',?,?,?,?,?,?,UTC_TIMESTAMP())")
        .bind(action).bind(level).bind(actor).bind(&client.ip).bind(target).bind(note).execute(&mut **tx).await.map_err(db)?;
    Ok(())
}
