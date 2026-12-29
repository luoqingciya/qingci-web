//! Validate site settings once and persist them before rebuilding the routing map.
use super::{
    commit, internal, load_site,
    nginx::sync_sites_tsv_and_reload,
    paths::{is_safe_index_file, is_valid_slug, validate_mount},
    release_dir, site_lock, site_to_json, SiteRow, SITE_SELECT,
};
use crate::{
    auth::AuthUser,
    response::{ok, ApiError},
    AppState,
};
use axum::{
    extract::{Path as AxumPath, State},
    http::StatusCode,
    Json,
};
use chrono::Utc;
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;
use tokio::fs;

fn default_true() -> bool {
    true
}
fn default_mount() -> String {
    "both".to_string()
}
fn default_index() -> String {
    "index.html".to_string()
}

#[derive(Debug, Deserialize)]
pub(super) struct SiteCreate {
    name: String,
    slug: String,
    domain: Option<String>,
    #[serde(default = "default_mount")]
    mount_mode: String,
    #[serde(default = "default_true")]
    enabled: bool,
    #[serde(default = "default_true")]
    spa_fallback: bool,
    #[serde(default)]
    autoindex: bool,
    #[serde(default)]
    require_auth: bool,
    #[serde(default = "default_index")]
    index_file: String,
    #[serde(default = "default_true")]
    cache_assets: bool,
    #[serde(default)]
    remark: String,
}

#[derive(Debug, Deserialize)]
pub(super) struct SiteUpdate {
    name: Option<String>,
    domain: Option<String>,
    clear_domain: Option<bool>,
    mount_mode: Option<String>,
    enabled: Option<bool>,
    spa_fallback: Option<bool>,
    autoindex: Option<bool>,
    require_auth: Option<bool>,
    index_file: Option<String>,
    cache_assets: Option<bool>,
    remark: Option<String>,
}

fn normalize_domain(raw: String) -> Option<String> {
    let domain = raw.trim().to_ascii_lowercase();
    (!domain.is_empty()).then_some(domain)
}

fn valid_mode(mode: &str) -> bool {
    matches!(mode, "domain" | "subpath" | "both")
}

fn normalize_text(raw: &str, limit: usize) -> String {
    raw.trim().chars().take(limit).collect()
}

fn validate_settings(state: &AppState, row: &SiteRow) -> Result<(), ApiError> {
    validate_mount(&row.mount_mode, row.domain.as_deref())?;
    crate::git_backup::reserve(state, row.domain.as_deref())?;
    if !is_safe_index_file(&row.index_file) {
        return Err(ApiError::param_invalid("默认首页文件名无效"));
    }
    Ok(())
}

fn write_error(error: sqlx::Error, duplicate: &str) -> ApiError {
    match error {
        sqlx::Error::Database(e) if e.is_unique_violation() => ApiError::conflict(duplicate),
        other => internal(other),
    }
}

async fn reload(state: &AppState, mut value: Value) -> Json<Value> {
    value["reload_message"] = json!(sync_sites_tsv_and_reload(state).await);
    ok(value)
}

pub(super) async fn list_sites(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Result<Json<Value>, ApiError> {
    let rows: Vec<SiteRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{SITE_SELECT} ORDER BY id DESC"
    )))
    .fetch_all(&state.db)
    .await?;
    let items: Vec<Value> = rows.into_iter().map(site_to_json).collect();
    Ok(ok(items))
}

pub(super) async fn create_site(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
    Json(body): Json<SiteCreate>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let name = normalize_text(&body.name, 80);
    if name.is_empty() {
        return Err(ApiError::param_invalid("站点名称不能为空"));
    }
    let slug = body.slug.trim().to_ascii_lowercase();
    if !is_valid_slug(&slug) {
        return Err(ApiError::param_invalid(
            "站点标识仅允许小写字母、数字和短横线，且以字母或数字开头",
        ));
    }

    let now = Utc::now().naive_utc();
    let mut row = SiteRow {
        id: 0,
        name,
        slug,
        domain: body.domain.and_then(normalize_domain),
        mount_mode: if valid_mode(&body.mount_mode) {
            body.mount_mode
        } else {
            default_mount()
        },
        enabled: body.enabled,
        spa_fallback: body.spa_fallback,
        autoindex: body.autoindex,
        require_auth: body.require_auth,
        index_file: body.index_file.trim().to_owned(),
        cache_assets: body.cache_assets,
        file_count: 0,
        total_bytes: 0,
        last_deployed_at: None,
        remark: normalize_text(&body.remark, 255),
        created_at: now,
        updated_at: now,
    };
    validate_settings(&state, &row)?;
    commit(async move {
        let mut tx = state.db.begin().await?;
        let res = sqlx::query(
            "INSERT INTO platform_static_sites \
             (name, slug, domain, mount_mode, enabled, spa_fallback, autoindex, require_auth, \
              index_file, cache_assets, file_count, total_bytes, remark, created_at, updated_at) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 0, 0, ?, ?, ?)",
        )
        .bind(&row.name)
        .bind(&row.slug)
        .bind(&row.domain)
        .bind(&row.mount_mode)
        .bind(row.enabled)
        .bind(row.spa_fallback)
        .bind(row.autoindex)
        .bind(row.require_auth)
        .bind(&row.index_file)
        .bind(row.cache_assets)
        .bind(&row.remark)
        .bind(now)
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(|e| write_error(e, "站点标识或独立域名已存在"))?;
        row.id = res.last_insert_id() as i64;
        fs::create_dir_all(state.config.sites_dir.join(&row.slug))
            .await
            .map_err(internal)?;
        tx.commit().await?;
        Ok((StatusCode::CREATED, reload(&state, site_to_json(row)).await))
    })
    .await
}

