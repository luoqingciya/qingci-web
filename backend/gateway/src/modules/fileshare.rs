use std::path::{Path, PathBuf};
use std::sync::Arc;

use axum::body::Body;
use axum::extract::{DefaultBodyLimit, Multipart, Path as AxumPath, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get};
use axum::{Json, Router};
use chrono::{Duration, NaiveDateTime, Utc};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tokio::fs;
use tokio_util::io::ReaderStream;

use super::upload;
use crate::auth::AuthUser;
use crate::crypto::{hash_access_code, random_code, verify_access_code};
use crate::response::{ok, to_iso8601, to_iso8601_opt, ApiError};
use crate::AppState;

const MAX_DROP_BYTES: usize = 200 * 1024 * 1024;

type DropRow = (
    i64,
    String,
    String,
    String,
    String,
    i64,
    String,
    Option<String>,
    Option<i32>,
    i32,
    Option<NaiveDateTime>,
    String,
    NaiveDateTime,
);

fn sanitize_filename(raw: &str) -> String {
    let base = raw.rsplit(['/', '\\']).next().unwrap_or("file.bin").trim();
    let cleaned: String = base
        .chars()
        .filter(|c| !c.is_control() && *c != '"' && *c != '/' && *c != '\\')
        .take(200)
        .collect();
    if cleaned.is_empty() || cleaned == "." || cleaned == ".." {
        "file.bin".to_string()
    } else {
        cleaned
    }
}

fn meta_json(r: &DropRow) -> Value {
    json!({
        "id": r.0,
        "token": r.1,
        "share_path": format!("/d/{}", r.1),
        "filename": r.2,
        "content_type": r.4,
        "size_bytes": r.5,
        "sha256": r.6,
        "has_password": r.7.is_some(),
        "max_downloads": r.8,
        "downloads": r.9,
        "expires_at": to_iso8601_opt(r.10),
        "remark": r.11,
        "created_at": to_iso8601(r.12),
    })
}

fn safe_drop_path(drops_dir: &Path, rel: &str) -> Option<PathBuf> {
    let p = Path::new(rel);
    if p.is_absolute() || rel.contains("..") {
        return None;
    }
    Some(drops_dir.join(p))
}

#[derive(Debug, Deserialize, Default)]
struct DropDownloadQuery {
    password: Option<String>,
}

pub fn router() -> Router<Arc<AppState>> {
    Router::new()
        .route(
            "/platform/drops",
            get(list_drops)
                .post(upload_drop)
                .layer(DefaultBodyLimit::max(MAX_DROP_BYTES + 1024 * 1024)),
        )
        .route("/platform/drops/{id}", delete(delete_drop))
        .route("/platform/drops/s/{token}", get(get_drop_meta))
        .route(
            "/platform/drops/s/{token}/download",
            get(download_drop_get).post(download_drop_post),
        )
}

