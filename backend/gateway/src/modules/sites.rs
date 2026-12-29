use std::io::{BufReader, Read, Seek};
use std::os::unix::fs::PermissionsExt;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use axum::body::Body;
use axum::extract::{DefaultBodyLimit, Multipart, Path as AxumPath, Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use chrono::{NaiveDateTime, Utc};
use flate2::read::GzDecoder;
use serde::Deserialize;
use serde_json::{json, Value};
use tempfile::NamedTempFile;
use tokio::fs;
use tokio_util::io::ReaderStream;

use super::upload;
use crate::auth::{login_redirect_url, resolve_session_user, AuthUser};
use crate::modules::gateway_rules::trigger_nginx_reload;
use crate::response::{ok, to_iso8601, to_iso8601_opt, ApiError};
use crate::AppState;

const MAX_SITE_FILE_BYTES: usize = 50 * 1024 * 1024;
const MAX_ARCHIVE_BYTES: usize = 200 * 1024 * 1024;
const MAX_UNPACKED_BYTES: u64 = 200 * 1024 * 1024;
const MAX_ARCHIVE_FILES: usize = 5000;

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

fn is_valid_slug(slug: &str) -> bool {
    let bytes = slug.as_bytes();
    (1..=63).contains(&bytes.len())
        && bytes[0].is_ascii_alphanumeric()
        && bytes
            .iter()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'-')
}

