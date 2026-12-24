//! 私有工作台。复用现有会话和数据表，供仪表盘与到期提醒读取。
mod notes;
mod todos;

use std::sync::Arc;

use axum::extract::rejection::{JsonRejection, PathRejection, QueryRejection};
use axum::extract::{Path, Query};
use axum::http::StatusCode;
use axum::response::Response;
use axum::routing::{get, patch};
use axum::{Json, Router};
use chrono::{NaiveDateTime, Timelike, Utc};
use serde::{Deserialize, Deserializer};
use serde_json::{json, Value};
use sqlx::mysql::MySqlRow;
use sqlx::{FromRow, MySql, MySqlPool, QueryBuilder};

use crate::response::{private_response, ApiError, PageParams, RawPageQuery};
use crate::AppState;

pub(super) use todos::{day_bounds, todo_payload, TodoRow, TODO_FIELDS};

pub fn router() -> Router<Arc<AppState>> {
    Router::new()
        .route("/api/ws/todos", get(todos::list).post(todos::create))
        .route(
            "/api/ws/todos/{id}",
            get(todos::detail)
                .patch(todos::update)
                .delete(todos::delete),
        )
        .route("/api/ws/todos/{id}/status", patch(todos::status))
        .route("/api/ws/notes", get(notes::list).post(notes::create))
        .route(
            "/api/ws/notes/{id}",
            get(notes::detail)
                .patch(notes::update)
                .delete(notes::delete),
        )
}

type ItemId = Result<Path<i64>, PathRejection>;
type Payload<T> = Result<Json<T>, JsonRejection>;
type Filters<T> = Result<Query<T>, QueryRejection>;
type Reply = Result<Response, ApiError>;

fn invalid<T>(_: T) -> ApiError {
    ApiError::param_invalid("参数校验失败")
}

fn db_error(error: sqlx::Error) -> ApiError {
    ApiError::internal(format!("workspace query: {error}"))
}

// 保持响应与 MySQL DATETIME 整秒精度一致，避免数据库按微秒进位。
fn db_now() -> NaiveDateTime {
    Utc::now()
        .naive_utc()
        .with_nanosecond(0)
        .expect("zero nanoseconds")
}

// 搭配 serde(default) 将未传字段保留为 None。允许清空的列显式传 null 时为 Some(None)。
fn present<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    T::deserialize(deserializer).map(Some)
}

fn created(value: Value) -> Response {
    let mut response = private_response(value);
    *response.status_mut() = StatusCode::CREATED;
    response
}

fn page(raw: &RawPageQuery) -> Result<PageParams, ApiError> {
    if raw.sort_by.as_ref().is_some_and(|s| s.chars().count() > 64)
        || raw
            .keyword
            .as_ref()
            .is_some_and(|s| s.chars().count() > 100)
        || [&raw.page, &raw.page_size]
            .iter()
            .any(|v| v.as_ref().is_some_and(|s| s.trim().is_empty()))
    {
        return Err(invalid(()));
    }
    let params = PageParams::from_raw(raw)?;
    if (params.page - 1).checked_mul(params.page_size).is_none() {
        return Err(ApiError::param_invalid("页码过大"));
    }
    Ok(params)
}

/// 表、列、排序键只来自固定 SQL 或白名单，筛选条件的值均使用绑定参数。
async fn list_page<T>(
    pool: &MySqlPool,
    params: &PageParams,
    fields: &'static str,
    table: &'static str,
    sort: &str,
    filters: impl Fn(&mut QueryBuilder<'_, MySql>),
    payload: impl Fn(T) -> Value,
) -> Reply
where
    T: for<'r> FromRow<'r, MySqlRow> + Send + Unpin,
{
    let mut count = QueryBuilder::new(format!("SELECT COUNT(*) FROM {table} WHERE TRUE"));
    filters(&mut count);
    let total: i64 = count
        .build_query_scalar()
        .fetch_one(pool)
        .await
        .map_err(db_error)?;
    let mut items = Vec::new();
    if params.offset() < total {
        let mut query = QueryBuilder::new(format!("SELECT {fields} FROM {table} WHERE TRUE"));
        filters(&mut query);
        let order = if params.order_desc { "DESC" } else { "ASC" };
        query
            .push(format!(" ORDER BY {sort} {order}, id {order} LIMIT "))
            .push_bind(params.limit())
            .push(" OFFSET ")
            .push_bind(params.offset());
        let rows = query
            .build_query_as()
            .fetch_all(pool)
            .await
            .map_err(db_error)?;
        items.extend(rows.into_iter().map(payload));
    }
    let mut result = json!({"total": total, "page": params.page, "page_size": params.page_size});
    result["items"] = Value::Array(items);
    Ok(private_response(result))
}
