use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use chrono::{Duration, NaiveDateTime, Utc};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::auth::AuthUser;
use crate::crypto::{
    decrypt_text, encrypt_text, hash_access_code, random_code, verify_access_code,
};
use crate::response::{ok, to_iso8601, to_iso8601_opt, ApiError};
use crate::AppState;

const PASTE_CRYPTO_PURPOSE: &str = "qingci-platform-paste-v1";
const MAX_PASTE_BYTES: usize = 512 * 1024;

type PasteRow = (
    i64,
    String,
    String,
    String,
    String,
    Option<String>,
    bool,
    Option<i32>,
    i32,
    Option<NaiveDateTime>,
    NaiveDateTime,
);

#[derive(Debug, Deserialize)]
struct PasteCreate {
    #[serde(default)]
    title: String,
    #[serde(default = "default_lang")]
    language: String,
    content: String,
    password: Option<String>,
    #[serde(default)]
    burn_after_read: bool,
    max_views: Option<i32>,
    /// 过期小时数（0 或 None 表示永不过期）
    expire_hours: Option<i64>,
}

#[derive(Debug, Deserialize, Default)]
struct PasteUnlock {
    password: Option<String>,
}

fn default_lang() -> String {
    "text".to_string()
}

fn meta_json(r: &PasteRow) -> Value {
    json!({
        "id": r.0,
        "slug": r.1,
        "share_path": format!("/p/{}", r.1),
        "title": r.2,
        "language": r.3,
        "has_password": r.5.is_some(),
        "burn_after_read": r.6,
        "max_views": r.7,
        "views": r.8,
        "expires_at": to_iso8601_opt(r.9),
        "created_at": to_iso8601(r.10),
    })
}

pub fn router() -> Router<Arc<AppState>> {
    Router::new()
        .route("/api/platform/pastes", get(list_pastes).post(create_paste))
        .route("/api/platform/pastes/{id}", delete(delete_paste))
        .route("/api/platform/pastes/s/{slug}", get(get_paste_public))
        .route(
            "/api/platform/pastes/s/{slug}/unlock",
            post(unlock_paste_public),
        )
}