fn is_valid_domain(domain: &str) -> bool {
    domain.len() <= 253
        && domain.contains('.')
        && domain.split('.').all(|label| {
            (1..=63).contains(&label.len())
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
}

fn validate_mount(mode: &str, domain: Option<&str>) -> Result<(), ApiError> {
    match domain.filter(|d| !d.trim().is_empty()) {
        None if mode == "domain" => Err(ApiError::param_invalid("仅独立域名模式必须填写域名")),
        Some(d) if !is_valid_domain(d) => Err(ApiError::param_invalid("独立域名格式无效")),
        _ => Ok(()),
    }
}

fn is_safe_index_file(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && !name.contains('/')
        && !name.contains('\\')
        && !name.contains("..")
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-' || b == b'_')
}

fn sanitize_rel_path(raw: &str) -> Option<PathBuf> {
    let trimmed = raw.trim().replace('\\', "/");
    let stripped = trimmed.trim_start_matches('/');
    if stripped.is_empty() {
        return None;
    }
    let mut out = PathBuf::new();
    for comp in Path::new(stripped).components() {
        match comp {
            Component::Normal(seg) => {
                let s = seg.to_str()?;
                if s.is_empty() || s.contains('\0') {
                    return None;
                }
                out.push(s);
            }
            Component::CurDir => continue,
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    if out.as_os_str().is_empty() {
        None
    } else {
        Some(out)
    }
}

fn strip_first_component(p: &Path) -> Option<PathBuf> {
    let mut comps = p.components();
    comps.next()?;
    let rest: PathBuf = comps.collect();
    if rest.as_os_str().is_empty() {
        None
    } else {
        Some(rest)
    }
}

fn site_to_json(r: SiteRow) -> Value {
    json!({
        "id": r.id,
        "name": r.name,
        "slug": r.slug,
        "subpath_url": format!("/s/{}/", r.slug),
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
struct SiteCreate {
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
struct SiteUpdate {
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

#[derive(Debug, Deserialize, Default)]
struct FilePathQuery {
    path: Option<String>,
}

const SITE_SELECT: &str =
    "SELECT id, name, slug, domain, mount_mode, enabled, spa_fallback, autoindex, require_auth, \
     index_file, cache_assets, file_count, total_bytes, last_deployed_at, remark, created_at, updated_at \
     FROM platform_static_sites";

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

async fn sync_sites_tsv_and_reload(state: &AppState) -> String {
    #[derive(sqlx::FromRow)]
    struct SiteTsvRow {
        slug: String,
        domain: Option<String>,
        mount_mode: String,
        spa_fallback: bool,
        autoindex: bool,
        require_auth: bool,
        index_file: String,
        cache_assets: bool,
    }
    let rows: Vec<SiteTsvRow> = sqlx::query_as(
        "SELECT slug, domain, mount_mode, spa_fallback, autoindex, require_auth, index_file, cache_assets \
         FROM platform_static_sites WHERE enabled = 1 ORDER BY id ASC",
    )
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

    let mut content = String::new();
    for SiteTsvRow {
        slug,
        domain: domain_opt,
        mount_mode,
        spa_fallback: spa,
        autoindex,
        require_auth: req_auth,
        index_file: idx_file,
        cache_assets,
    } in rows
    {
        let Some(domain) = domain_opt
            .map(|d| d.trim().to_ascii_lowercase())
            .filter(|d| !d.is_empty())
        else {
            continue;
        };
        if mount_mode == "subpath" {
            continue;
        }
        if !is_valid_slug(&slug) || !is_valid_domain(&domain) || !is_safe_index_file(&idx_file) {
            continue;
        }
        content.push_str(&format!(
            "{slug}|{domain}|{}|{}|{}|{idx_file}|{}\n",
            if spa { 1 } else { 0 },
            if autoindex { 1 } else { 0 },
            if req_auth { 1 } else { 0 },
            if cache_assets { 1 } else { 0 },
        ));
    }

    let _ = tokio::fs::create_dir_all(&state.config.cert_dir).await;
    let path = state.config.cert_dir.join(".static-sites.tsv");
    if let Err(e) = tokio::fs::write(&path, content.as_bytes()).await {
        return format!("写入 .static-sites.tsv 失败: {e}");
    }
    trigger_nginx_reload(state).await
}

fn dir_stats_sync(root: &Path) -> (i32, i64) {
    let mut count = 0i32;
    let mut bytes = 0i64;
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if meta.is_dir() {
                stack.push(entry.path());
            } else if meta.is_file() {
                count += 1;
                bytes += meta.len() as i64;
            }
        }
    }
    (count, bytes)
}

async fn load_site(state: &AppState, id: i64) -> Result<SiteRow, ApiError> {
    let row: Option<SiteRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{SITE_SELECT} WHERE id = ? LIMIT 1"
    )))
    .bind(id)
    .fetch_optional(&state.db)
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?;
    row.ok_or_else(|| ApiError::not_found("静态站点不存在"))
}

// 旧版可能已保存「仅独立域名」但没有域名的站点。保留编辑和读取入口，
// 发布、回滚或新增文件前先要求修复配置。
async fn load_publishable_site(state: &AppState, id: i64) -> Result<SiteRow, ApiError> {
    let site = load_site(state, id).await?;
    validate_mount(&site.mount_mode, site.domain.as_deref())?;
    Ok(site)
}

async fn list_sites(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Result<Json<Value>, ApiError> {
    let rows: Vec<SiteRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{SITE_SELECT} ORDER BY id DESC"
    )))
    .fetch_all(&state.db)
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?;
    let items: Vec<Value> = rows.into_iter().map(site_to_json).collect();
    Ok(ok(items))
}

async fn create_site(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
    Json(body): Json<SiteCreate>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let name: String = body.name.trim().chars().take(80).collect();
    if name.is_empty() {
        return Err(ApiError::param_invalid("站点名称不能为空"));
    }
    let slug = body.slug.trim().to_ascii_lowercase();
    if !is_valid_slug(&slug) {
        return Err(ApiError::param_invalid(
            "站点标识仅允许小写字母、数字和短横线，且以字母或数字开头",
        ));
    }
    let domain = body
        .domain
        .as_deref()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty());
    let mount_mode = match body.mount_mode.as_str() {
        "domain" | "subpath" | "both" => body.mount_mode,
        _ => "both".to_string(),
    };
    validate_mount(&mount_mode, domain.as_deref())?;
    crate::git_backup::reserve(&state, domain.as_deref())?;
    let index_file = body.index_file.trim().to_string();
    if !is_safe_index_file(&index_file) {
        return Err(ApiError::param_invalid("默认首页文件名无效"));
    }
    let remark: String = body.remark.trim().chars().take(255).collect();
    let now = Utc::now().naive_utc();

    let res = sqlx::query(
        "INSERT INTO platform_static_sites \
         (name, slug, domain, mount_mode, enabled, spa_fallback, autoindex, require_auth, \
          index_file, cache_assets, file_count, total_bytes, remark, created_at, updated_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 0, 0, ?, ?, ?)",
    )
    .bind(&name)
    .bind(&slug)
    .bind(&domain)
    .bind(&mount_mode)
    .bind(body.enabled)
    .bind(body.spa_fallback)
    .bind(body.autoindex)
    .bind(body.require_auth)
    .bind(&index_file)
    .bind(body.cache_assets)
    .bind(&remark)
    .bind(now)
    .bind(now)
    .execute(&state.db)
    .await
    .map_err(|e| {
        if e.to_string().contains("Duplicate") {
            ApiError::conflict("站点标识或独立域名已存在")
        } else {
            ApiError::internal(e.to_string())
        }
    })?;

    let site_dir = state.config.sites_dir.join(&slug);
    let _ = fs::create_dir_all(&site_dir).await;
    let reload_msg = sync_sites_tsv_and_reload(&state).await;

    let mut val = site_to_json(SiteRow {
        id: res.last_insert_id() as i64,
        name,
        slug,
        domain,
        mount_mode,
        enabled: body.enabled,
        spa_fallback: body.spa_fallback,
        autoindex: body.autoindex,
        require_auth: body.require_auth,
        index_file,
        cache_assets: body.cache_assets,
        file_count: 0,
        total_bytes: 0,
        last_deployed_at: None,
        remark,
        created_at: now,
        updated_at: now,
    });
    if let Some(obj) = val.as_object_mut() {
        obj.insert("reload_message".to_string(), json!(reload_msg));
    }
    Ok((StatusCode::CREATED, ok(val)))
}

async fn update_site(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<i64>,
    Json(body): Json<SiteUpdate>,
) -> Result<Json<Value>, ApiError> {
    let _guard = site_lock(id).lock().await;
    let mut r = load_site(&state, id).await?;
    if let Some(v) = body.name {
        let trimmed: String = v.trim().chars().take(80).collect();
        if !trimmed.is_empty() {
            r.name = trimmed;
        }
    }
    if body.clear_domain.unwrap_or(false) {
        r.domain = None;
    } else if let Some(d) = body.domain {
        let trimmed = d.trim().to_ascii_lowercase();
        if trimmed.is_empty() {
            r.domain = None;
        } else {
            r.domain = Some(trimmed);
        }
    }
    if let Some(m) = body.mount_mode {
        if matches!(m.as_str(), "domain" | "subpath" | "both") {
            r.mount_mode = m;
        }
    }
    validate_mount(&r.mount_mode, r.domain.as_deref())?;
    crate::git_backup::reserve(&state, r.domain.as_deref())?;
    if let Some(v) = body.enabled {
        r.enabled = v;
    }
    if let Some(v) = body.spa_fallback {
        r.spa_fallback = v;
    }
    if let Some(v) = body.autoindex {
        r.autoindex = v;
    }
    if let Some(v) = body.require_auth {
        r.require_auth = v;
    }
    if let Some(v) = body.index_file {
        let idx = v.trim().to_string();
        if !is_safe_index_file(&idx) {
            return Err(ApiError::param_invalid("默认首页文件名无效"));
        }
        r.index_file = idx;
    }
    if let Some(v) = body.cache_assets {
        r.cache_assets = v;
    }
    if let Some(v) = body.remark {
        r.remark = v.trim().chars().take(255).collect();
    }
    r.updated_at = Utc::now().naive_utc();

    sqlx::query(
        "UPDATE platform_static_sites \
         SET name=?, domain=?, mount_mode=?, enabled=?, spa_fallback=?, autoindex=?, require_auth=?, \
         index_file=?, cache_assets=?, remark=?, updated_at=? WHERE id=?",
    )
    .bind(&r.name)
    .bind(&r.domain)
    .bind(&r.mount_mode)
    .bind(r.enabled)
    .bind(r.spa_fallback)
    .bind(r.autoindex)
    .bind(r.require_auth)
    .bind(&r.index_file)
    .bind(r.cache_assets)
    .bind(&r.remark)
    .bind(r.updated_at)
    .bind(id)
    .execute(&state.db)
    .await
    .map_err(|e| {
        if e.to_string().contains("Duplicate") {
            ApiError::conflict("独立域名已被其他站点占用")
        } else {
            ApiError::internal(e.to_string())
        }
    })?;

    let reload_msg = sync_sites_tsv_and_reload(&state).await;
    let mut val = site_to_json(r);
    if let Some(obj) = val.as_object_mut() {
        obj.insert("reload_message".to_string(), json!(reload_msg));
    }
    Ok(ok(val))
}

async fn delete_site(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<i64>,
) -> Result<Json<Value>, ApiError> {
    let _guard = site_lock(id).lock().await;
    let row = load_site(&state, id).await?;
    sqlx::query("DELETE FROM platform_static_sites WHERE id = ?")
        .bind(id)
        .execute(&state.db)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    let site_dir = state.config.sites_dir.join(&row.slug);
    let _ = fs::remove_dir_all(&site_dir).await;
    let _ = fs::remove_dir_all(release_dir(&state, id)).await;
    let reload_msg = sync_sites_tsv_and_reload(&state).await;
    Ok(ok(
        json!({ "deleted_id": id, "reload_message": reload_msg }),
    ))
}

fn unpack_zip_sync(
    reader: impl Read + Seek,
    dest: &Path,
    strip_root: bool,
) -> Result<(usize, u64), String> {
    let mut archive = zip::ZipArchive::new(reader).map_err(|e| format!("无法解析 ZIP 包：{e}"))?;
    let mut files = 0usize;
    let mut total_bytes = 0u64;

    // 检测是否所有有效文件都位于同一顶层目录（常见 dist/ 打包）
    let mut common_root: Option<String> = None;
    if strip_root {
        let mut all_nested = true;
        for i in 0..archive.len() {
            let Ok(entry) = archive.by_index_raw(i) else {
                continue;
            };
            let raw_name = entry
                .name()
                .map_err(|_| "压缩包文件名无效")?
                .replace('\\', "/");
            let Some(rel) = sanitize_rel_path(&raw_name) else {
                return Err(format!("压缩包包含非法路径：{raw_name}"));
            };
            if rel.components().count() < 2 {
                if !entry.is_dir() {
                    all_nested = false;
                    break;
                }
                continue;
            }
            if let Some(first) = rel.components().next() {
                let fs_name = first.as_os_str().to_string_lossy().to_string();
                match &common_root {
                    None => common_root = Some(fs_name),
                    Some(prev) if prev == &fs_name => {}
                    Some(_) => {
                        all_nested = false;
                        break;
                    }
                }
            }
        }
        if !all_nested {
            common_root = None;
        }
    }
    let do_strip = strip_root && common_root.is_some();

    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| format!("读取 ZIP 条目失败：{e}"))?;
        let raw_name = entry
            .name()
            .map_err(|_| "压缩包文件名无效")?
            .replace('\\', "/");
        if raw_name.ends_with('/') || entry.is_dir() {
            continue;
        }
        // 拒绝符号链接
        if let Some(mode) = entry.unix_mode() {
            if (mode & 0o170000) == 0o120000 {
                return Err(format!("禁止压缩包包含符号链接：{raw_name}"));
            }
        }
        let Some(rel0) = sanitize_rel_path(&raw_name) else {
            return Err(format!("压缩包包含越界路径：{raw_name}"));
        };
        let rel = if do_strip {
            match strip_first_component(&rel0) {
                Some(r) => r,
                None => continue,
            }
        } else {
            rel0
        };

        files += 1;
        if files > MAX_ARCHIVE_FILES {
            return Err(format!("文件数量超过上限（{MAX_ARCHIVE_FILES}）"));
        }

        let target = dest.join(&rel);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let mut out = std::fs::File::create(&target).map_err(|e| e.to_string())?;
        let mut limited = (&mut entry).take(MAX_UNPACKED_BYTES - total_bytes + 1);
        let copied = std::io::copy(&mut limited, &mut out).map_err(|e| e.to_string())?;
        total_bytes += copied;
        if total_bytes > MAX_UNPACKED_BYTES {
            return Err("解压总大小超过 200 MB 上限".to_string());
        }
    }
    Ok((files, total_bytes))
}

