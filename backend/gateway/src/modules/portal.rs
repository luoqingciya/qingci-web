use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::{get, post, put};
use axum::{Json, Router};
use chrono::{NaiveDateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::auth::{AuthUser, OptionalAuthUser};
use crate::response::{ok, to_iso8601, to_iso8601_opt, ApiError};
use crate::AppState;

const MODULES_KV_KEY: &str = "platform_modules";

type PortalRow = (
    i64,
    String,
    String,
    String,
    String,
    String,
    String,
    bool,
    String,
    String,
    Option<i32>,
    Option<NaiveDateTime>,
    i32,
    bool,
    NaiveDateTime,
    NaiveDateTime,
);

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlatformModules {
    #[serde(default = "default_home_mode")]
    pub home_mode: String,
    #[serde(default = "default_true")]
    pub enable_blog: bool,
    #[serde(default = "default_true")]
    pub enable_share: bool,
    #[serde(default = "default_true")]
    pub enable_exam: bool,
    #[serde(default = "default_true")]
    pub enable_portal: bool,
    #[serde(default = "default_true")]
    pub enable_tools: bool,
    #[serde(default = "default_true")]
    pub enable_sites: bool,
}

impl Default for PlatformModules {
    fn default() -> Self {
        Self {
            home_mode: "classic".to_string(),
            enable_blog: true,
            enable_share: true,
            enable_exam: true,
            enable_portal: true,
            enable_tools: true,
            enable_sites: true,
        }
    }
}

fn default_home_mode() -> String {
    "classic".to_string()
}

fn default_true() -> bool {
    true
}

fn default_category() -> String {
    "常用服务".to_string()
}

fn default_icon() -> String {
    "globe".to_string()
}

fn default_visibility() -> String {
    "public".to_string()
}

fn row_to_json(r: PortalRow) -> Value {
    json!({
        "id": r.0,
        "name": r.1,
        "description": r.2,
        "url": r.3,
        "icon": r.4,
        "category": r.5,
        "visibility": r.6,
        "open_in_new_tab": r.7,
        "health_check_url": r.8,
        "health_status": r.9,
        "health_latency_ms": r.10,
        "last_checked_at": to_iso8601_opt(r.11),
        "sort_order": r.12,
        "enabled": r.13,
        "created_at": to_iso8601(r.14),
        "updated_at": to_iso8601(r.15),
    })
}

fn validate_url(url: &str) -> Result<String, ApiError> {
    let trimmed = url.trim();
    if trimmed.is_empty() || trimmed.len() > 1000 {
        return Err(ApiError::param_invalid("URL 不能为空"));
    }
    let local = trimmed.starts_with('/') && !trimmed.starts_with("//");
    let external = trimmed.split_once("://").is_some_and(|(scheme, rest)| {
        matches!(scheme.to_ascii_lowercase().as_str(), "http" | "https")
            && !rest.starts_with('/')
            && reqwest::Url::parse(trimmed).is_ok_and(|url| url.has_host())
    });
    if trimmed.contains('\\') || trimmed.chars().any(char::is_control) || !(local || external) {
        return Err(ApiError::param_invalid(
            "请填写完整的 http(s) 网址，或以单个 / 开头的站内路径",
        ));
    }
    Ok(trimmed.to_string())
}

#[derive(Debug, Deserialize)]
struct PortalItemCreate {
    name: String,
    #[serde(default)]
    description: String,
    url: String,
    #[serde(default = "default_icon")]
    icon: String,
    #[serde(default = "default_category")]
    category: String,
    #[serde(default = "default_visibility")]
    visibility: String,
    #[serde(default = "default_true")]
    open_in_new_tab: bool,
    #[serde(default)]
    health_check_url: String,
    #[serde(default)]
    sort_order: i32,
    #[serde(default = "default_true")]
    enabled: bool,
}

#[derive(Debug, Deserialize)]
struct PortalItemUpdate {
    name: Option<String>,
    description: Option<String>,
    url: Option<String>,
    icon: Option<String>,
    category: Option<String>,
    visibility: Option<String>,
    open_in_new_tab: Option<bool>,
    health_check_url: Option<String>,
    sort_order: Option<i32>,
    enabled: Option<bool>,
}

pub fn router() -> Router<Arc<AppState>> {
    Router::new()
        .route("/platform/portal", get(get_portal_public))
        .route(
            "/platform/portal/items",
            get(list_items_admin).post(create_item),
        )
        .route(
            "/platform/portal/items/{id}",
            put(update_item).delete(delete_item),
        )
        .route("/platform/portal/sync-services", post(sync_services))
        .route("/platform/modules", get(get_modules).put(update_modules))
}

async fn get_portal_public(
    OptionalAuthUser(user): OptionalAuthUser,
    State(state): State<Arc<AppState>>,
) -> Result<Json<Value>, ApiError> {
    let is_admin = user.is_some();
    let rows: Vec<PortalRow> = if is_admin {
        sqlx::query_as(
            "SELECT id, name, description, url, icon, category, visibility, open_in_new_tab, \
             health_check_url, health_status, health_latency_ms, last_checked_at, sort_order, enabled, created_at, updated_at \
             FROM platform_portal_items WHERE enabled = 1 \
             ORDER BY sort_order ASC, id ASC",
        )
        .fetch_all(&state.db)
        .await
    } else {
        sqlx::query_as(
            "SELECT id, name, description, url, icon, category, visibility, open_in_new_tab, \
             health_check_url, health_status, health_latency_ms, last_checked_at, sort_order, enabled, created_at, updated_at \
             FROM platform_portal_items WHERE enabled = 1 AND visibility = 'public' \
             ORDER BY sort_order ASC, id ASC",
        )
        .fetch_all(&state.db)
        .await
    }
    .map_err(|e| ApiError::internal(e.to_string()))?;

    let items: Vec<Value> = rows.into_iter().map(row_to_json).collect();
    Ok(ok(json!({
        "authenticated": is_admin,
        "items": items,
    })))
}

async fn list_items_admin(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Result<Json<Value>, ApiError> {
    let rows: Vec<PortalRow> = sqlx::query_as(
        "SELECT id, name, description, url, icon, category, visibility, open_in_new_tab, \
         health_check_url, health_status, health_latency_ms, last_checked_at, sort_order, enabled, created_at, updated_at \
         FROM platform_portal_items ORDER BY sort_order ASC, id ASC",
    )
    .fetch_all(&state.db)
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?;
    let items: Vec<Value> = rows.into_iter().map(row_to_json).collect();
    Ok(ok(items))
}

async fn create_item(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
    Json(body): Json<PortalItemCreate>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let name: String = body.name.trim().chars().take(80).collect();
    if name.is_empty() {
        return Err(ApiError::param_invalid("名称不能为空"));
    }
    let url = validate_url(&body.url)?;
    let visibility = if body.visibility == "admin" {
        "admin".to_string()
    } else {
        "public".to_string()
    };
    let description: String = body.description.trim().chars().take(255).collect();
    let icon: String = body.icon.trim().chars().take(32).collect();
    let category: String = body.category.trim().chars().take(40).collect();
    let category = if category.is_empty() {
        default_category()
    } else {
        category
    };
    let hc_url: String = body.health_check_url.trim().chars().take(500).collect();
    let now = Utc::now().naive_utc();

    let res = sqlx::query(
        "INSERT INTO platform_portal_items \
         (name, description, url, icon, category, visibility, open_in_new_tab, health_check_url, \
          health_status, health_latency_ms, last_checked_at, sort_order, enabled, created_at, updated_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, 'unknown', NULL, NULL, ?, ?, ?, ?)",
    )
    .bind(&name)
    .bind(&description)
    .bind(&url)
    .bind(&icon)
    .bind(&category)
    .bind(&visibility)
    .bind(body.open_in_new_tab)
    .bind(&hc_url)
    .bind(body.sort_order)
    .bind(body.enabled)
    .bind(now)
    .bind(now)
    .execute(&state.db)
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?;

    let row: PortalRow = (
        res.last_insert_id() as i64,
        name,
        description,
        url,
        icon,
        category,
        visibility,
        body.open_in_new_tab,
        hc_url,
        "unknown".to_string(),
        None,
        None,
        body.sort_order,
        body.enabled,
        now,
        now,
    );
    Ok((StatusCode::CREATED, ok(row_to_json(row))))
}

async fn update_item(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
    Path(id): Path<i64>,
    Json(body): Json<PortalItemUpdate>,
) -> Result<Json<Value>, ApiError> {
    let existing: Option<PortalRow> = sqlx::query_as(
        "SELECT id, name, description, url, icon, category, visibility, open_in_new_tab, \
         health_check_url, health_status, health_latency_ms, last_checked_at, sort_order, enabled, created_at, updated_at \
         FROM platform_portal_items WHERE id = ? LIMIT 1",
    )
    .bind(id)
    .fetch_optional(&state.db)
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?;
    let Some(mut r) = existing else {
        return Err(ApiError::not_found("导航项不存在"));
    };

    if let Some(v) = body.name {
        let trimmed: String = v.trim().chars().take(80).collect();
        if trimmed.is_empty() {
            return Err(ApiError::param_invalid("名称不能为空"));
        }
        r.1 = trimmed;
    }
    if let Some(v) = body.description {
        r.2 = v.trim().chars().take(255).collect();
    }
    if let Some(v) = body.url {
        r.3 = validate_url(&v)?;
    }
    if let Some(v) = body.icon {
        r.4 = v.trim().chars().take(32).collect();
    }
    if let Some(v) = body.category {
        let c: String = v.trim().chars().take(40).collect();
        if !c.is_empty() {
            r.5 = c;
        }
    }
    if let Some(v) = body.visibility {
        r.6 = if v == "admin" {
            "admin".to_string()
        } else {
            "public".to_string()
        };
    }
    if let Some(v) = body.open_in_new_tab {
        r.7 = v;
    }
    if let Some(v) = body.health_check_url {
        r.8 = v.trim().chars().take(500).collect();
    }
    if let Some(v) = body.sort_order {
        r.12 = v;
    }
    if let Some(v) = body.enabled {
        r.13 = v;
    }
    r.15 = Utc::now().naive_utc();

    sqlx::query(
        "UPDATE platform_portal_items \
         SET name=?, description=?, url=?, icon=?, category=?, visibility=?, open_in_new_tab=?, \
         health_check_url=?, sort_order=?, enabled=?, updated_at=? WHERE id=?",
    )
    .bind(&r.1)
    .bind(&r.2)
    .bind(&r.3)
    .bind(&r.4)
    .bind(&r.5)
    .bind(&r.6)
    .bind(r.7)
    .bind(&r.8)
    .bind(r.12)
    .bind(r.13)
    .bind(r.15)
    .bind(id)
    .execute(&state.db)
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?;

    Ok(ok(row_to_json(r)))
}

async fn delete_item(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
    Path(id): Path<i64>,
) -> Result<Json<Value>, ApiError> {
    let res = sqlx::query("DELETE FROM platform_portal_items WHERE id = ?")
        .bind(id)
        .execute(&state.db)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    if res.rows_affected() == 0 {
        return Err(ApiError::not_found("导航项不存在"));
    }
    Ok(ok(json!({ "deleted_id": id })))
}

/// 一键同步已启用的静态站点与反向代理规则到导航门户（跳过已存在的 URL）。
async fn sync_services(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Result<Json<Value>, ApiError> {
    let existing_urls: Vec<(String,)> = sqlx::query_as("SELECT url FROM platform_portal_items")
        .fetch_all(&state.db)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    let mut known: std::collections::HashSet<String> =
        existing_urls.into_iter().map(|t| t.0).collect();

    let now = Utc::now().naive_utc();
    let mut added = 0i64;

    #[derive(sqlx::FromRow)]
    struct PortalSite {
        name: String,
        slug: String,
        domain: Option<String>,
        mount_mode: String,
        require_auth: bool,
    }
    let sites = sqlx::query_as::<_, PortalSite>(
        "SELECT name, slug, domain, mount_mode, require_auth FROM platform_static_sites WHERE enabled = 1",
    )
    .fetch_all(&state.db)
    .await?;

    for site in sites {
        let Some(url) =
            super::sites::portal_url(&site.slug, &site.mount_mode, site.domain.as_deref())
        else {
            continue;
        };
        if known.contains(&url) {
            continue;
        }
        let vis = if site.require_auth { "admin" } else { "public" };
        let res = sqlx::query(
            "INSERT INTO platform_portal_items \
             (name, description, url, icon, category, visibility, open_in_new_tab, health_check_url, \
              health_status, sort_order, enabled, created_at, updated_at) \
             VALUES (?, '托管静态网站', ?, 'layout', '静态站点', ?, 1, '', 'unknown', 50, 1, ?, ?)",
        )
        .bind(&site.name)
        .bind(&url)
        .bind(vis)
        .bind(now)
        .bind(now)
        .execute(&state.db)
        .await;
        if res.is_ok() {
            known.insert(url);
            added += 1;
        }
    }

    let proxies: Vec<(String, String, String, bool)> = sqlx::query_as(
        "SELECT name, domain, upstream_url, require_auth FROM ops_proxy_rules WHERE enabled = 1",
    )
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

    for (name, domain, upstream, req_auth) in proxies {
        let url = format!("https://{domain}");
        if known.contains(&url) {
            continue;
        }
        let vis = if req_auth { "admin" } else { "public" };
        let res = sqlx::query(
            "INSERT INTO platform_portal_items \
             (name, description, url, icon, category, visibility, open_in_new_tab, health_check_url, \
              health_status, sort_order, enabled, created_at, updated_at) \
             VALUES (?, '反向代理服务', ?, 'server', '自建服务', ?, 1, ?, 'unknown', 60, 1, ?, ?)",
        )
        .bind(&name)
        .bind(&url)
        .bind(vis)
        .bind(&upstream)
        .bind(now)
        .bind(now)
        .execute(&state.db)
        .await;
        if res.is_ok() {
            known.insert(url);
            added += 1;
        }
    }

    Ok(ok(json!({ "added": added })))
}

async fn get_modules(State(state): State<Arc<AppState>>) -> Result<Json<Value>, ApiError> {
    Ok(ok(try_read_modules(&state).await?))
}

pub(crate) async fn try_read_modules(state: &AppState) -> Result<PlatformModules, ApiError> {
    let raw: Option<String> =
        sqlx::query_scalar("SELECT value_json FROM ops_kv_state WHERE `key` = ? LIMIT 1")
            .bind(MODULES_KV_KEY)
            .fetch_optional(&state.db)
            .await
            .map_err(|e| ApiError::internal(format!("load module settings: {e}")))?;

    // Only a missing row means the site has never configured these switches.
    raw.map(|json| serde_json::from_str(&json))
        .transpose()
        .map(Option::unwrap_or_default)
        .map_err(|e| ApiError::internal(format!("invalid module settings: {e}")))
}

async fn update_modules(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
    Json(mut body): Json<PlatformModules>,
) -> Result<Json<Value>, ApiError> {
    body.home_mode = if body.home_mode == "portal" {
        "portal".to_string()
    } else {
        "classic".to_string()
    };
    let val_json = serde_json::to_string(&body).map_err(|e| ApiError::internal(e.to_string()))?;
    let now = Utc::now().naive_utc();
    sqlx::query(
        "INSERT INTO ops_kv_state (`key`, value_json, updated_at) VALUES (?, ?, ?) \
         ON DUPLICATE KEY UPDATE value_json = VALUES(value_json), updated_at = VALUES(updated_at)",
    )
    .bind(MODULES_KV_KEY)
    .bind(&val_json)
    .bind(now)
    .execute(&state.db)
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?;

    state.startup.invalidate();
    Ok(ok(body))
}

#[cfg(test)]
mod tests {
    use super::validate_url;

    #[test]
    fn portal_links_use_absolute_web_urls_or_single_root_paths() {
        for link in [
            "/s/docs/?lang=zh#intro",
            "https://example.org/帮助",
            "HTTP://localhost:8080/",
        ] {
            assert_eq!(validate_url(link).unwrap(), link);
        }
        for link in [
            "//other.test",
            "/\\other.test",
            "/\n/other.test",
            "javascript:alert(1)",
            "https://",
            "https:///example.org",
        ] {
            assert!(validate_url(link).is_err());
        }
    }
}
