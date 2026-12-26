use std::collections::HashSet;
use std::path::Path as FsPath;
use std::sync::Arc;

use axum::extract::rejection::{JsonRejection, PathRejection};
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::Json;
use chrono::NaiveDateTime;
use futures_util::TryStreamExt;
use serde::Deserialize;
use serde_json::{json, Map, Value};
use sqlx::types::Json as SqlxJson;
use sqlx::{FromRow, MySql, MySqlConnection, MySqlPool, QueryBuilder, Row};

use super::search::Meili;
use crate::auth::AuthUser;
use crate::response::{ok, page_response, to_iso8601, ApiError, PageParams, RawPageQuery};
use crate::AppState;

#[derive(Debug, Deserialize)]
pub struct ShareListQuery {
    #[serde(flatten)]
    pub page: RawPageQuery,
    pub mood: Option<String>,
}

#[derive(Debug, FromRow)]
pub(super) struct ShareRow {
    id: i64,
    content: String,
    images: Option<SqlxJson<Value>>,
    mood: Option<String>,
    created_at: NaiveDateTime,
}

pub(super) fn serialize_share(row: ShareRow) -> Value {
    let images = match row.images {
        Some(SqlxJson(Value::Array(items))) => Value::Array(items),
        _ => Value::Array(Vec::new()),
    };
    json!({
        "id": row.id,
        "content": row.content,
        "images": images,
        "mood": row.mood,
        "created_at": to_iso8601(row.created_at),
    })
}

fn push_share_filters<'a>(
    qb: &mut QueryBuilder<'a, MySql>,
    keyword: Option<&'a str>,
    mood: Option<&'a str>,
) {
    let mut has_where = false;
    if let Some(kw) = keyword {
        qb.push(if has_where { " AND " } else { " WHERE " });
        has_where = true;
        qb.push("(content LIKE ")
            .push_bind(format!("%{kw}%"))
            .push(" OR mood LIKE ")
            .push_bind(format!("%{kw}%"))
            .push(")");
    }
    if let Some(m) = mood {
        qb.push(if has_where { " AND " } else { " WHERE " });
        qb.push("mood = ");
        qb.push_bind(m);
    }
}

pub async fn list_shares(
    State(state): State<Arc<AppState>>,
    Query(query): Query<ShareListQuery>,
) -> Result<Json<Value>, ApiError> {
    let params = PageParams::from_raw(&query.page)?;
    let mood = query.mood.as_deref().and_then(|s| {
        let trimmed = s.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed)
        }
    });
    if mood.is_some_and(|m| m.chars().count() > 32) {
        return Err(ApiError::param_invalid("mood 长度不能超过 32 个字符"));
    }

    let mut count_qb: QueryBuilder<MySql> = QueryBuilder::new("SELECT COUNT(*) FROM shares");
    push_share_filters(&mut count_qb, params.keyword.as_deref(), mood);
    let total: i64 = count_qb
        .build_query_scalar()
        .fetch_one(&state.db)
        .await
        .map_err(|e| ApiError::internal(format!("count shares failed: {e}")))?;

    if total == 0 {
        return Ok(page_response(Vec::<Value>::new(), 0, &params));
    }

    let sort_col = match params.sort_by.as_deref() {
        Some("id") => "id",
        _ => "created_at",
    };
    let dir = if params.order_desc { "DESC" } else { "ASC" };

    let mut data_qb: QueryBuilder<MySql> =
        QueryBuilder::new("SELECT id, content, images, mood, created_at FROM shares");
    push_share_filters(&mut data_qb, params.keyword.as_deref(), mood);
    data_qb.push(format!(" ORDER BY {sort_col} {dir}, id {dir} LIMIT "));
    data_qb.push_bind(params.limit());
    data_qb.push(" OFFSET ");
    data_qb.push_bind(params.offset());

    let rows: Vec<ShareRow> = data_qb
        .build_query_as()
        .fetch_all(&state.db)
        .await
        .map_err(|e| ApiError::internal(format!("list shares failed: {e}")))?;

    let items: Vec<Value> = rows.into_iter().map(serialize_share).collect();
    Ok(page_response(items, total, &params))
}