fn unpack_targz_sync(
    mut reader: impl Read + Seek,
    dest: &Path,
    strip_root: bool,
) -> Result<(usize, u64), String> {
    fn collect_paths(data: impl Read) -> Result<Option<String>, String> {
        let dec = GzDecoder::new(data);
        let mut ar = tar::Archive::new(dec);
        let mut root: Option<String> = None;
        for entry in ar.entries().map_err(|e| format!("无法解析 tar.gz：{e}"))? {
            let entry = entry.map_err(|e| e.to_string())?;
            if entry.header().entry_type().is_symlink()
                || entry.header().entry_type().is_hard_link()
            {
                return Err("禁止压缩包包含符号链接或硬链接".to_string());
            }
            let p = entry.path().map_err(|e| e.to_string())?;
            let raw = p.to_string_lossy().to_string();
            let Some(rel) = sanitize_rel_path(&raw) else {
                return Err(format!("压缩包包含越界路径：{raw}"));
            };
            if entry.header().entry_type().is_dir() {
                continue;
            }
            if rel.components().count() < 2 {
                return Ok(None);
            }
            if let Some(first) = rel.components().next() {
                let s = first.as_os_str().to_string_lossy().to_string();
                match &root {
                    None => root = Some(s),
                    Some(prev) if prev == &s => {}
                    Some(_) => return Ok(None),
                }
            }
        }
        Ok(root)
    }

    let do_strip = strip_root && collect_paths(&mut reader)?.is_some();
    if strip_root {
        reader.rewind().map_err(|e| e.to_string())?;
    }
    let dec = GzDecoder::new(reader);
    let mut ar = tar::Archive::new(dec);
    let mut files = 0usize;
    let mut total_bytes = 0u64;

    for entry in ar.entries().map_err(|e| format!("无法解析 tar.gz：{e}"))? {
        let mut entry = entry.map_err(|e| e.to_string())?;
        if entry.header().entry_type().is_symlink() || entry.header().entry_type().is_hard_link() {
            return Err("禁止压缩包包含符号链接或硬链接".to_string());
        }
        if !entry.header().entry_type().is_file() {
            continue;
        }
        let raw = entry
            .path()
            .map_err(|e| e.to_string())?
            .to_string_lossy()
            .to_string();
        let Some(rel0) = sanitize_rel_path(&raw) else {
            return Err(format!("压缩包包含越界路径：{raw}"));
        };
        let rel = if do_strip {
            match strip_first_component(&rel0) {
                Some(r) => r,
                None => continue,
            }
        } else {
            rel0
        };

        files += 1;
        if files > MAX_ARCHIVE_FILES {
            return Err(format!("文件数量超过上限（{MAX_ARCHIVE_FILES}）"));
        }

        let target = dest.join(&rel);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let mut out = std::fs::File::create(&target).map_err(|e| e.to_string())?;
        let mut limited = (&mut entry).take(MAX_UNPACKED_BYTES - total_bytes + 1);
        let copied = std::io::copy(&mut limited, &mut out).map_err(|e| e.to_string())?;
        total_bytes += copied;
        if total_bytes > MAX_UNPACKED_BYTES {
            return Err("解压总大小超过 200 MB 上限".to_string());
        }
    }
    Ok((files, total_bytes))
}

