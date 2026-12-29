use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::Json;
use chrono::{DateTime, Datelike, Duration, NaiveDate, NaiveDateTime, Timelike, Utc};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::FromRow;

use super::{
    created, db_error, db_now, invalid, list_page, page, present, Filters, ItemId, Payload, Reply,
};
use crate::auth::AuthUser;
use crate::response::{private_response, to_iso8601, to_iso8601_opt, ApiError, RawPageQuery};
use crate::AppState;

pub(in crate::routes) const TODO_FIELDS: &str =
    "id, title, description, due_at, priority, status, created_at, updated_at";

#[derive(FromRow)]
pub(in crate::routes) struct TodoRow {
    id: i64,
    title: String,
    description: Option<String>,
    due_at: Option<NaiveDateTime>,
    priority: i8,
    status: i8,
    created_at: NaiveDateTime,
    updated_at: NaiveDateTime,
}

pub(in crate::routes) fn todo_payload(row: TodoRow, now: NaiveDateTime) -> Value {
    json!({
        "id": row.id, "title": row.title, "description": row.description,
        "due_at": to_iso8601_opt(row.due_at), "priority": row.priority, "status": row.status,
        "overdue": row.status == 0 && row.due_at.is_some_and(|date| date < now),
        "created_at": to_iso8601(row.created_at), "updated_at": to_iso8601(row.updated_at)
    })
}

fn missing() -> ApiError {
    ApiError::new(StatusCode::NOT_FOUND, 32001, "待办不存在")
}

// JS getTimezoneOffset 返回 UTC 减本地时间。今日使用当地零点开始的左闭右开区间。
pub(in crate::routes) fn day_bounds(
    now: NaiveDateTime,
    offset: i32,
) -> (NaiveDateTime, NaiveDateTime) {
    let offset = Duration::minutes(i64::from(offset));
    let start = (now - offset).date().and_time(chrono::NaiveTime::MIN) + offset;
    (start, start + Duration::days(1))
}

#[derive(Deserialize)]
pub(super) struct TodoQuery {
    #[serde(flatten)]
    page: RawPageQuery,
    status: Option<i8>,
    due: Option<String>,
    #[serde(default)]
    tz_offset_minutes: i32,
}

pub(super) async fn list(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
    query: Filters<TodoQuery>,
) -> Reply {
    let Query(q) = query.map_err(invalid)?;
    let params = page(&q.page)?;
    if !(-840..=840).contains(&q.tz_offset_minutes)
        || q.status.is_some_and(|s| !(0..=2).contains(&s))
    {
        return Err(invalid(()));
    }
    let now = Utc::now().naive_utc();
    let (from, until) = match q.due.as_deref() {
        Some("today") => {
            let (start, end) = day_bounds(now, q.tz_offset_minutes);
            (Some(start), Some(end))
        }
        Some("overdue") => (None, Some(now)),
        _ => (None, None),
    };
    let status = q.status.or(until.map(|_| 0));
    let sort = match params.sort_by.as_deref() {
        Some("updated_at") => "updated_at",
        Some("due_at") => "due_at",
        Some("priority") => "priority",
        Some("id") => "id",
        _ => "created_at",
    };
    list_page(
        &state.db,
        &params,
        TODO_FIELDS,
        "todos",
        sort,
        |sql| {
            if let Some(value) = status {
                sql.push(" AND status = ").push_bind(value);
            }
            if let Some(kw) = &params.keyword {
                sql.push(" AND (title LIKE ")
                    .push_bind(format!("%{kw}%"))
                    .push(" OR description LIKE ")
                    .push_bind(format!("%{kw}%"))
                    .push(")");
            }
            if let Some(start) = from {
                sql.push(" AND due_at >= ").push_bind(start);
            }
            if let Some(end) = until {
                sql.push(" AND due_at < ").push_bind(end);
            }
        },
        |row| todo_payload(row, now),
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
        "SELECT {TODO_FIELDS} FROM todos WHERE id = ?"
    )))
    .bind(id)
    .fetch_optional(&state.db)
    .await
    .map_err(db_error)?
    .ok_or_else(missing)?;
    Ok(private_response(todo_payload(row, Utc::now().naive_utc())))
}

/// 带时区的 ISO 8601 转为 UTC，未指定时区则视作 UTC。MySQL DATETIME 只保留整秒。
fn parse_due(value: &str) -> Result<NaiveDateTime, ApiError> {
    let time = DateTime::parse_from_rfc3339(value)
        .map(|dt| dt.naive_utc())
        .or_else(|_| value.parse::<NaiveDateTime>())
        .or_else(|_| NaiveDateTime::parse_from_str(value, "%Y-%m-%d %H:%M:%S%.f"))
        .or_else(|_| NaiveDateTime::parse_from_str(value, "%Y-%m-%dT%H:%M"))
        .or_else(|_| {
            value
                .parse::<NaiveDate>()
                .map(|d| d.and_time(chrono::NaiveTime::MIN))
        })
        .map_err(|_| ApiError::param_invalid("到期时间格式错误"))?;
    if !(1000..=9999).contains(&time.year()) || time.nanosecond() >= 1_000_000_000 {
        return Err(ApiError::param_invalid("到期时间超出范围"));
    }
    Ok(time.with_nanosecond(0).expect("zero nanoseconds"))
}

#[derive(Deserialize)]
pub(super) struct TodoEdit {
    #[serde(default, deserialize_with = "present")]
    title: Option<String>,
    #[serde(default, deserialize_with = "present")]
    description: Option<Option<String>>,
    #[serde(default, deserialize_with = "present")]
    due_at: Option<Option<String>>,
    #[serde(default, deserialize_with = "present")]
    priority: Option<i8>,
}