type ShareId = Result<Path<i64>, PathRejection>;
type SharePayload = Result<Json<Map<String, Value>>, JsonRejection>;

fn parse_id(id: ShareId) -> Result<i64, ApiError> {
    id.map(|Path(id)| id)
        .map_err(|_| ApiError::param_invalid("动态 ID 必须是整数"))
}

fn db_error(err: sqlx::Error) -> ApiError {
    ApiError::internal(format!("share query failed: {err}"))
}

const SELECT_SHARE: &str = "SELECT id, content, images, mood, created_at FROM shares WHERE id = ?";

async fn lock_share(db: &mut MySqlConnection, id: i64) -> Result<ShareRow, ApiError> {
    sqlx::query_as(&format!("{SELECT_SHARE} FOR UPDATE"))
        .bind(id)
        .fetch_optional(db)
        .await
        .map_err(db_error)?
        .ok_or_else(ApiError::share_not_found)
}

pub async fn get_share(
    State(state): State<Arc<AppState>>,
    share_id: ShareId,
) -> Result<Json<Value>, ApiError> {
    let row = sqlx::query_as(SELECT_SHARE)
        .bind(parse_id(share_id)?)
        .fetch_optional(&state.db)
        .await
        .map_err(db_error)?
        .ok_or_else(ApiError::share_not_found)?;
    Ok(ok(serialize_share(row)))
}

// PATCH distinguishes omitted fields from explicit null. Preserve the original
// publication time, and validate the merged row while holding its write lock.
struct ShareWrite {
    content: String,
    images: Value,
    mood: Option<String>,
}

impl ShareWrite {
    fn validated(body: SharePayload, current: Option<ShareRow>) -> Result<Self, ApiError> {
        let Json(mut fields) = body.map_err(|_| ApiError::param_invalid("动态参数格式错误"))?;
        let editing = current.is_some();
        if editing
            && !["content", "images", "mood"]
                .iter()
                .any(|k| fields.contains_key(*k))
        {
            return Err(ApiError::param_invalid("没有需要更新的字段"));
        }
        let (mut content, mut images, mut mood) = match current {
            Some(row) => (
                row.content,
                row.images.map(|v| v.0).unwrap_or_default(),
                row.mood,
            ),
            None => (String::new(), json!([]), None),
        };
        if let Some(value) = fields.remove("content") {
            let s = value
                .as_str()
                .ok_or_else(|| ApiError::param_invalid("内容必须为字符串"))?;
            if s.chars().count() > 5000 {
                return Err(ApiError::param_invalid("内容不能超过 5000 字"));
            }
            content = s.trim().into();
        }
        if let Some(value) = fields.remove("mood") {
            mood = match value {
                Value::Null => None,
                Value::String(s) if s.chars().count() <= 32 => {
                    let m = s.trim();
                    (!m.is_empty()).then(|| m.to_owned())
                }
                _ => return Err(ApiError::param_invalid("心情必须是 32 字以内的字符串")),
            };
        }
        if let Some(value) = fields.remove("images") {
            images = match value {
                Value::Null if editing => json!([]),
                Value::Array(items) if items.len() <= 9 => {
                    for url in &items {
                        if !url.as_str().is_some_and(|s| {
                            s.starts_with('/')
                                || s.starts_with("http://")
                                || s.starts_with("https://")
                        }) {
                            return Err(ApiError::param_invalid("图片必须是站内路径或完整 URL"));
                        }
                    }
                    Value::Array(items)
                }
                _ => return Err(ApiError::param_invalid("图片必须是最多 9 项的数组")),
            };
        }
        if content.trim().is_empty() && images.as_array().is_none_or(Vec::is_empty) {
            return Err(ApiError::param_invalid("内容与图片至少填写一项"));
        }
        Ok(Self {
            content,
            images,
            mood,
        })
    }
}