async fn deploy_archive(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<i64>,
    mut multipart: Multipart,
) -> Result<Json<Value>, ApiError> {
    let guard = site_lock(id).lock().await;
    let mut row = load_publishable_site(&state, id).await?;
    let mut filename = String::new();
    let mut archive = None;
    let mut mode = "replace".to_string();
    let mut strip_root = true;

    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| ApiError::param_invalid(format!("解析表单失败：{e}")))?
    {
        match field.name().unwrap_or("") {
            "file" => {
                filename = field.file_name().unwrap_or("site.zip").to_ascii_lowercase();
                let (file, _) = upload::stage(
                    field,
                    &state.config.sites_dir,
                    MAX_ARCHIVE_BYTES,
                    "压缩包不能超过 200 MB",
                    |_| {},
                )
                .await?;
                archive = Some(file);
            }
            "mode" => {
                let m = upload::text(field).await?.trim().to_string();
                if m == "merge" || m == "replace" {
                    mode = m;
                }
            }
            "strip_root" => {
                let v = upload::text(field).await?.trim().to_ascii_lowercase();
                strip_root = !matches!(v.as_str(), "0" | "false" | "no");
            }
            _ => {}
        }
    }

    let Some(mut archive) = archive else {
        return Err(ApiError::param_invalid(
            "请上传 .zip 或 .tar.gz 压缩包（字段名 file）",
        ));
    };

    let is_zip = filename.ends_with(".zip");
    let is_tgz = filename.ends_with(".tar.gz") || filename.ends_with(".tgz");
    if !is_zip && !is_tgz {
        return Err(ApiError::param_invalid(
            "仅支持 .zip、.tar.gz 或 .tgz 静态产物包",
        ));
    }

    let root = state.config.sites_dir.clone();
    let (staging, unpacked_files, unpacked_bytes) = tokio::task::spawn_blocking(move || {
        let io = |e: std::io::Error| ApiError::internal(e.to_string());
        // 独占父目录负责清理中断的解包与合并，实际发布的目录沿用正常的站点权限。
        let staging = tempfile::Builder::new()
            .prefix(".staging-")
            .tempdir_in(root)
            .map_err(io)?;
        let dir = staging.path().join("site");
        std::fs::create_dir(&dir).map_err(io)?;
        archive.rewind().map_err(io)?;
        let reader = BufReader::new(archive);
        let (files, bytes) = if is_zip {
            unpack_zip_sync(reader, &dir, strip_root)
        } else {
            unpack_targz_sync(reader, &dir, strip_root)
        }
        .map_err(ApiError::param_invalid)?;
        if files == 0 {
            return Err(ApiError::param_invalid("压缩包没有可部署文件"));
        }
        Ok((staging, files, bytes))
    })
    .await
    .map_err(|e| ApiError::internal(e.to_string()))??;

    // 客户端断开也要完成切换或回退，避免站点刚移入历史目录就被取消。
    let row = tokio::spawn(async move {
        let _guard = guard;
        activate(
            &state,
            &mut row,
            &staging.path().join("site"),
            mode != "replace",
        )
        .await?;
        Ok::<_, ApiError>(row)
    })
    .await
    .map_err(|e| ApiError::internal(e.to_string()))??;

    Ok(ok(json!({
        "site": site_to_json(row),
        "unpacked_files": unpacked_files,
        "unpacked_bytes": unpacked_bytes,
    })))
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

