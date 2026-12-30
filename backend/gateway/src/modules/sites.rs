//! Static hosting. Mutations hold a site lock across filesystem and SQL changes.
//! Only committed settings are exported to the Nginx domain map.
use std::{future::Future, path::PathBuf, sync::Arc};

use axum::{
    extract::DefaultBodyLimit,
    routing::{get, post, put},
    Router,
};
use chrono::{NaiveDateTime, Utc};
use serde_json::{json, Value};

use crate::{
    response::{to_iso8601, to_iso8601_opt, ApiError},
    AppState,
};

mod admin;
mod archive;
mod files;
mod paths;
mod public;
mod publish;
mod releases;
mod tree;

use admin::{create_site, delete_site, list_sites, update_site};
use files::{delete_site_file, list_site_files, upload_single_file};
use paths::validate_mount;
use public::{serve_site_path, serve_site_root};
use releases::{deploy_archive, list_releases, restore_release};

const MAX_SITE_FILE_BYTES: usize = 50 * 1024 * 1024;
const MAX_ARCHIVE_BYTES: usize = 200 * 1024 * 1024;

pub fn router() -> Router<Arc<AppState>> {
    Router::new()
        .route("/platform/sites", get(list_sites).post(create_site))
        .route("/platform/sites/{id}", put(update_site).delete(delete_site))
        .route(
            "/platform/sites/{id}/deploy",
            post(deploy_archive).layer(DefaultBodyLimit::max(MAX_ARCHIVE_BYTES + 2 * 1024 * 1024)),
        )
        .route(
            "/platform/sites/{id}/files",
            get(list_site_files)
                .post(upload_single_file)
                .delete(delete_site_file)
                .layer(DefaultBodyLimit::max(MAX_SITE_FILE_BYTES)),
        )
        .route("/platform/sites/{id}/releases", get(list_releases))
        .route(
            "/platform/sites/{id}/releases/{version}/restore",
            post(restore_release),
        )
}

pub(crate) fn public_router() -> Router<Arc<AppState>> {
    Router::new()
        .route("/s/{slug}", get(serve_site_root))
        .route("/s/{slug}/", get(serve_site_root))
        .route("/s/{slug}/{*rest}", get(serve_site_path))
}

#[derive(Debug, Clone, sqlx::FromRow)]
struct SiteRow {
    id: i64,
    name: String,
    slug: String,
    domain: Option<String>,
    mount_mode: String,
    enabled: bool,
    spa_fallback: bool,
    autoindex: bool,
    require_auth: bool,
    index_file: String,
    cache_assets: bool,
    file_count: i32,
    total_bytes: i64,
    last_deployed_at: Option<NaiveDateTime>,
    remark: String,
    created_at: NaiveDateTime,
    updated_at: NaiveDateTime,
}

fn subpath_url(slug: &str) -> String {
    format!("/s/{slug}/")
}

// 导航只导入实际开放的入口。旧站点切换为仅子路径时，可能仍保留域名。
pub(super) fn portal_url(slug: &str, mode: &str, domain: Option<&str>) -> Option<String> {
    if !paths::is_valid_slug(slug) {
        return None;
    }
    let domain = domain.map(str::trim).filter(|d| paths::is_valid_domain(d));
    match (mode, domain) {
        ("domain" | "both", Some(host)) => Some(format!("https://{}", host.to_ascii_lowercase())),
        ("subpath" | "both", _) => Some(subpath_url(slug)),
        _ => None,
    }
}

fn site_to_json(r: SiteRow) -> Value {
    json!({
        "id": r.id,
        "name": r.name,
        "slug": r.slug,
        "subpath_url": subpath_url(&r.slug),
        "domain": r.domain,
        "mount_mode": r.mount_mode,
        "enabled": r.enabled,
        "spa_fallback": r.spa_fallback,
        "autoindex": r.autoindex,
        "require_auth": r.require_auth,
        "index_file": r.index_file,
        "cache_assets": r.cache_assets,
        "file_count": r.file_count,
        "total_bytes": r.total_bytes,
        "last_deployed_at": to_iso8601_opt(r.last_deployed_at),
        "remark": r.remark,
        "created_at": to_iso8601(r.created_at),
        "updated_at": to_iso8601(r.updated_at),
    })
}