async fn list_drops(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Result<Json<Value>, ApiError> {
    let rows: Vec<DropRow> = sqlx::query_as(
        "SELECT id, token, filename, storage_relpath, content_type, size_bytes, sha256, \
         password_hash, max_downloads, downloads, expires_at, remark, created_at \
         FROM platform_file_drops ORDER BY id DESC LIMIT 200",
    )
    .fetch_all(&state.db)
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?;

    let items: Vec<Value> = rows.iter().map(meta_json).collect();
    Ok(ok(items))
}

async fn upload_drop(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
    mut multipart: Multipart,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let mut file_name: Option<String> = None;
    let mut staged = None;
    let mut content_type: Option<String> = None;
    let mut password = String::new();
    let mut remark = String::new();
    let mut expire_hours: i64 = 168;
    let mut max_downloads: Option<i32> = None;

    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| ApiError::param_invalid(format!("解析上传表单失败：{e}")))?
    {
        let name = field.name().unwrap_or("").to_string();
        match name.as_str() {
            "file" => {
                file_name = field.file_name().map(sanitize_filename);
                content_type = field.content_type().map(|s| s.to_string());
                let mut hash = Sha256::new();
                let (file, size) = upload::stage(
                    field,
                    &state.config.drops_dir,
                    MAX_DROP_BYTES,
                    "单个文件不能超过 200 MB",
                    |chunk| hash.update(chunk),
                )
                .await?;
                staged = Some((file, size as i64, hex::encode(hash.finalize())));
            }
            "password" => {
                password = upload::text(field).await?.trim().to_string();
            }
            "remark" => {
                remark = upload::text(field)
                    .await?
                    .trim()
                    .chars()
                    .take(255)
                    .collect();
            }
            "expire_hours" => {
                if let Ok(v) = upload::text(field).await?.trim().parse::<i64>() {
                    expire_hours = v;
                }
            }
            "max_downloads" => {
                if let Ok(v) = upload::text(field).await?.trim().parse::<i32>() {
                    if v > 0 {
                        max_downloads = Some(v);
                    }
                }
            }
            _ => {}
        }
    }

    let Some((file, size_bytes, sha256)) = staged else {
        return Err(ApiError::param_invalid("请选择要上传的文件（字段名 file）"));
    };
    let filename = file_name.unwrap_or_else(|| "file.bin".to_string());
    let guessed_ct = content_type.filter(|s| !s.is_empty()).unwrap_or_else(|| {
        mime_guess::from_path(&filename)
            .first_or_octet_stream()
            .to_string()
    });
    let token = random_code(10);
    let stored_name = format!("{token}.bin");

    let password_hash = if password.is_empty() {
        None
    } else {
        Some(hash_access_code(&password))
    };
    let now = Utc::now().naive_utc();
    let expires_at = if expire_hours > 0 {
        Some(now + Duration::hours(expire_hours.min(24 * 365)))
    } else {
        None
    };

    // 发布文件后即便客户端断开也要完成入库或清理，不覆盖同名的旧文件。
    crate::background::spawn_write(async move {
        let full_path = state.config.drops_dir.join(&stored_name);
        let dest = full_path.clone();
        tokio::task::spawn_blocking(move || file.persist_noclobber(dest))
            .await
            .map_err(|e| ApiError::internal(e.to_string()))?
            .map_err(|e| ApiError::internal(e.to_string()))?;
        let res = sqlx::query(
            "INSERT INTO platform_file_drops \
         (token, filename, storage_relpath, content_type, size_bytes, sha256, password_hash, \
          max_downloads, downloads, expires_at, remark, created_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, 0, ?, ?, ?)",
        )
        .bind(&token)
        .bind(&filename)
        .bind(&stored_name)
        .bind(&guessed_ct)
        .bind(size_bytes)
        .bind(&sha256)
        .bind(&password_hash)
        .bind(max_downloads)
        .bind(expires_at)
        .bind(&remark)
        .bind(now)
        .execute(&state.db)
        .await;
        let res = match res {
            Ok(res) => res,
            Err(e) => {
                let _ = fs::remove_file(full_path).await;
                return Err(ApiError::internal(e.to_string()));
            }
        };

        let row: DropRow = (
            res.last_insert_id() as i64,
            token,
            filename,
            stored_name,
            guessed_ct,
            size_bytes,
            sha256,
            password_hash,
            max_downloads,
            0,
            expires_at,
            remark,
            now,
        );
        Ok((StatusCode::CREATED, ok(meta_json(&row))))
    })
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?
}

async fn delete_drop(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<i64>,
) -> Result<Json<Value>, ApiError> {
    let row: Option<(String,)> =
        sqlx::query_as("SELECT storage_relpath FROM platform_file_drops WHERE id = ? LIMIT 1")
            .bind(id)
            .fetch_optional(&state.db)
            .await
            .map_err(|e| ApiError::internal(e.to_string()))?;
    let Some((rel,)) = row else {
        return Err(ApiError::not_found("文件中转记录不存在"));
    };
    let _ = sqlx::query("DELETE FROM platform_file_drops WHERE id = ?")
        .bind(id)
        .execute(&state.db)
        .await;
    if let Some(p) = safe_drop_path(&state.config.drops_dir, &rel) {
        let _ = fs::remove_file(p).await;
    }
    Ok(ok(json!({ "deleted_id": id })))
}