fn versions(dir: &Path) -> std::io::Result<Vec<i64>> {
    let mut keys = Vec::new();
    if dir.try_exists()? {
        for entry in std::fs::read_dir(dir)? {
            let entry = entry?;
            if entry.file_type()?.is_dir() {
                if let Ok(key) = entry.file_name().to_string_lossy().parse::<i64>() {
                    keys.push(key);
                }
            }
        }
    }
    keys.sort_unstable_by(|a, b| b.cmp(a));
    Ok(keys)
}

async fn list_releases(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<i64>,
) -> Result<Json<Value>, ApiError> {
    let _guard = site_lock(id).lock().await;
    let site = load_site(&state, id).await?;
    let dir = release_dir(&state, id);
    let items = tokio::task::spawn_blocking(move || -> std::io::Result<Vec<Value>> {
        Ok(versions(&dir)?
            .into_iter()
            .take(5)
            .map(|key| {
                let (files, bytes) = dir_stats_sync(&dir.join(key.to_string()));
                json!({"version":key,"file_count":files,"total_bytes":bytes})
            })
            .collect())
    })
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?
    .map_err(|e| ApiError::internal(e.to_string()))?;
    Ok(ok(json!({"site":site_to_json(site),"items":items})))
}

async fn restore_release(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
    AxumPath((id, version)): AxumPath<(i64, i64)>,
) -> Result<Json<Value>, ApiError> {
    let _guard = site_lock(id).lock().await;
    let mut row = load_publishable_site(&state, id).await?;
    let source = release_dir(&state, id).join(version.to_string());
    if version <= 0 || !source.is_dir() || source.is_symlink() {
        return Err(ApiError::not_found("此版本不存在或已清理"));
    }
    let stage = state
        .config
        .sites_dir
        .join(format!(".restore-{id}-{}", rand::random::<u64>()));
    fs::create_dir(&stage)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    let result = async {
        copy_tree(source, stage.clone()).await?;
        activate(&state, &mut row, &stage, false).await
    }
    .await;
    let _ = fs::remove_dir_all(&stage).await;
    result?;
    Ok(ok(site_to_json(row)))
}

async fn copy_tree(src: PathBuf, dst: PathBuf) -> Result<(), ApiError> {
    tokio::task::spawn_blocking(move || copy_dir_merge(&src, &dst))
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?
        .map_err(ApiError::internal)
}

