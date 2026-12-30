use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::header;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, put};
use axum::{Json, Router};
use chrono::{DateTime, NaiveDateTime, Utc};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::auth::AuthUser;
use crate::crypto::random_code;
use crate::response::{
    ok, page_response, to_iso8601, to_iso8601_opt, ApiError, PageParams, RawPageQuery,
};
use crate::AppState;

type ShortLinkRow = (
    i64,
    String,
    String,
    String,
    i64,
    Option<i32>,
    Option<NaiveDateTime>,
    bool,
    NaiveDateTime,
    NaiveDateTime,
);

fn is_valid_code(code: &str) -> bool {
    let len = code.len();
    (2..=32).contains(&len)
        && code
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn validate_target_url(url: &str) -> Result<String, ApiError> {
    let trimmed = url.trim();
    if trimmed.is_empty() || trimmed.len() > 2000 {
        return Err(ApiError::param_invalid(
            "目标 URL 不能为空且不超过 2000 字符",
        ));
    }
    let lower = trimmed.to_ascii_lowercase();
    if !(lower.starts_with("http://") || lower.starts_with("https://")) {
        return Err(ApiError::param_invalid(
            "目标 URL 必须以 http:// 或 https:// 开头",
        ));
    }
    let parsed =
        reqwest::Url::parse(trimmed).map_err(|_| ApiError::param_invalid("目标地址无效"))?;
    if !parsed.has_host()
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || trimmed.chars().any(char::is_control)
    {
        return Err(ApiError::param_invalid("目标地址无效"));
    }
    Ok(trimmed.to_string())
}

fn parse_optional_dt(raw: &Option<String>) -> Result<Option<NaiveDateTime>, ApiError> {
    let Some(s) = raw.as_deref().map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    if let Ok(dt) = DateTime::parse_from_rfc3339(s) {
        return Ok(Some(dt.with_timezone(&Utc).naive_utc()));
    }
    if let Ok(ndt) = NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M") {
        return Ok(Some(ndt));
    }
    if let Ok(ndt) = NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S") {
        return Ok(Some(ndt));
    }
    Err(ApiError::param_invalid(
        "过期时间格式无效（请使用 ISO8601 或 YYYY-MM-DDTHH:MM）",
    ))
}

fn row_to_json(r: ShortLinkRow) -> Value {
    json!({
        "id": r.0,
        "code": r.1,
        "short_path": format!("/go/{}", r.1),
        "target_url": r.2,
        "title": r.3,
        "clicks": r.4,
        "max_clicks": r.5,
        "expires_at": to_iso8601_opt(r.6),
        "enabled": r.7,
        "created_at": to_iso8601(r.8),
        "updated_at": to_iso8601(r.9),
    })
}

#[derive(Debug, Deserialize)]
struct ShortLinkCreate {
    code: Option<String>,
    target_url: String,
    #[serde(default)]
    title: String,
    max_clicks: Option<i32>,
    expires_at: Option<String>,
    #[serde(default = "default_true")]
    enabled: bool,
}

#[derive(Debug, Deserialize)]
struct ShortLinkUpdate {
    code: Option<String>,
    target_url: Option<String>,
    title: Option<String>,
    max_clicks: Option<i32>,
    clear_max_clicks: Option<bool>,
    expires_at: Option<String>,
    clear_expires_at: Option<bool>,
    enabled: Option<bool>,
}

fn default_true() -> bool {
    true
}

pub fn router() -> Router<Arc<AppState>> {
    Router::new()
        .route("/platform/shortlinks", get(list_links).post(create_link))
        .route(
            "/platform/shortlinks/{id}",
            put(update_link).delete(delete_link),
        )
}

pub(crate) fn public_router() -> Router<Arc<AppState>> {
    Router::new().route("/go/{code}", get(redirect_shortlink))
}

async fn list_links(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
    Query(raw): Query<RawPageQuery>,
) -> Result<Json<Value>, ApiError> {
    let paged = raw.page.is_some() || raw.page_size.is_some();
    let params = PageParams::from_raw(&raw)?;
    let rows: Vec<ShortLinkRow> = sqlx::query_as(
        "SELECT id, code, target_url, title, clicks, max_clicks, expires_at, enabled, created_at, updated_at \
         FROM platform_short_links ORDER BY id DESC LIMIT ? OFFSET ?",
    )
    .bind(if paged {params.page_size} else {500})
    .bind(params.offset())
    .fetch_all(&state.db)
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?;

    let items: Vec<Value> = rows.into_iter().map(row_to_json).collect();
    if paged {
        let total = sqlx::query_scalar("SELECT COUNT(*) FROM platform_short_links")
            .fetch_one(&state.db)
            .await?;
        return Ok(page_response(items, total, &params));
    }
    Ok(ok(items))
}