impl SiteUpdate {
    fn apply(self, r: &mut SiteRow) {
        if let Some(v) = self.name {
            let name = normalize_text(&v, 80);
            if !name.is_empty() {
                r.name = name;
            }
        }
        if self.clear_domain.unwrap_or(false) {
            r.domain = None;
        } else if let Some(d) = self.domain {
            r.domain = normalize_domain(d);
        }
        if let Some(m) = self.mount_mode.filter(|m| valid_mode(m)) {
            r.mount_mode = m;
        }
        r.enabled = self.enabled.unwrap_or(r.enabled);
        r.spa_fallback = self.spa_fallback.unwrap_or(r.spa_fallback);
        r.autoindex = self.autoindex.unwrap_or(r.autoindex);
        r.require_auth = self.require_auth.unwrap_or(r.require_auth);
        r.cache_assets = self.cache_assets.unwrap_or(r.cache_assets);
        if let Some(v) = self.index_file {
            r.index_file = v.trim().to_owned();
        }
        if let Some(v) = self.remark {
            r.remark = normalize_text(&v, 255);
        }
        r.updated_at = Utc::now().naive_utc();
    }
}

pub(super) async fn update_site(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<i64>,
    Json(body): Json<SiteUpdate>,
) -> Result<Json<Value>, ApiError> {
    commit(async move {
        let _guard = site_lock(id).lock().await;
        let mut row = load_site(&state, id).await?;
        body.apply(&mut row);
        validate_settings(&state, &row)?;
        sqlx::query(
            "UPDATE platform_static_sites \
             SET name=?, domain=?, mount_mode=?, enabled=?, spa_fallback=?, autoindex=?, \
             require_auth=?, index_file=?, cache_assets=?, remark=?, updated_at=? WHERE id=?",
        )
        .bind(&row.name)
        .bind(&row.domain)
        .bind(&row.mount_mode)
        .bind(row.enabled)
        .bind(row.spa_fallback)
        .bind(row.autoindex)
        .bind(row.require_auth)
        .bind(&row.index_file)
        .bind(row.cache_assets)
        .bind(&row.remark)
        .bind(row.updated_at)
        .bind(id)
        .execute(&state.db)
        .await
        .map_err(|e| write_error(e, "独立域名已被其他站点占用"))?;
        Ok(reload(&state, site_to_json(row)).await)
    })
    .await
}

pub(super) async fn delete_site(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<i64>,
) -> Result<Json<Value>, ApiError> {
    commit(async move {
        let _guard = site_lock(id).lock().await;
        let row = load_site(&state, id).await?;

        // Keep the slug reserved while detaching the tree so a concurrent recreation never loses its files.
        let mut tx = state.db.begin().await?;
        sqlx::query("DELETE FROM platform_static_sites WHERE id = ?")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        let live = state.config.sites_dir.join(&row.slug);
        let trash = state
            .config
            .sites_dir
            .join(format!(".deleted-{id}-{}", rand::random::<u64>()));
        let moved = match fs::rename(&live, &trash).await {
            Ok(()) => true,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
            Err(e) => return Err(internal(e)),
        };
        if let Err(e) = tx.commit().await {
            if moved {
                fs::rename(&trash, &live).await.map_err(internal)?;
            }
            return Err(e.into());
        }
        for path in [trash, release_dir(&state, id)] {
            if let Err(e) = fs::remove_dir_all(path).await {
                if e.kind() != std::io::ErrorKind::NotFound {
                    tracing::warn!("清理站点 {id} 失败: {e}");
                }
            }
        }
        Ok(reload(&state, json!({"deleted_id":id})).await)
    })
    .await
}