// 合并发布和回滚也先构造完整目录，失败时不在在线目录中留下部分内容。
async fn activate(
    state: &AppState,
    row: &mut SiteRow,
    stage: &Path,
    merge: bool,
) -> Result<(), ApiError> {
    let live = state.config.sites_dir.join(&row.slug);
    let history = release_dir(state, row.id);
    let io = |e: std::io::Error| ApiError::internal(e.to_string());
    fs::create_dir_all(&history).await.map_err(io)?;
    let had_old = live.try_exists().map_err(io)?;
    if had_old && merge {
        let combined = stage.with_extension("merged");
        fs::create_dir(&combined).await.map_err(io)?;
        let result = async {
            copy_tree(live.clone(), combined.clone()).await?;
            copy_tree(stage.to_owned(), combined.clone()).await?;
            fs::remove_dir_all(stage).await.map_err(io)?;
            fs::rename(&combined, stage).await.map_err(io)
        }
        .await;
        if result.is_err() {
            let _ = fs::remove_dir_all(combined).await;
        }
        result?;
    }
    let temp = stage.to_owned();
    let (count, bytes) = tokio::task::spawn_blocking(move || dir_stats_sync(&temp))
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    if count == 0 {
        return Err(ApiError::param_invalid("不能发布空目录"));
    }
    let now = Utc::now();
    let previous = history.join(now.timestamp_millis().to_string());
    if had_old {
        fs::rename(&live, &previous).await.map_err(io)?;
    }
    if let Err(e) = fs::rename(stage, &live).await {
        if had_old {
            fs::rename(&previous, &live).await.map_err(io)?;
        }
        return Err(io(e));
    }
    if let Err(e) = r_update_stats(state, row, count, bytes, now.naive_utc()).await {
        fs::rename(&live, stage).await.map_err(io)?;
        if had_old {
            fs::rename(&previous, &live).await.map_err(io)?;
        }
        return Err(e);
    }
    if had_old
        && fs::read_dir(&previous)
            .await
            .map_err(io)?
            .next_entry()
            .await
            .map_err(io)?
            .is_none()
    {
        let _ = fs::remove_dir(&previous).await;
    }
    for key in versions(&history).unwrap_or_default().into_iter().skip(5) {
        if let Err(e) = fs::remove_dir_all(history.join(key.to_string())).await {
            tracing::warn!("清理历史版本失败: {e}");
        }
    }
    Ok(())
}

fn copy_dir_merge(src: &Path, dst: &Path) -> Result<(), String> {
    let entries = std::fs::read_dir(src).map_err(|e| e.to_string())?;
    for entry in entries {
        let entry = entry.map_err(|e| e.to_string())?;
        let kind = entry.file_type().map_err(|e| e.to_string())?;
        if !kind.is_file() && !kind.is_dir() {
            return Err("站点含不支持的文件类型".into());
        }
        let from = entry.path();
        let to = dst.join(entry.file_name());
        if from.is_dir() {
            std::fs::create_dir_all(&to).map_err(|e| e.to_string())?;
            copy_dir_merge(&from, &to)?;
        } else {
            if let Some(parent) = to.parent() {
                std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            std::fs::copy(&from, &to).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

async fn r_update_stats(
    state: &AppState,
    row: &mut SiteRow,
    file_count: i32,
    total_bytes: i64,
    now: NaiveDateTime,
) -> Result<(), ApiError> {
    row.file_count = file_count;
    row.total_bytes = total_bytes;
    row.last_deployed_at = Some(now);
    row.updated_at = now;
    sqlx::query(
        "UPDATE platform_static_sites SET file_count=?, total_bytes=?, last_deployed_at=?, updated_at=? WHERE id=?",
    )
    .bind(file_count)
    .bind(total_bytes)
    .bind(now)
    .bind(now)
    .bind(row.id)
    .execute(&state.db)
    .await.map_err(|e|ApiError::internal(e.to_string()))?;
    Ok(())
}

async fn list_site_files(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<i64>,
    Query(q): Query<FilePathQuery>,
) -> Result<Json<Value>, ApiError> {
    let row = load_site(&state, id).await?;
    let site_dir = state.config.sites_dir.join(&row.slug);
    let rel = match q
        .path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "/")
    {
        Some(p) => sanitize_rel_path(p).ok_or_else(|| ApiError::param_invalid("路径无效"))?,
        None => PathBuf::new(),
    };
    let target = site_dir.join(&rel);
    if !target.exists() {
        return Ok(ok(json!({ "path": rel.to_string_lossy(), "entries": [] })));
    }
    let mut entries = Vec::new();
    let mut rd = fs::read_dir(&target)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    while let Some(entry) = rd
        .next_entry()
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?
    {
        let meta = match entry.metadata().await {
            Ok(m) => m,
            Err(_) => continue,
        };
        let name = entry.file_name().to_string_lossy().to_string();
        let entry_rel = if rel.as_os_str().is_empty() {
            name.clone()
        } else {
            format!("{}/{name}", rel.to_string_lossy().replace('\\', "/"))
        };
        entries.push(json!({
            "name": name,
            "path": entry_rel,
            "is_dir": meta.is_dir(),
            "size": if meta.is_dir() { 0 } else { meta.len() },
        }));
    }
    entries.sort_by(|a, b| {
        let ad = a["is_dir"].as_bool().unwrap_or(false);
        let bd = b["is_dir"].as_bool().unwrap_or(false);
        bd.cmp(&ad)
            .then_with(|| a["name"].as_str().cmp(&b["name"].as_str()))
    });
    Ok(ok(json!({
        "path": rel.to_string_lossy().replace('\\', "/"),
        "entries": entries,
    })))
}

fn publish_file(file: NamedTempFile, target: &Path) -> std::io::Result<()> {
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent)?;
    }
    // 临时文件默认为 0600。发布时须允许独立域名的 Nginx 进程读取。
    let mode = match std::fs::symlink_metadata(target) {
        Ok(meta) if meta.is_file() => meta.permissions().mode() & 0o777,
        Ok(_) => return Err(std::io::Error::other("目标不是普通文件")),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => 0o644,
        Err(e) => return Err(e),
    };
    file.as_file()
        .set_permissions(std::fs::Permissions::from_mode(mode))?;
    file.persist(target)?;
    Ok(())
}

async fn upload_single_file(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<i64>,
    mut multipart: Multipart,
) -> Result<Json<Value>, ApiError> {
    let guard = site_lock(id).lock().await;
    let mut row = load_publishable_site(&state, id).await?;
    let mut rel_dir = String::new();
    let mut file_name = String::new();
    let mut staged = None;

    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| ApiError::param_invalid(e.to_string()))?
    {
        match field.name().unwrap_or("") {
            "path" => rel_dir = upload::text(field).await?,
            "file" => {
                file_name = field.file_name().unwrap_or("").to_string();
                let (file, _) = upload::stage(
                    field,
                    &state.config.sites_dir,
                    MAX_SITE_FILE_BYTES,
                    "单个文件不能超过 50 MB",
                    |_| {},
                )
                .await?;
                staged = Some(file);
            }
            _ => {}
        }
    }
    let Some(file) = staged else {
        return Err(ApiError::param_invalid("请选择要上传的文件"));
    };
    let joined = if rel_dir.trim().is_empty() {
        file_name
    } else {
        format!("{}/{file_name}", rel_dir.trim().trim_matches('/'))
    };
    let rel = sanitize_rel_path(&joined).ok_or_else(|| ApiError::param_invalid("文件路径无效"))?;
    let site_dir = state.config.sites_dir.join(&row.slug);
    let target = site_dir.join(&rel);
    tokio::spawn(async move {
        let _guard = guard;
        let (file_count, total_bytes) =
            tokio::task::spawn_blocking(move || -> std::io::Result<_> {
                publish_file(file, &target)?;
                Ok(dir_stats_sync(&site_dir))
            })
            .await
            .map_err(|e| ApiError::internal(e.to_string()))?
            .map_err(|e| ApiError::internal(e.to_string()))?;
        r_update_stats(
            &state,
            &mut row,
            file_count,
            total_bytes,
            Utc::now().naive_utc(),
        )
        .await?;
        Ok(ok(json!({
            "path": rel.to_string_lossy().replace('\\', "/"),
            "file_count": file_count,
            "total_bytes": total_bytes,
        })))
    })
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?
}