async fn create_link(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
    Json(body): Json<ShortLinkCreate>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let target_url = validate_target_url(&body.target_url)?;
    let code = match body
        .code
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(c) => {
            if !is_valid_code(c) {
                return Err(ApiError::param_invalid(
                    "短码仅允许字母、数字、- 和 _，长度 2–32",
                ));
            }
            c.to_string()
        }
        None => random_code(6),
    };
    let expires_at = parse_optional_dt(&body.expires_at)?;
    if let Some(mc) = body.max_clicks {
        if mc < 1 {
            return Err(ApiError::param_invalid("最大点击次数必须 >= 1"));
        }
    }
    let now = Utc::now().naive_utc();
    let title: String = body.title.trim().chars().take(120).collect();

    let res = sqlx::query(
        "INSERT INTO platform_short_links \
         (code, target_url, title, clicks, max_clicks, expires_at, enabled, created_at, updated_at) \
         VALUES (?, ?, ?, 0, ?, ?, ?, ?, ?)",
    )
    .bind(&code)
    .bind(&target_url)
    .bind(&title)
    .bind(body.max_clicks)
    .bind(expires_at)
    .bind(body.enabled)
    .bind(now)
    .bind(now)
    .execute(&state.db)
    .await
    .map_err(|e| {
        if e.to_string().contains("Duplicate") {
            ApiError::conflict(format!("短码「{code}」已存在"))
        } else {
            ApiError::internal(e.to_string())
        }
    })?;

    let id = res.last_insert_id() as i64;
    Ok((
        StatusCode::CREATED,
        ok(row_to_json((
            id,
            code,
            target_url,
            title,
            0,
            body.max_clicks,
            expires_at,
            body.enabled,
            now,
            now,
        ))),
    ))
}

async fn update_link(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
    Path(id): Path<i64>,
    Json(body): Json<ShortLinkUpdate>,
) -> Result<Json<Value>, ApiError> {
    let existing: Option<ShortLinkRow> = sqlx::query_as(
        "SELECT id, code, target_url, title, clicks, max_clicks, expires_at, enabled, created_at, updated_at \
         FROM platform_short_links WHERE id = ? LIMIT 1",
    )
    .bind(id)
    .fetch_optional(&state.db)
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?;

    let Some(mut row) = existing else {
        return Err(ApiError::not_found("短链接不存在"));
    };

    if let Some(c) = body.code {
        let trimmed = c.trim();
        if !is_valid_code(trimmed) {
            return Err(ApiError::param_invalid("短码格式无效"));
        }
        row.1 = trimmed.to_string();
    }
    if let Some(u) = body.target_url {
        row.2 = validate_target_url(&u)?;
    }
    if let Some(t) = body.title {
        row.3 = t.trim().chars().take(120).collect();
    }
    if body.clear_max_clicks.unwrap_or(false) {
        row.5 = None;
    } else if let Some(mc) = body.max_clicks {
        if mc < 1 {
            return Err(ApiError::param_invalid("最大点击次数必须 >= 1"));
        }
        row.5 = Some(mc);
    }
    if body.clear_expires_at.unwrap_or(false) {
        row.6 = None;
    } else if body.expires_at.is_some() {
        row.6 = parse_optional_dt(&body.expires_at)?;
    }
    if let Some(en) = body.enabled {
        row.7 = en;
    }
    row.9 = Utc::now().naive_utc();

    sqlx::query(
        "UPDATE platform_short_links \
         SET code = ?, target_url = ?, title = ?, max_clicks = ?, expires_at = ?, enabled = ?, updated_at = ? \
         WHERE id = ?",
    )
    .bind(&row.1)
    .bind(&row.2)
    .bind(&row.3)
    .bind(row.5)
    .bind(row.6)
    .bind(row.7)
    .bind(row.9)
    .bind(id)
    .execute(&state.db)
    .await
    .map_err(|e| {
        if e.to_string().contains("Duplicate") {
            ApiError::conflict(format!("短码「{}」已存在", row.1))
        } else {
            ApiError::internal(e.to_string())
        }
    })?;

    Ok(ok(row_to_json(row)))
}

async fn delete_link(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
    Path(id): Path<i64>,
) -> Result<Json<Value>, ApiError> {
    let res = sqlx::query("DELETE FROM platform_short_links WHERE id = ?")
        .bind(id)
        .execute(&state.db)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    if res.rows_affected() == 0 {
        return Err(ApiError::not_found("短链接不存在"));
    }
    Ok(ok(json!({ "deleted_id": id })))
}