const SITE_SELECT: &str =
    "SELECT id, name, slug, domain, mount_mode, enabled, spa_fallback, autoindex, require_auth, \
     index_file, cache_assets, file_count, total_bytes, last_deployed_at, remark, created_at, updated_at \
     FROM platform_static_sites";

async fn load_site(state: &AppState, id: i64) -> Result<SiteRow, ApiError> {
    let row: Option<SiteRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{SITE_SELECT} WHERE id = ? LIMIT 1"
    )))
    .bind(id)
    .fetch_optional(&state.db)
    .await?;
    row.ok_or_else(|| ApiError::not_found("静态站点不存在"))
}

// 旧版可能已保存「仅独立域名」但没有域名的站点。保留编辑和读取入口，
// 发布、回滚或新增文件前先要求修复配置。
async fn load_publishable_site(state: &AppState, id: i64) -> Result<SiteRow, ApiError> {
    let site = load_site(state, id).await?;
    validate_mount(&site.mount_mode, site.domain.as_deref())?;
    Ok(site)
}

// 版本目录位于站点根目录外，不经 /s/{slug} 或独立域名公开。
fn release_dir(state: &AppState, id: i64) -> PathBuf {
    state
        .config
        .sites_dir
        .join(".releases")
        .join(id.to_string())
}

fn site_lock(id: i64) -> &'static tokio::sync::Mutex<()> {
    static LOCKS: [tokio::sync::Mutex<()>; 64] = [const { tokio::sync::Mutex::const_new(()) }; 64];
    &LOCKS[id as usize % LOCKS.len()]
}

#[derive(Debug, Default, PartialEq, Eq, Clone, Copy)]
struct SiteStats {
    files: i32,
    bytes: i64,
}

impl SiteRow {
    async fn save_stats(&mut self, state: &AppState, stats: SiteStats) -> Result<(), ApiError> {
        let now = Utc::now().naive_utc();
        sqlx::query(
            "UPDATE platform_static_sites SET file_count=?, total_bytes=?, last_deployed_at=?, updated_at=? WHERE id=?",
        )
        .bind(stats.files)
        .bind(stats.bytes)
        .bind(now)
        .bind(now)
        .bind(self.id)
        .execute(&state.db)
        .await?;
        self.file_count = stats.files;
        self.total_bytes = stats.bytes;
        self.last_deployed_at = Some(now);
        self.updated_at = now;
        Ok(())
    }
}

fn internal(e: impl std::fmt::Display) -> ApiError {
    ApiError::internal(e.to_string())
}

// Once live data can change, keep the lock and complete the operation even if the client disconnects.
async fn commit<T: Send + 'static>(
    change: impl Future<Output = Result<T, ApiError>> + Send + 'static,
) -> Result<T, ApiError> {
    crate::background::spawn_write(change)
        .await
        .map_err(internal)?
}

async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, ApiError> + Send + 'static,
) -> Result<T, ApiError> {
    tokio::task::spawn_blocking(f).await.map_err(internal)?
}

#[cfg(test)]
mod tests {
    use super::portal_url;

    #[test]
    fn portal_respects_enabled_mounts_even_when_a_domain_is_still_saved() {
        let domain = Some(" Docs.Example.Org ");
        assert_eq!(
            portal_url("docs", "subpath", domain).as_deref(),
            Some("/s/docs/")
        );
        for mode in ["both", "domain"] {
            assert_eq!(
                portal_url("docs", mode, domain).as_deref(),
                Some("https://docs.example.org")
            );
        }
    }

    #[test]
    fn portal_skips_broken_domain_only_sites_and_uses_available_subpaths() {
        for domain in [None, Some(" "), Some("invalid"), Some("example.org/path")] {
            assert!(portal_url("docs", "domain", domain).is_none());
            assert_eq!(
                portal_url("docs", "both", domain).as_deref(),
                Some("/s/docs/")
            );
        }
        assert!(portal_url("../", "subpath", None).is_none());
        assert!(portal_url("docs", "unknown", None).is_none());
    }
}