async fn delete_site_file(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<i64>,
    Query(q): Query<FilePathQuery>,
) -> Result<Json<Value>, ApiError> {
    let _guard = site_lock(id).lock().await;
    let mut row = load_site(&state, id).await?;
    let rel_str = q.path.unwrap_or_default();
    let rel = sanitize_rel_path(&rel_str).ok_or_else(|| ApiError::param_invalid("路径无效"))?;
    let site_dir = state.config.sites_dir.join(&row.slug);
    let target = site_dir.join(&rel);
    if target.is_dir() {
        fs::remove_dir_all(&target)
            .await
            .map_err(|e| ApiError::internal(e.to_string()))?;
    } else if target.exists() {
        fs::remove_file(&target)
            .await
            .map_err(|e| ApiError::internal(e.to_string()))?;
    }
    let sd_clone = site_dir.clone();
    let (file_count, total_bytes) = tokio::task::spawn_blocking(move || dir_stats_sync(&sd_clone))
        .await
        .unwrap_or((0, 0));
    r_update_stats(
        &state,
        &mut row,
        file_count,
        total_bytes,
        Utc::now().naive_utc(),
    )
    .await?;
    Ok(ok(
        json!({ "deleted": rel_str, "file_count": file_count, "total_bytes": total_bytes }),
    ))
}

async fn serve_site_root(
    State(state): State<Arc<AppState>>,
    AxumPath(slug): AxumPath<String>,
    headers: HeaderMap,
) -> Response {
    serve_static(&state, &slug, "", &headers).await
}

async fn serve_site_path(
    State(state): State<Arc<AppState>>,
    AxumPath((slug, rest)): AxumPath<(String, String)>,
    headers: HeaderMap,
) -> Response {
    serve_static(&state, &slug, &rest, &headers).await
}