fn preview(method: &axum::http::Method, headers: &axum::http::HeaderMap) -> bool {
    static AGENTS: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(&format!(
            "(?i){}|Googlebot|Bingbot|Baiduspider|Applebot|YandexBot|DuckDuckBot",
            include_str!("../preview-agents.txt").trim()
        ))
        .unwrap()
    });
    method == axum::http::Method::HEAD
        || headers
            .get(header::USER_AGENT)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|ua| AGENTS.is_match(ua))
        || ["purpose", "sec-purpose", "x-purpose", "x-moz"]
            .iter()
            .any(|name| {
                headers
                    .get(*name)
                    .and_then(|h| h.to_str().ok())
                    .is_some_and(|v| {
                        v.split([';', ',', ' ']).any(|s| {
                            s.eq_ignore_ascii_case("prefetch")
                                || s.eq_ignore_ascii_case("prerender")
                                || s.eq_ignore_ascii_case("preview")
                        })
                    })
            })
}

// Keep a fixed set of source categories. Never store the raw Referer or User-Agent.
fn source(headers: &axum::http::HeaderMap, domain: &str) -> &'static str {
    let ua = headers
        .get(header::USER_AGENT)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if ua.contains("micromessenger") || ua.contains("wechat") || ua.contains("weixin") {
        return "wechat";
    }
    if ua.contains("qq/") || ua.contains("qqshare") {
        return "qq";
    }
    let Some(referer) = headers
        .get(header::REFERER)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| reqwest::Url::parse(s).ok())
    else {
        return "direct";
    };
    let host = referer.host_str().unwrap_or_default();
    let matches =
        |site: &str| host == site || host.strip_suffix(site).is_some_and(|s| s.ends_with('.'));
    if matches(domain.trim_start_matches("www.")) {
        "site"
    } else if ["google.com", "baidu.com", "bing.com", "sogou.com"]
        .into_iter()
        .any(matches)
    {
        "search"
    } else {
        "external"
    }
}

async fn redirect_shortlink(
    State(state): State<Arc<AppState>>,
    Path(code): Path<String>,
    method: axum::http::Method,
    headers: axum::http::HeaderMap,
) -> Result<Response, ApiError> {
    if !is_valid_code(&code) {
        return Err(ApiError::not_found("短链接不存在"));
    }
    let mut tx = state.db.begin().await?;
    let (id,target,enabled,expired,full):(i64,String,bool,bool,bool)=sqlx::query_as(
        "SELECT id,target_url,enabled,expires_at IS NOT NULL AND expires_at<=UTC_TIMESTAMP(),max_clicks IS NOT NULL AND clicks>=max_clicks FROM platform_short_links WHERE code=? FOR UPDATE"
    ).bind(code).fetch_optional(&mut *tx).await?.ok_or_else(||ApiError::not_found("短链接不存在"))?;
    let (event, mut resp) = if !enabled {
        (
            "disabled",
            ApiError::not_found("短链接已停用").into_response(),
        )
    } else if expired {
        (
            "expired",
            ApiError::not_found("短链接已过期").into_response(),
        )
    } else if full {
        (
            "limit",
            ApiError::not_found("短链接已达到最大访问次数").into_response(),
        )
    } else if preview(&method, &headers) {
        ("preview", StatusCode::NO_CONTENT.into_response())
    } else {
        let url = reqwest::Url::parse(&validate_target_url(&target)?)
            .map_err(|_| ApiError::param_invalid("目标地址无效"))?;
        let location = header::HeaderValue::from_str(if target.is_ascii() {
            &target
        } else {
            url.as_str()
        })
        .map_err(|_| ApiError::param_invalid("目标地址无效"))?;
        let updated=sqlx::query("UPDATE platform_short_links SET clicks=clicks+1 WHERE id=? AND enabled=1 AND (max_clicks IS NULL OR clicks<max_clicks) AND (expires_at IS NULL OR expires_at>UTC_TIMESTAMP())").bind(id).execute(&mut *tx).await?;
        if updated.rows_affected() != 1 {
            return Err(ApiError::not_found("短链接已失效"));
        }
        let mut resp = StatusCode::FOUND.into_response();
        resp.headers_mut().insert(header::LOCATION, location);
        ("visit", resp)
    };
    sqlx::query("INSERT INTO link_stats(day_utc,link_id,outcome,source,hits) VALUES(UTC_DATE(),?,?,?,1) ON DUPLICATE KEY UPDATE hits=hits+1")
        .bind(id).bind(event).bind(source(&headers,&state.config.site_domain)).execute(&mut *tx).await?;
    tx.commit().await?;
    resp.headers_mut().insert(
        header::CACHE_CONTROL,
        header::HeaderValue::from_static("no-store"),
    );
    Ok(resp)
}