pub async fn create_share(
    State(state): State<Arc<AppState>>,
    _user: AuthUser,
    body: SharePayload,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let data = ShareWrite::validated(body, None)?;
    let mut tx = state.db.begin().await.map_err(db_error)?;
    let id = sqlx::query(
        "INSERT INTO shares (content, images, mood, created_at) VALUES (?, ?, ?, UTC_TIMESTAMP())",
    )
    .bind(data.content)
    .bind(SqlxJson(data.images))
    .bind(data.mood)
    .execute(&mut *tx)
    .await
    .map_err(db_error)?
    .last_insert_id() as i64;
    let row = lock_share(&mut tx, id).await?;
    tx.commit().await.map_err(db_error)?;
    schedule_sync(&state.db, id);
    Ok((StatusCode::CREATED, ok(serialize_share(row))))
}

pub async fn update_share(
    State(state): State<Arc<AppState>>,
    _user: AuthUser,
    share_id: ShareId,
    body: SharePayload,
) -> Result<Json<Value>, ApiError> {
    let id = parse_id(share_id)?;
    let mut tx = state.db.begin().await.map_err(db_error)?;
    let row = lock_share(&mut tx, id).await?;
    let created_at = row.created_at;
    let data = ShareWrite::validated(body, Some(row))?;
    sqlx::query("UPDATE shares SET content = ?, images = ?, mood = ? WHERE id = ?")
        .bind(&data.content)
        .bind(SqlxJson(&data.images))
        .bind(&data.mood)
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;
    tx.commit().await.map_err(db_error)?;
    schedule_sync(&state.db, id);
    Ok(ok(serialize_share(ShareRow {
        id,
        content: data.content,
        images: Some(SqlxJson(data.images)),
        mood: data.mood,
        created_at,
    })))
}

pub async fn delete_share(
    State(state): State<Arc<AppState>>,
    _user: AuthUser,
    share_id: ShareId,
) -> Result<Json<Value>, ApiError> {
    let id = parse_id(share_id)?;
    let mut tx = state.db.begin().await.map_err(db_error)?;
    let row = lock_share(&mut tx, id).await?;
    sqlx::query("DELETE FROM shares WHERE id = ?")
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;
    tx.commit().await.map_err(db_error)?;
    schedule_sync(&state.db, id);
    // Committed deletes must remain successful even if disk cleanup fails.
    if let Err(error) = remove_unreferenced(&state, &row).await {
        tracing::warn!(id, %error, "unable to check upload references; keeping files");
    }
    Ok(ok(Value::Null))
}

fn share_document(row: ShareRow) -> Value {
    let created = row.created_at;
    let id = row.id.to_string();
    let mut doc = serialize_share(row);
    // Keep the same primary key and UTC fields as the full index rebuild.
    doc["id"] = json!(id);
    doc["created_at"] = json!(created.format("%Y-%m-%dT%H:%M:%S").to_string());
    doc["created_ts"] = json!(created.and_utc().timestamp());
    doc
}

// Re-read after commit. Serialize the writes
// so that a delayed edit cannot resurrect a deleted document.
pub(crate) fn schedule_sync(db: &MySqlPool, id: i64) {
    let Some(meili) = Meili::configured().filter(|m| m.index_shares) else {
        return;
    };
    let pool = db.clone();
    tokio::spawn(async move {
        let _guard = crate::indexer::LOCK.lock().await;
        let row = sqlx::query_as::<_, ShareRow>(SELECT_SHARE)
            .bind(id)
            .fetch_optional(&pool)
            .await;
        let request = match row {
            Ok(Some(row)) => meili
                .request(reqwest::Method::POST, "/indexes/shares/documents")
                .json(&[share_document(row)]),
            Ok(None) => meili.request(
                reqwest::Method::DELETE,
                &format!("/indexes/shares/documents/{id}"),
            ),
            Err(error) => {
                tracing::warn!(id, %error, "unable to read share for indexing");
                return;
            }
        };
        if !request.send().await.is_ok_and(|r| r.status().is_success()) {
            tracing::warn!(id, "unable to submit share index update");
        }
    });
}