async fn serve_static(state: &AppState, slug: &str, rest: &str, headers: &HeaderMap) -> Response {
    if !is_valid_slug(slug) {
        return ApiError::not_found("站点不存在").into_response();
    }
    let row: Option<(String, bool, bool, bool, bool, String, bool)> = sqlx::query_as(
        "SELECT mount_mode, enabled, spa_fallback, autoindex, require_auth, index_file, cache_assets \
         FROM platform_static_sites WHERE slug = ? LIMIT 1",
    )
    .bind(slug)
    .fetch_optional(&state.db)
    .await
    .ok()
    .flatten();

    let Some((
        mount_mode,
        enabled,
        spa_fallback,
        autoindex,
        require_auth,
        index_file,
        cache_assets,
    )) = row
    else {
        return ApiError::not_found("站点不存在").into_response();
    };
    if !enabled || mount_mode == "domain" {
        return ApiError::not_found("站点未启用或仅允许独立域名访问").into_response();
    }
    if require_auth && resolve_session_user(state, headers).await.is_none() {
        let next = if rest.is_empty() {
            format!("/s/{slug}/")
        } else {
            format!("/s/{slug}/{rest}")
        };
        let loc = login_redirect_url(state, &next);
        return Response::builder()
            .status(StatusCode::FOUND)
            .header(header::LOCATION, loc)
            .body(Body::empty())
            .unwrap_or_else(|_| StatusCode::UNAUTHORIZED.into_response());
    }

    let site_dir = state.config.sites_dir.join(slug);
    let candidate = if rest.trim().is_empty() {
        site_dir.join(&index_file)
    } else {
        let Some(rel) = sanitize_rel_path(rest) else {
            return ApiError::forbidden("非法路径").into_response();
        };
        let p = site_dir.join(&rel);
        if p.is_dir() {
            let idx = p.join(&index_file);
            if idx.is_file() {
                idx
            } else if autoindex {
                return render_autoindex(&p, slug, rest).await;
            } else {
                return ApiError::not_found("目录不允许浏览").into_response();
            }
        } else {
            p
        }
    };

    let final_path = if candidate.is_file() {
        candidate
    } else if spa_fallback && site_dir.join(&index_file).is_file() {
        site_dir.join(&index_file)
    } else {
        return ApiError::not_found("文件不存在").into_response();
    };

    let Ok(file) = fs::File::open(&final_path).await else {
        return ApiError::not_found("无法读取文件").into_response();
    };
    let Ok(meta) = file.metadata().await else {
        return ApiError::not_found("无法读取文件").into_response();
    };
    let mime = mime_guess::from_path(&final_path).first_or_octet_stream();
    let is_html = mime.type_() == "text" && mime.subtype() == "html";
    let cache_ctrl = if is_html || !cache_assets {
        "no-cache, must-revalidate"
    } else if rest.starts_with("assets/") {
        "public, max-age=31536000, immutable"
    } else {
        "public, max-age=3600"
    };

    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, mime.as_ref())
        .header(header::CACHE_CONTROL, cache_ctrl)
        .header(header::CONTENT_LENGTH, meta.len())
        .body(Body::from_stream(ReaderStream::with_capacity(
            file,
            64 * 1024,
        )))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

async fn render_autoindex(dir: &Path, slug: &str, rest: &str) -> Response {
    let mut rows = String::new();
    if let Ok(mut rd) = fs::read_dir(dir).await {
        while let Ok(Some(e)) = rd.next_entry().await {
            let name = e.file_name().to_string_lossy().to_string();
            let esc = name
                .replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;");
            let is_dir = e.metadata().await.map(|m| m.is_dir()).unwrap_or(false);
            let slash = if is_dir { "/" } else { "" };
            let prefix = if rest.is_empty() {
                format!("/s/{slug}/")
            } else {
                format!("/s/{slug}/{}/", rest.trim_end_matches('/'))
            };
            rows.push_str(&format!(
                "<li><a href=\"{prefix}{esc}{slash}\">{esc}{slash}</a></li>"
            ));
        }
    }
    let html = format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><title>Index of /s/{slug}/{rest}</title></head>\
         <body style=\"font-family:system-ui;padding:2rem;background:#111;color:#eee\"><h1>Index of /s/{slug}/{rest}</h1><ul>{rows}</ul></body></html>"
    );
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
        .body(Body::from(html))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

#[cfg(test)]
mod tests {
    use super::{is_valid_slug, validate_mount};

    #[test]
    fn only_domain_mounts_require_a_hostname() {
        for domain in [None, Some(""), Some("   ")] {
            assert!(validate_mount("domain", domain).is_err());
            assert!(validate_mount("subpath", domain).is_ok());
            assert!(validate_mount("both", domain).is_ok());
        }
        assert!(validate_mount("domain", Some("docs-1.a.test")).is_ok());
        for invalid in [
            "docs",
            ".test",
            "foo..test",
            "foo-.test",
            "-foo.test",
            "foo.test.",
        ] {
            assert!(validate_mount("domain", Some(invalid)).is_err());
            assert!(validate_mount("both", Some(invalid)).is_err());
        }
        let long = format!("{}.test", "a".repeat(64));
        assert!(validate_mount("domain", Some(&long)).is_err());
    }

    #[test]
    fn site_slugs_accept_internal_dashes_and_at_most_63_ascii_characters() {
        assert!(is_valid_slug("1-docs"));
        assert!(is_valid_slug(&"a".repeat(63)));
        assert!(!is_valid_slug(&"a".repeat(64)));
        for invalid in ["", "-docs", "bad slug", "docs.test", "docs_1"] {
            assert!(!is_valid_slug(invalid));
        }
    }
}