async fn load_active_drop(state: &AppState, token: &str) -> Result<DropRow, ApiError> {
    let row: Option<DropRow> = sqlx::query_as(
        "SELECT id, token, filename, storage_relpath, content_type, size_bytes, sha256, \
         password_hash, max_downloads, downloads, expires_at, remark, created_at \
         FROM platform_file_drops WHERE token = ? LIMIT 1",
    )
    .bind(token)
    .fetch_optional(&state.db)
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?;
    let Some(r) = row else {
        return Err(ApiError::not_found("文件分享不存在或已失效"));
    };
    let now = Utc::now().naive_utc();
    if let Some(exp) = r.10 {
        if exp <= now {
            return Err(ApiError::not_found("文件分享已过期"));
        }
    }
    if let Some(md) = r.8 {
        if r.9 >= md {
            return Err(ApiError::not_found("文件已达到最大下载次数"));
        }
    }
    Ok(r)
}

async fn get_drop_meta(
    State(state): State<Arc<AppState>>,
    AxumPath(token): AxumPath<String>,
) -> Result<Json<Value>, ApiError> {
    let row = load_active_drop(&state, &token).await?;
    Ok(ok(meta_json(&row)))
}

async fn serve_drop_download(state: &AppState, token: &str, supplied_password: &str) -> Response {
    let row = match load_active_drop(state, token).await {
        Ok(r) => r,
        Err(e) => return e.into_response(),
    };
    if let Some(ref hash) = row.7 {
        if !verify_access_code(supplied_password, hash) {
            return ApiError::forbidden("提取码不正确").into_response();
        }
    }
    let Some(file_path) = safe_drop_path(&state.config.drops_dir, &row.3) else {
        return ApiError::not_found("文件路径异常").into_response();
    };
    let file = match fs::File::open(&file_path).await {
        Ok(f) => f,
        Err(_) => return ApiError::not_found("底层文件已不存在").into_response(),
    };

    // Prepare the entire response before consuming a download. Raw Unicode is
    // invalid in a string header; filename* carries the original UTF-8 name.
    let filename = sanitize_filename(&row.2);
    let encoded =
        percent_encoding::utf8_percent_encode(&filename, percent_encoding::NON_ALPHANUMERIC);
    let fallback = filename.replace(|c: char| !c.is_ascii() || c == '%', "_");
    let disp = format!("attachment; filename=\"{fallback}\"; filename*=UTF-8''{encoded}");
    let response = match Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, &row.4)
        .header(header::CONTENT_LENGTH, row.5.to_string())
        .header(header::CONTENT_DISPOSITION, disp)
        .header(header::CACHE_CONTROL, "no-store")
        .body(Body::from_stream(ReaderStream::new(file)))
    {
        Ok(response) => response,
        Err(err) => return ApiError::internal(err.to_string()).into_response(),
    };
    // Concurrent requests may race for the final slot. Only the winner gets the body.
    match sqlx::query(
        "UPDATE platform_file_drops SET downloads = downloads + 1 \
         WHERE id = ? AND (max_downloads IS NULL OR downloads < max_downloads) \
         AND (expires_at IS NULL OR expires_at > UTC_TIMESTAMP())",
    )
    .bind(row.0)
    .execute(&state.db)
    .await
    {
        Ok(done) if done.rows_affected() == 1 => response,
        Ok(_) => ApiError::not_found("文件分享已失效或达到最大下载次数").into_response(),
        Err(err) => ApiError::internal(err.to_string()).into_response(),
    }
}

async fn download_drop_get(
    State(state): State<Arc<AppState>>,
    AxumPath(token): AxumPath<String>,
    axum::extract::Query(q): axum::extract::Query<DropDownloadQuery>,
) -> Response {
    serve_drop_download(&state, &token, q.password.as_deref().unwrap_or("")).await
}

async fn download_drop_post(
    State(state): State<Arc<AppState>>,
    AxumPath(token): AxumPath<String>,
    body: Option<Json<DropDownloadQuery>>,
) -> Response {
    let pw = body.and_then(|b| b.0.password).unwrap_or_default();
    serve_drop_download(&state, &token, &pw).await
}

pub async fn cleanup_expired(state: &AppState) {
    let rows: Vec<(i64, String)> = sqlx::query_as(
        "SELECT id, storage_relpath FROM platform_file_drops \
         WHERE expires_at IS NOT NULL AND expires_at <= UTC_TIMESTAMP() LIMIT 100",
    )
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

    for (id, rel) in rows {
        let _ = sqlx::query("DELETE FROM platform_file_drops WHERE id = ?")
            .bind(id)
            .execute(&state.db)
            .await;
        if let Some(p) = safe_drop_path(&state.config.drops_dir, &rel) {
            let _ = fs::remove_file(p).await;
        }
    }
}