impl TodoEdit {
    fn apply(self, row: &mut TodoRow) -> Result<(), ApiError> {
        if self.title.is_none()
            && self.description.is_none()
            && self.due_at.is_none()
            && self.priority.is_none()
        {
            return Err(ApiError::param_invalid("没有需要更新的字段"));
        }
        if let Some(title) = self.title {
            if title.trim().is_empty() || title.chars().count() > 255 {
                return Err(ApiError::param_invalid("标题应为 1 到 255 个字符"));
            }
            row.title = title.trim().to_owned();
        }
        if let Some(value) = self.description {
            if value.as_ref().is_some_and(|v| v.len() > 65535) {
                return Err(ApiError::param_invalid("描述过长"));
            }
            row.description = value;
        }
        if let Some(value) = self.due_at {
            row.due_at = value.as_deref().map(parse_due).transpose()?;
        }
        if let Some(priority) = self.priority {
            if !(0..=3).contains(&priority) {
                return Err(ApiError::param_invalid("优先级范围为 0 到 3"));
            }
            row.priority = priority;
        }
        Ok(())
    }
}

pub(super) async fn create(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
    body: Payload<TodoEdit>,
) -> Reply {
    let Json(edit) = body.map_err(invalid)?;
    if edit.title.is_none() {
        return Err(ApiError::param_invalid("请填写标题"));
    }
    let now = db_now();
    let mut row = TodoRow {
        id: 0,
        title: String::new(),
        description: None,
        due_at: None,
        priority: 0,
        status: 0,
        created_at: now,
        updated_at: now,
    };
    edit.apply(&mut row)?;
    let result = sqlx::query(
        "INSERT INTO todos (title, description, due_at, priority, status, created_at, updated_at)
         VALUES (?, ?, ?, ?, 0, ?, ?)",
    )
    .bind(&row.title)
    .bind(&row.description)
    .bind(row.due_at)
    .bind(row.priority)
    .bind(now)
    .bind(now)
    .execute(&state.db)
    .await
    .map_err(db_error)?;
    row.id = result.last_insert_id() as i64;
    Ok(created(todo_payload(row, Utc::now().naive_utc())))
}

#[derive(Deserialize)]
pub(super) struct StatusEdit {
    status: i8,
}

pub(super) async fn status(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
    id: ItemId,
    body: Payload<StatusEdit>,
) -> Reply {
    let Path(id) = id.map_err(invalid)?;
    let Json(change) = body.map_err(invalid)?;
    if !(0..=2).contains(&change.status) {
        return Err(ApiError::param_invalid("状态范围为 0 到 2"));
    }
    modify(&state, id, |row| {
        row.status = change.status;
        Ok(())
    })
    .await
}

pub(super) async fn update(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
    id: ItemId,
    body: Payload<TodoEdit>,
) -> Reply {
    let Path(id) = id.map_err(invalid)?;
    let Json(edit) = body.map_err(invalid)?;
    modify(&state, id, |row| edit.apply(row)).await
}

async fn modify(
    state: &AppState,
    id: i64,
    edit: impl FnOnce(&mut TodoRow) -> Result<(), ApiError>,
) -> Reply {
    // 表单修改与勾选完成可以并发到达。先锁定同一行，再从最新值合并未提交的字段。
    let mut tx = state.db.begin().await.map_err(db_error)?;
    let mut row: TodoRow = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {TODO_FIELDS} FROM todos WHERE id = ? FOR UPDATE"
    )))
    .bind(id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_error)?
    .ok_or_else(missing)?;
    edit(&mut row)?;
    row.updated_at = db_now();
    sqlx::query(
        "UPDATE todos SET title = ?, description = ?, due_at = ?, priority = ?,
            status = ?, updated_at = ? WHERE id = ?",
    )
    .bind(&row.title)
    .bind(&row.description)
    .bind(row.due_at)
    .bind(row.priority)
    .bind(row.status)
    .bind(row.updated_at)
    .bind(id)
    .execute(&mut *tx)
    .await
    .map_err(db_error)?;
    tx.commit().await.map_err(db_error)?;
    Ok(private_response(todo_payload(row, Utc::now().naive_utc())))
}

pub(super) async fn delete(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
    id: ItemId,
) -> Reply {
    let Path(id) = id.map_err(invalid)?;
    let deleted = sqlx::query("DELETE FROM todos WHERE id = ?")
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
    fn iso_dates_and_client_day_boundaries() {
        let now = parse_due("2026-11-30T17:35:10Z").unwrap();
        assert_eq!(now, parse_due("2026-12-01T01:35:10.123+08:00").unwrap());
        assert_eq!(now, parse_due("2026-11-30T17:35:10").unwrap());
        let (start, end) = day_bounds(now, -480);
        assert_eq!(to_iso8601(start), "2026-11-30T16:00:00Z");
        assert_eq!(to_iso8601(end), "2026-12-01T16:00:00Z");
        assert!(parse_due("2026-11-31").is_err());
    }

    #[test]
    fn optional_input_can_be_cleared_without_resetting_unspecified_fields() {
        let edit: TodoEdit = serde_json::from_value(json!({"description": null})).unwrap();
        assert_eq!(edit.description, Some(None));
        assert_eq!(edit.due_at, None);
        assert!(serde_json::from_value::<TodoEdit>(json!({"title": null})).is_err());
        assert!(serde_json::from_value::<TodoEdit>(json!({"priority": null})).is_err());
    }
}