fn upload_paths(text: &str) -> impl Iterator<Item = &str> {
    text.split("/uploads/").skip(1).filter_map(|tail| {
        let rel = tail
            .split(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | ')' | ']' | '?' | '#'))
            .next()?;
        if rel.is_empty()
            || rel.contains('\\')
            || rel.starts_with('/')
            || rel.split('/').any(|p| p.is_empty() || p.starts_with('.'))
            || rel == "proctor"
            || rel.starts_with("proctor/")
        {
            return None;
        }
        Some(rel)
    })
}

fn visit_strings(value: &Value, visit: &mut impl FnMut(&str)) {
    match value {
        Value::String(s) => visit(s),
        Value::Array(items) => items.iter().for_each(|v| visit_strings(v, visit)),
        Value::Object(map) => map.values().for_each(|v| visit_strings(v, visit)),
        _ => {}
    }
}

fn image_group(rel: &str) -> impl Iterator<Item = String> {
    std::iter::once(rel.to_owned())
        .chain(rel.strip_suffix(".webp").map(|p| format!("{p}_thumb.webp")))
}

async fn remove_unreferenced(state: &AppState, row: &ShareRow) -> Result<(), sqlx::Error> {
    let mut targets = HashSet::new();
    let mut collect = |s: &str| {
        for rel in upload_paths(s) {
            targets.extend(image_group(rel));
        }
    };
    collect(&row.content);
    if let Some(images) = &row.images {
        visit_strings(&images.0, &mut collect);
    }
    if targets.is_empty() {
        return Ok(());
    }
    // Keep only the candidate set. Stream long text and decode JSON columns
    // rather than materialising all uploads referenced by the entire site.
    for (sql, json_columns) in [
        ("SELECT cover, content FROM posts", 0),
        ("SELECT images, content FROM shares", 1),
        ("SELECT content FROM notes", 0),
        (
            "SELECT hero_images, theme, favicon, police_icon, about_content FROM site_config",
            2,
        ),
        ("SELECT `options`, stem, analysis FROM exam_questions", 1),
    ] {
        let mut rows = sqlx::query(sql).fetch(&state.db);
        while let Some(row) = rows.try_next().await? {
            let mut protect = |s: &str| {
                for rel in upload_paths(s) {
                    for item in image_group(rel) {
                        targets.remove(&item);
                    }
                    if let Some(base) = rel.strip_suffix("_thumb.webp") {
                        targets.remove(&format!("{base}.webp"));
                    }
                }
            };
            for i in 0..row.len() {
                if i < json_columns {
                    if let Some(json) = row.try_get::<Option<SqlxJson<Value>>, _>(i)? {
                        visit_strings(&json.0, &mut protect);
                    }
                } else if let Some(text) = row.try_get::<Option<&str>, _>(i)? {
                    protect(text);
                }
            }
            if targets.is_empty() {
                return Ok(());
            }
        }
    }
    remove_files(&state.config.upload_dir, targets).await;
    Ok(())
}

async fn remove_files(dir: &FsPath, targets: HashSet<String>) {
    let Ok(root) = tokio::fs::canonicalize(dir).await else {
        return;
    };
    for name in targets {
        let file = root.join(name);
        // Refuse symlinks at any depth, including links into proctor/.
        if tokio::fs::canonicalize(&file)
            .await
            .is_ok_and(|resolved| resolved == file)
        {
            if let Err(error) = tokio::fs::remove_file(file).await {
                tracing::warn!(%error, "unable to remove unused upload");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn share_index_uses_rebuild_format() {
        let doc = share_document(ShareRow {
            id: 18,
            content: "分享".into(),
            images: None,
            mood: Some("平静".into()),
            created_at: chrono::DateTime::UNIX_EPOCH.naive_utc(),
        });
        assert_eq!(
            doc,
            json!({
                "id":"18", "content":"分享", "images":[], "mood":"平静",
                "created_at":"1970-01-01T00:00:00", "created_ts":0
            })
        );
    }

    #[test]
    fn excludes_protected_and_unsafe_uploads() {
        let paths = upload_paths("![](/uploads/share/a.webp) /uploads/../a /uploads/proctor/a /uploads//tmp/abc /uploads/.hidden /uploads/b.webp?v=3").collect::<Vec<_>>();
        assert_eq!(paths, ["share/a.webp", "b.webp"]);
    }
}
