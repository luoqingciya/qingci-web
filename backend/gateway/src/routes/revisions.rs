//! 后台版本只读接口。正文和标签均来自当时的快照，不能用文章当前值覆盖。
use std::sync::Arc;

use axum::extract::rejection::PathRejection;
use axum::extract::{Path, State};
#[cfg(test)]
use axum::http::header;
use axum::response::Response;
use chrono::NaiveDateTime;
use serde_json::{json, Value};
use sqlx::types::Json;

use crate::auth::AuthUser;
use crate::response::{private_response, to_iso8601, ApiError};
use crate::AppState;

fn summaries(rows: Vec<(i64, String, NaiveDateTime)>) -> Value {
    Value::Array(
        rows.into_iter()
            .map(|(id, title, created_at)| {
                json!({"id": id, "title": title, "created_at": to_iso8601(created_at)})
            })
            .collect(),
    )
}

pub async fn list_revisions(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
    path: Result<Path<i64>, PathRejection>,
) -> Result<Response, ApiError> {
    let Path(post_id) = path.map_err(|_| ApiError::param_invalid("参数校验失败"))?;
    // 列表只读元数据，不拉取最多 30 份 LONGTEXT。
    let rows = sqlx::query_as(
        "SELECT id, title, created_at FROM post_revisions
         WHERE post_id = ? ORDER BY id DESC LIMIT 30",
    )
    .bind(post_id)
    .fetch_all(&state.db)
    .await
    .map_err(|e| ApiError::internal(format!("list post revisions: {e}")))?;
    Ok(private_response(summaries(rows)))
}

pub async fn get_revision(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
    path: Result<Path<(i64, i64)>, PathRejection>,
) -> Result<Response, ApiError> {
    let Path((post_id, revision_id)) = path.map_err(|_| ApiError::param_invalid("参数校验失败"))?;
    let Json(snapshot): Json<Value> =
        sqlx::query_scalar("SELECT snapshot FROM post_revisions WHERE post_id = ? AND id = ?")
            .bind(post_id)
            .bind(revision_id)
            .fetch_optional(&state.db)
            .await
            .map_err(|e| ApiError::internal(format!("load post revision: {e}")))?
            .ok_or_else(ApiError::post_not_found)?;
    Ok(private_response(snapshot))
}

#[cfg(test)]
mod tests {
    use super::*;
    use http_body_util::BodyExt;

    #[test]
    fn summaries_preserve_order_and_omit_snapshots() {
        let at = "2026-05-20T12:00:00".parse().unwrap();
        assert_eq!(summaries(vec![]), json!([]));
        assert_eq!(
            summaries(vec![(5, "新版".into(), at), (4, "旧版".into(), at)]),
            json!([
                {"id": 5, "title": "新版", "created_at": "2026-05-20T12:00:00Z"},
                {"id": 4, "title": "旧版", "created_at": "2026-05-20T12:00:00Z"}
            ])
        );
    }

    #[tokio::test]
    async fn private_snapshot_is_returned_as_an_object() {
        let snapshot = json!({"content": "恢复前\n原文", "tags": [{"id": 1}], "cover": null});
        let response = private_response(snapshot.clone());
        assert_eq!(
            response.headers()[header::CACHE_CONTROL],
            "private, no-store"
        );
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        assert_eq!(
            serde_json::from_slice::<Value>(&bytes).unwrap(),
            json!({"code": 0, "message": "ok", "data": snapshot})
        );
    }
}