async fn list_pastes(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Result<Json<Value>, ApiError> {
    let rows: Vec<PasteRow> = sqlx::query_as(
        "SELECT id, slug, title, language, content_encrypted, password_hash, burn_after_read, \
         max_views, views, expires_at, created_at \
         FROM platform_pastes ORDER BY id DESC LIMIT 200",
    )
    .fetch_all(&state.db)
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?;

    let items: Vec<Value> = rows.iter().map(meta_json).collect();
    Ok(ok(items))
}

async fn create_paste(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
    Json(body): Json<PasteCreate>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    if body.content.is_empty() {
        return Err(ApiError::param_invalid("内容不能为空"));
    }
    if body.content.len() > MAX_PASTE_BYTES {
        return Err(ApiError::param_invalid("内容超过 512 KB 限制"));
    }
    let slug = random_code(8);
    let title: String = body.title.trim().chars().take(120).collect();
    let language: String = body
        .language
        .trim()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .take(32)
        .collect();
    let language = if language.is_empty() {
        "text".to_string()
    } else {
        language
    };

    let content_encrypted = encrypt_text(
        &state.config.secret_key,
        PASTE_CRYPTO_PURPOSE,
        &body.content,
    )
    .map_err(ApiError::internal)?;
    let password_hash = body
        .password
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(hash_access_code);
    let now = Utc::now().naive_utc();
    let expires_at = body
        .expire_hours
        .filter(|&h| h > 0)
        .map(|h| now + Duration::hours(h.min(24 * 365)));
    let max_views = if body.burn_after_read {
        Some(1)
    } else {
        body.max_views.filter(|&v| v > 0)
    };

    let res = sqlx::query(
        "INSERT INTO platform_pastes \
         (slug, title, language, content_encrypted, password_hash, burn_after_read, max_views, views, expires_at, created_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?, 0, ?, ?)",
    )
    .bind(&slug)
    .bind(&title)
    .bind(&language)
    .bind(&content_encrypted)
    .bind(&password_hash)
    .bind(body.burn_after_read)
    .bind(max_views)
    .bind(expires_at)
    .bind(now)
    .execute(&state.db)
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?;

    let row: PasteRow = (
        res.last_insert_id() as i64,
        slug,
        title,
        language,
        content_encrypted,
        password_hash,
        body.burn_after_read,
        max_views,
        0,
        expires_at,
        now,
    );
    Ok((StatusCode::CREATED, ok(meta_json(&row))))
}

async fn delete_paste(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
    Path(id): Path<i64>,
) -> Result<Json<Value>, ApiError> {
    let res = sqlx::query("DELETE FROM platform_pastes WHERE id = ?")
        .bind(id)
        .execute(&state.db)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    if res.rows_affected() == 0 {
        return Err(ApiError::not_found("剪贴板记录不存在"));
    }
    Ok(ok(json!({ "deleted_id": id })))
}

async fn load_active_paste(state: &AppState, slug: &str) -> Result<PasteRow, ApiError> {
    let row: Option<PasteRow> = sqlx::query_as(
        "SELECT id, slug, title, language, content_encrypted, password_hash, burn_after_read, \
         max_views, views, expires_at, created_at \
         FROM platform_pastes WHERE slug = ? LIMIT 1",
    )
    .bind(slug)
    .fetch_optional(&state.db)
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?;

    let Some(r) = row else {
        return Err(ApiError::not_found("片段不存在或已被销毁"));
    };
    let now = Utc::now().naive_utc();
    if let Some(exp) = r.9 {
        if exp <= now {
            let _ = sqlx::query("DELETE FROM platform_pastes WHERE id = ?")
                .bind(r.0)
                .execute(&state.db)
                .await;
            return Err(ApiError::not_found("片段已过期"));
        }
    }
    if let Some(mv) = r.7 {
        if r.8 >= mv {
            let _ = sqlx::query("DELETE FROM platform_pastes WHERE id = ?")
                .bind(r.0)
                .execute(&state.db)
                .await;
            return Err(ApiError::not_found("片段已达到最大查看次数"));
        }
    }
    Ok(r)
}

async fn consume_and_decrypt(state: &AppState, row: PasteRow) -> Result<Value, ApiError> {
    let content = decrypt_text(&state.config.secret_key, PASTE_CRYPTO_PURPOSE, &row.4)
        .map_err(ApiError::internal)?;

    let burned = if row.6 {
        let _ = sqlx::query("DELETE FROM platform_pastes WHERE id = ?")
            .bind(row.0)
            .execute(&state.db)
            .await;
        true
    } else {
        let upd = sqlx::query(
            "UPDATE platform_pastes SET views = views + 1 \
             WHERE id = ? AND (max_views IS NULL OR views < max_views)",
        )
        .bind(row.0)
        .execute(&state.db)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
        if upd.rows_affected() == 0 {
            return Err(ApiError::not_found("片段已达到最大查看次数"));
        }
        false
    };

    let mut val = meta_json(&row);
    if let Some(obj) = val.as_object_mut() {
        obj.insert("locked".to_string(), json!(false));
        obj.insert("content".to_string(), json!(content));
        obj.insert("burned".to_string(), json!(burned));
        obj.insert("views".to_string(), json!(row.8 + 1));
    }
    Ok(val)
}

/// 若有密码保护或开启了阅后即焚，GET 仅返回元数据，防止浏览器/IM 链接预抓取误销毁内容。
async fn get_paste_public(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let row = load_active_paste(&state, &slug).await?;
    if row.5.is_some() || row.6 {
        let mut val = meta_json(&row);
        if let Some(obj) = val.as_object_mut() {
            obj.insert("locked".to_string(), json!(true));
        }
        return Ok(ok(val));
    }
    Ok(ok(consume_and_decrypt(&state, row).await?))
}

async fn unlock_paste_public(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    body: Option<Json<PasteUnlock>>,
) -> Result<Json<Value>, ApiError> {
    let row = load_active_paste(&state, &slug).await?;
    if let Some(ref hash) = row.5 {
        let supplied = body.and_then(|b| b.0.password).unwrap_or_default();
        if !verify_access_code(&supplied, hash) {
            return Err(ApiError::forbidden("访问密码不正确"));
        }
    }
    Ok(ok(consume_and_decrypt(&state, row).await?))
}

pub async fn cleanup_expired(state: &AppState) {
    let _ = sqlx::query(
        "DELETE FROM platform_pastes WHERE expires_at IS NOT NULL AND expires_at <= UTC_TIMESTAMP()",
    )
    .execute(&state.db)
    .await;
}
