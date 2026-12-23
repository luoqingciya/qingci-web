use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::Json;
use chrono::NaiveDateTime;
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::types::Json as SqlxJson;
use sqlx::{FromRow, MySql, QueryBuilder};

use crate::response::{ok, page_response, to_iso8601, ApiError, PageParams, RawPageQuery};
use crate::AppState;

#[derive(Debug, Deserialize)]
pub struct ShareListQuery {
    #[serde(flatten)]
    pub page: RawPageQuery,
    pub mood: Option<String>,
}

#[derive(Debug, FromRow)]
struct ShareRow {
    id: i64,
    content: String,
    images: Option<SqlxJson<Value>>,
    mood: Option<String>,
    created_at: NaiveDateTime,
}

fn serialize_share(row: ShareRow) -> Value {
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
        qb.push("content LIKE ");
        qb.push_bind(format!("%{kw}%"));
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

pub async fn get_share(
    State(state): State<Arc<AppState>>,
    Path(share_id): Path<i64>,
) -> Result<Json<Value>, ApiError> {
    let row: Option<ShareRow> =
        sqlx::query_as("SELECT id, content, images, mood, created_at FROM shares WHERE id = ?")
            .bind(share_id)
            .fetch_optional(&state.db)
            .await
            .map_err(|e| ApiError::internal(format!("get share failed: {e}")))?;
    let share = row.ok_or_else(ApiError::share_not_found)?;
    Ok(ok(serialize_share(share)))
}
