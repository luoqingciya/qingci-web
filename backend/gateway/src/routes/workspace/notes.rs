use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::Json;
use chrono::NaiveDateTime;
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::{types::Json as SqlJson, FromRow};

use super::{
    created, db_error, db_now, invalid, list_page, page, present, Filters, ItemId, Payload, Reply,
};
use crate::auth::AuthUser;
use crate::response::{private_response, to_iso8601, ApiError, RawPageQuery};
use crate::AppState;

const NOTE_FIELDS: &str = "id, content, tags, created_at, updated_at";
const MAX_TAGS: usize = 20;

#[derive(FromRow)]
struct NoteRow {
    id: i64,
    content: String,
    tags: Option<SqlJson<Value>>,
    created_at: NaiveDateTime,
    updated_at: NaiveDateTime,
}

fn payload(row: NoteRow) -> Value {
    let tags = match row.tags {
        Some(SqlJson(Value::Array(tags))) => tags,
        _ => Vec::new(),
    };
    let mut note = json!({"id": row.id,
        "created_at": to_iso8601(row.created_at), "updated_at": to_iso8601(row.updated_at)});
    note["content"] = Value::String(row.content);
    note["tags"] = Value::Array(tags);
    note
}

fn missing() -> ApiError {
    ApiError::new(StatusCode::NOT_FOUND, 32002, "笔记不存在")
}

#[derive(Deserialize)]
pub(super) struct NoteQuery {
    #[serde(flatten)]
    page: RawPageQuery,
    tag: Option<String>,
}

pub(super) async fn list(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
    query: Filters<NoteQuery>,
) -> Reply {
    let Query(q) = query.map_err(invalid)?;
    let params = page(&q.page)?;
    let sort = match params.sort_by.as_deref() {
        Some("created_at") => "created_at",
        Some("id") => "id",
        _ => "updated_at",
    };
    list_page(
        &state.db,
        &params,
        NOTE_FIELDS,
        "notes",
        sort,
        |sql| {
            if let Some(kw) = &params.keyword {
                sql.push(" AND content LIKE ").push_bind(format!("%{kw}%"));
            }
            if let Some(tag) = q.tag.as_deref().filter(|tag| !tag.is_empty()) {
                sql.push(" AND JSON_CONTAINS(tags, JSON_QUOTE(")
                    .push_bind(tag.to_owned())
                    .push("))");
            }
        },
        payload,
    )
    .await
}

pub(super) async fn detail(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
    id: ItemId,
) -> Reply {
    let Path(id) = id.map_err(invalid)?;
    let row = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {NOTE_FIELDS} FROM notes WHERE id = ?"
    )))
    .bind(id)
    .fetch_optional(&state.db)
    .await
    .map_err(db_error)?
    .ok_or_else(missing)?;
    Ok(private_response(payload(row)))
}

fn extract_tags(content: &str) -> Vec<&str> {
    let mut tags = Vec::new();
    for chunk in content.split('#').skip(1) {
        let tag = chunk
            .split(|c: char| c.is_whitespace() || "，。！？；：、,.;:!?".contains(c))
            .next()
            .unwrap_or_default();
        if !tag.is_empty() && !tags.contains(&tag) {
            tags.push(tag);
            if tags.len() == MAX_TAGS {
                break;
            }
        }
    }
    tags
}

#[derive(Deserialize)]
pub(super) struct NoteEdit {
    #[serde(default, deserialize_with = "present")]
    content: Option<String>,
    #[serde(default, deserialize_with = "present")]
    tags: Option<Option<Vec<String>>>,
}

impl NoteEdit {
    fn apply(self, row: &mut NoteRow) -> Result<(), ApiError> {
        if self.content.is_none() && self.tags.is_none() {
            return Err(ApiError::param_invalid("没有需要更新的字段"));
        }
        if let Some(content) = self.content {
            if content.is_empty() || content.len() > 65535 || content.chars().count() > 20_000 {
                return Err(ApiError::param_invalid("笔记正文长度超出范围"));
            }
            row.content = content;
        }
        // 仅改正文或显式传 null 时重新提取标签。传 [] 则显式清空，不再从正文提取。
        let tags = match self.tags.flatten() {
            Some(tags) => {
                if tags.len() > MAX_TAGS {
                    return Err(ApiError::param_invalid("标签不能超过 20 个"));
                }
                json!(tags
                    .iter()
                    .map(|s| s.trim())
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>())
            }
            None => json!(extract_tags(&row.content)),
        };
        row.tags = Some(SqlJson(tags));
        Ok(())
    }
}

pub(super) async fn create(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
    body: Payload<NoteEdit>,
) -> Reply {
    let Json(edit) = body.map_err(invalid)?;
    if edit.content.is_none() {
        return Err(ApiError::param_invalid("请填写笔记正文"));
    }
    let now = db_now();
    let mut row = NoteRow {
        id: 0,
        content: String::new(),
        tags: None,
        created_at: now,
        updated_at: now,
    };
    edit.apply(&mut row)?;
    let result = sqlx::query(
        "INSERT INTO notes (content, tags, created_at, updated_at) VALUES (?, ?, ?, ?)",
    )
    .bind(&row.content)
    .bind(&row.tags)
    .bind(now)
    .bind(now)
    .execute(&state.db)
    .await
    .map_err(db_error)?;
    row.id = result.last_insert_id() as i64;
    Ok(created(payload(row)))
}

pub(super) async fn update(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
    id: ItemId,
    body: Payload<NoteEdit>,
) -> Reply {
    let Path(id) = id.map_err(invalid)?;
    let Json(edit) = body.map_err(invalid)?;
    let mut tx = state.db.begin().await.map_err(db_error)?;
    let mut row = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {NOTE_FIELDS} FROM notes WHERE id = ? FOR UPDATE"
    )))
    .bind(id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_error)?
    .ok_or_else(missing)?;
    edit.apply(&mut row)?;
    row.updated_at = db_now();
    sqlx::query("UPDATE notes SET content = ?, tags = ?, updated_at = ? WHERE id = ?")
        .bind(&row.content)
        .bind(&row.tags)
        .bind(row.updated_at)
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;
    tx.commit().await.map_err(db_error)?;
    Ok(private_response(payload(row)))
}

pub(super) async fn delete(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
    id: ItemId,
) -> Reply {
    let Path(id) = id.map_err(invalid)?;
    let deleted = sqlx::query("DELETE FROM notes WHERE id = ?")
        .bind(id)
        .execute(&state.db)
        .await
        .map_err(db_error)?;
    if deleted.rows_affected() == 0 {
        return Err(missing());
    }
    Ok(private_response(Value::Null))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extract_unique_tags_and_limit() {
        assert_eq!(
            extract_tags("#读书，杂谈 #编程#随笔！ #读书 # text #Rust.ok"),
            ["读书", "编程", "随笔", "Rust"]
        );
        let content = (0..25).map(|i| format!(" #{i}")).collect::<String>();
        assert_eq!(extract_tags(&content).len(), MAX_TAGS);
    }
}
