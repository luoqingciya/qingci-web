//! 单账号工作台。仪表盘包含草稿和考试信息，仅已登录的站点所有者可读取。
use std::collections::HashMap;
use std::sync::Arc;

use axum::extract::{rejection::QueryRejection, Query, State};
use axum::response::Response;
use chrono::{SecondsFormat, Utc};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::{FromRow, MySqlConnection, Row};

use super::blog::{serialize_brief, PostBriefRow, TaxonomyRow};
use super::share::{serialize_share, ShareRow};
use super::workspace::{day_bounds, todo_payload, TodoRow, TODO_FIELDS};
use crate::auth::AuthUser;
use crate::response::{private_response, ApiError};
use crate::AppState;

const PREVIEW: i64 = 5;

#[derive(Deserialize)]
pub struct DashboardQuery {
    #[serde(default)]
    tz_offset_minutes: i32,
}

fn db_error(e: sqlx::Error) -> ApiError {
    ApiError::internal(format!("dashboard: {e}"))
}

async fn recent_posts(conn: &mut MySqlConnection) -> Result<Vec<Value>, sqlx::Error> {
    // 先按文章截取五条，再展开分类与标签。避免多标签文章挤掉后面的文章，不读取正文。
    let rows = sqlx::query(
        "SELECT p.*, c.id AS cid, c.name AS cname, c.slug AS cslug,
                t.id AS tid, t.name AS tname, t.slug AS tslug
         FROM (SELECT id, title, slug, summary, cover, category_id, status,
                      published_at, created_at, updated_at
               FROM posts ORDER BY updated_at DESC, id DESC LIMIT ?) p
         LEFT JOIN categories c ON c.id = p.category_id
         LEFT JOIN post_tags pt ON pt.post_id = p.id
         LEFT JOIN tags t ON t.id = pt.tag_id
         ORDER BY p.updated_at DESC, p.id DESC, t.name, t.id",
    )
    .bind(PREVIEW)
    .fetch_all(conn)
    .await?;
    let mut posts: Vec<PostBriefRow> = Vec::new();
    let mut categories = HashMap::new();
    let mut tags: HashMap<i64, Vec<TaxonomyRow>> = HashMap::new();
    for row in rows {
        let post_id: i64 = row.try_get("id")?;
        if posts.last().map(|p| p.id) != Some(post_id) {
            posts.push(PostBriefRow::from_row(&row)?);
            if let Some(id) = row.try_get::<Option<i64>, _>("cid")? {
                categories.insert(
                    id,
                    TaxonomyRow {
                        id,
                        name: row.try_get("cname")?,
                        slug: row.try_get("cslug")?,
                    },
                );
            }
        }
        if let Some(id) = row.try_get::<Option<i64>, _>("tid")? {
            tags.entry(post_id).or_default().push(TaxonomyRow {
                id,
                name: row.try_get("tname")?,
                slug: row.try_get("tslug")?,
            });
        }
    }
    Ok(posts
        .iter()
        .map(|p| serialize_brief(p, &categories, &tags))
        .collect())
}

#[derive(FromRow, serde::Serialize)]
struct ReviewGroup {
    exam_id: i64,
    title: String,
    count: i64,
    #[serde(skip)]
    total: i64,
}

pub async fn dashboard(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
    query: Result<Query<DashboardQuery>, QueryRejection>,
) -> Result<Response, ApiError> {
    let invalid = || ApiError::param_invalid("参数校验失败");
    let Query(query) = query.map_err(|_| invalid())?;
    if !(-840..=840).contains(&query.tz_offset_minutes) {
        return Err(invalid());
    }
    let now = Utc::now().naive_utc();
    let (start, end) = day_bounds(now, query.tz_offset_minutes);

    // 五次查询共用一个连接和同一读快照。不为预览列表查询分页总数。
    let mut tx = state.db.begin().await.map_err(db_error)?;
    let posts = recent_posts(&mut tx).await.map_err(db_error)?;
    let shares = sqlx::query_as::<_, ShareRow>(
        "SELECT id, content, images, mood, created_at FROM shares
         ORDER BY created_at DESC, id DESC LIMIT ?",
    )
    .bind(PREVIEW)
    .fetch_all(&mut *tx)
    .await
    .map_err(db_error)?;

    // 今日到期和逾期允许重叠，日期范围与待办列表共用客户端的左闭右开日界线。
    let (pending, due_today, overdue, notes, drafts): (i64, i64, i64, i64, i64) = sqlx::query_as(
        "SELECT COUNT(*), COUNT(CASE WHEN due_at >= ? AND due_at < ? THEN 1 END),
                COUNT(CASE WHEN due_at < ? THEN 1 END), (SELECT COUNT(*) FROM notes),
                (SELECT COUNT(*) FROM posts WHERE status = 0)
         FROM todos WHERE status = 0",
    )
    .bind(start)
    .bind(end)
    .bind(now)
    .fetch_one(&mut *tx)
    .await
    .map_err(db_error)?;
    let due = sqlx::query_as::<_, TodoRow>(sqlx::AssertSqlSafe(format!(
        "SELECT {TODO_FIELDS} FROM todos WHERE status = 0 AND due_at < ?
         ORDER BY due_at, priority DESC, id LIMIT ?"
    )))
    .bind(end)
    .bind(PREVIEW)
    .fetch_all(&mut *tx)
    .await
    .map_err(db_error)?;

    // 窗口函数先统计所有考试的待评答卷，再取前五组，排除回收站。
    let groups = sqlx::query_as::<_, ReviewGroup>(
        "SELECT e.id AS exam_id, e.title, COUNT(*) AS count,
                CAST(SUM(COUNT(*)) OVER () AS SIGNED) AS total
         FROM exam_submissions s JOIN exams e ON e.id = s.exam_id
         WHERE s.status = 1 AND e.deleted_at IS NULL
         GROUP BY e.id, e.title ORDER BY COUNT(*) DESC, e.id DESC LIMIT ?",
    )
    .bind(PREVIEW)
    .fetch_all(&mut *tx)
    .await
    .map_err(db_error)?;
    tx.commit().await.map_err(db_error)?;

    Ok(private_response(json!({
        "recent_posts": posts,
        "recent_shares": shares.into_iter().map(serialize_share).collect::<Vec<_>>(),
        "todos": {"pending":pending, "due_today":due_today, "overdue":overdue},
        "notes_count": notes,
        "drafts_count": drafts,
        "pending_reviews": groups.first().map_or(0, |g| g.total),
        "review_groups": groups,
        "due_tasks": due.into_iter().map(|row| todo_payload(row, now)).collect::<Vec<_>>(),
        "generated_at": now.and_utc().to_rfc3339_opts(SecondsFormat::Micros, true),
    })))
}
