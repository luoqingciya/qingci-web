//! Public subpath routing is kept independent of administration and deployment.
use axum::{
    body::Body,
    extract::{Path as AxumPath, State},
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};
use tokio::fs;
use tokio_util::io::ReaderStream;

use super::blocking;
use super::paths::{checked_path, is_safe_index_file, is_valid_slug, sanitize_rel_path};
use crate::{
    auth::{login_redirect_url, resolve_session_user},
    response::ApiError,
    AppState,
};

#[derive(sqlx::FromRow)]
struct PublicSite {
    mount_mode: String,
    enabled: bool,
    spa_fallback: bool,
    autoindex: bool,
    require_auth: bool,
    index_file: String,
    cache_assets: bool,
}

pub(super) async fn serve_site_root(
    State(state): State<Arc<AppState>>,
    AxumPath(slug): AxumPath<String>,
    headers: HeaderMap,
) -> Response {
    serve_static(&state, &slug, "", &headers).await
}

pub(super) async fn serve_site_path(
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

    let row: Option<PublicSite> = sqlx::query_as(
        "SELECT mount_mode, enabled, spa_fallback, autoindex, require_auth, index_file, cache_assets \
         FROM platform_static_sites WHERE slug = ? LIMIT 1",
    )
    .bind(slug)
    .fetch_optional(&state.db)
    .await
    .ok()
    .flatten();

    let Some(PublicSite {
        mount_mode,
        enabled,
        spa_fallback,
        autoindex,
        require_auth,
        index_file,
        cache_assets,
    }) = row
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

    if !is_safe_index_file(&index_file) {
        return ApiError::not_found("默认首页文件名无效").into_response();
    }
    let site_dir = state.config.sites_dir.join(slug);
    let rel = if rest.trim().is_empty() {
        PathBuf::from(&index_file)
    } else {
        let Some(rel) = sanitize_rel_path(rest) else {
            return ApiError::forbidden("非法路径").into_response();
        };
        rel
    };
    let opened =
        blocking(move || open_resource(&site_dir, &rel, &index_file, autoindex, spa_fallback))
            .await;
    let (final_path, file, size) = match opened {
        Ok(Resource::Directory(dir)) => return render_autoindex(&dir, slug, rest).await,
        Ok(Resource::File { path, file, size }) => (path, fs::File::from_std(file), size),
        Err(err) => return err.into_response(),
    };
    let mime = mime_guess::from_path(&final_path).first_or_octet_stream();
    let is_html = mime.type_() == "text" && mime.subtype() == "html";

    let cache_ctrl = if require_auth {
        "private, no-store"
    } else if is_html || !cache_assets {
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
        .header(header::CONTENT_LENGTH, size)
        .body(Body::from_stream(ReaderStream::with_capacity(
            file,
            64 * 1024,
        )))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

enum Resource {
    Directory(PathBuf),
    File {
        path: PathBuf,
        file: std::fs::File,
        size: u64,
    },
}

// Resolve the route and open the file on one blocking worker. Derive the response
// length from the open handle so an overlapping publish cannot change it.
fn open_resource(
    root: &Path,
    rel: &Path,
    index: &str,
    autoindex: bool,
    spa: bool,
) -> Result<Resource, ApiError> {
    let path = checked_path(root, rel)?;
    let path = if path.is_dir() {
        let candidate = checked_path(&path, Path::new(index))?;
        if candidate.is_file() {
            candidate
        } else if autoindex {
            return Ok(Resource::Directory(path));
        } else {
            return Err(ApiError::not_found("目录不允许浏览"));
        }
    } else if path.is_file() {
        path
    } else if spa {
        let fallback = checked_path(root, Path::new(index))?;
        if !fallback.is_file() {
            return Err(ApiError::not_found("文件不存在"));
        }
        fallback
    } else {
        return Err(ApiError::not_found("文件不存在"));
    };
    let unreadable = |_: std::io::Error| ApiError::not_found("无法读取文件");
    let file = std::fs::File::open(&path).map_err(unreadable)?;
    let size = file.metadata().map_err(unreadable)?.len();
    Ok(Resource::File { path, file, size })
}

fn escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn link(value: &str) -> String {
    const ALLOWED: &percent_encoding::AsciiSet = &NON_ALPHANUMERIC
        .remove(b'.')
        .remove(b'-')
        .remove(b'_')
        .remove(b'~');
    utf8_percent_encode(value, ALLOWED).to_string()
}

async fn render_autoindex(dir: &Path, slug: &str, rest: &str) -> Response {
    let mut rows = String::new();

    let encoded = rest
        .trim_end_matches('/')
        .split('/')
        .map(link)
        .collect::<Vec<_>>()
        .join("/");
    let prefix = format!("/s/{slug}/{encoded}/");
    if let Ok(mut rd) = fs::read_dir(dir).await {
        while let Ok(Some(e)) = rd.next_entry().await {
            let name = e.file_name().to_string_lossy().to_string();

            let esc = escape(&name);
            let href = link(&name);
            let is_dir = e.metadata().await.map(|m| m.is_dir()).unwrap_or(false);
            let slash = if is_dir { "/" } else { "" };

            rows.push_str(&format!(
                "<li><a href=\"{prefix}{href}{slash}\">{esc}{slash}</a></li>"
            ));
        }
    }

    let rest = escape(rest);
    let html = format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><title>Index of /s/{slug}/{rest}</title></head>\
         <body style=\"font-family:system-ui;padding:2rem;background:#111;color:#eee\"><h1>Index of /s/{slug}/{rest}</h1><ul>{rows}</ul></body></html>"
    );
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
        .header(header::CACHE_CONTROL, "private, no-store")
        .body(Body::from(html))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn routes_obey_directory_index_spa_and_link_policies() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path();
        std::fs::create_dir(path.join("docs")).unwrap();
        std::fs::write(path.join("index.html"), b"home").unwrap();
        let resolve = |name: &str, listing: bool, spa: bool| {
            open_resource(path, Path::new(name), "index.html", listing, spa)
        };
        assert!(resolve("docs", false, true).is_err());
        assert!(matches!(
            resolve("docs", true, false),
            Ok(Resource::Directory(_))
        ));
        assert!(matches!(
            resolve("guide/topic", false, true),
            Ok(Resource::File { size: 4, .. })
        ));
        assert!(resolve("guide/topic", false, false).is_err());
        std::os::unix::fs::symlink(path, path.join("alias")).unwrap();
        assert!(resolve("alias/index.html", false, true).is_err());
    }

    #[test]
    fn directory_names_and_urls_use_distinct_encoding() {
        assert_eq!(escape("A&B <docs>"), "A&amp;B &lt;docs&gt;");
        assert_eq!(link("A&B #1.txt"), "A%26B%20%231.txt");
    }
}
