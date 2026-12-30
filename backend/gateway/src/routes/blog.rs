use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::Json;
use chrono::{Datelike, NaiveDate, NaiveDateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::{FromRow, MySql, QueryBuilder};

use crate::response::{
    ok, page_response, to_iso8601, to_iso8601_opt, ApiError, PageParams, RawPageQuery,
};
use crate::AppState;

const POST_STATUS_PUBLISHED: i8 = 1;

#[derive(Debug, Deserialize)]
pub struct BlogListQuery {
    #[serde(flatten)]
    pub page: RawPageQuery,
    pub category: Option<String>,
    pub tag: Option<String>,
}

#[derive(Debug, Clone, Serialize, FromRow)]
pub(super) struct TaxonomyRow {
    pub(super) id: i64,
    pub(super) name: String,
    pub(super) slug: String,
}

#[derive(Debug, FromRow)]
struct PostTagJoinRow {
    post_id: i64,
    id: i64,
    name: String,
    slug: String,
}

#[derive(Debug, FromRow)]
pub(super) struct PostBriefRow {
    pub(super) id: i64,
    title: String,
    slug: String,
    summary: Option<String>,
    cover: Option<String>,
    category_id: Option<i64>,
    status: i8,
    published_at: Option<NaiveDateTime>,
    created_at: NaiveDateTime,
    updated_at: NaiveDateTime,
}

#[derive(Debug, FromRow)]
struct PostDetailRow {
    id: i64,
    title: String,
    slug: String,
    summary: Option<String>,
    content: String,
    cover: Option<String>,
    category_id: Option<i64>,
    status: i8,
    published_at: Option<NaiveDateTime>,
    created_at: NaiveDateTime,
    updated_at: NaiveDateTime,
}

#[derive(Debug, Serialize, FromRow)]
struct NeighborRow {
    slug: String,
    title: String,
}

#[derive(Debug, FromRow)]
struct ArchiveEntryRow {
    slug: String,
    title: String,
    published_at: Option<NaiveDateTime>,
}

#[derive(Debug, Serialize)]
struct ArchivePostOut {
    slug: String,
    title: String,
    published_at: Option<String>,
}

#[derive(Debug, Serialize)]
struct ArchiveYearGroup {
    year: i32,
    total: usize,
    posts: Vec<ArchivePostOut>,
}

pub(super) fn serialize_brief(
    post: &PostBriefRow,
    categories: &HashMap<i64, TaxonomyRow>,
    tags_by_post: &HashMap<i64, Vec<TaxonomyRow>>,
) -> Value {
    let category = post
        .category_id
        .and_then(|cid| categories.get(&cid))
        .map(|c| json!({ "id": c.id, "name": c.name, "slug": c.slug }))
        .unwrap_or(Value::Null);
    let tags = tags_by_post.get(&post.id).cloned().unwrap_or_default();
    json!({
        "id": post.id,
        "title": post.title,
        "slug": post.slug,
        "summary": post.summary,
        "cover": post.cover,
        "category": category,
        "tags": tags,
        "status": post.status,
        "published_at": to_iso8601_opt(post.published_at),
        "created_at": to_iso8601(post.created_at),
        "updated_at": to_iso8601(post.updated_at),
    })
}

pub(super) async fn load_taxonomy(
    pool: &sqlx::MySqlPool,
    posts: &[PostBriefRow],
) -> Result<(HashMap<i64, TaxonomyRow>, HashMap<i64, Vec<TaxonomyRow>>), ApiError> {
    if posts.is_empty() {
        return Ok((HashMap::new(), HashMap::new()));
    }

    let post_ids: Vec<i64> = posts.iter().map(|p| p.id).collect();
    let cat_ids: Vec<i64> = posts
        .iter()
        .filter_map(|p| p.category_id)
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();

    let mut categories = HashMap::new();
    if !cat_ids.is_empty() {
        let mut qb: QueryBuilder<MySql> =
            QueryBuilder::new("SELECT id, name, slug FROM categories WHERE id IN (");
        let mut sep = qb.separated(", ");
        for id in &cat_ids {
            sep.push_bind(id);
        }
        sep.push_unseparated(")");
        let rows: Vec<TaxonomyRow> = qb
            .build_query_as()
            .fetch_all(pool)
            .await
            .map_err(|e| ApiError::internal(format!("load categories failed: {e}")))?;
        for row in rows {
            categories.insert(row.id, row);
        }
    }

    let mut qb: QueryBuilder<MySql> = QueryBuilder::new(
        "SELECT pt.post_id, t.id, t.name, t.slug \
         FROM post_tags pt INNER JOIN tags t ON t.id = pt.tag_id \
         WHERE pt.post_id IN (",
    );
    let mut sep = qb.separated(", ");
    for id in &post_ids {
        sep.push_bind(id);
    }
    sep.push_unseparated(") ORDER BY t.name ASC");

    let tag_rows: Vec<PostTagJoinRow> = qb
        .build_query_as()
        .fetch_all(pool)
        .await
        .map_err(|e| ApiError::internal(format!("load post tags failed: {e}")))?;

    let mut tags_by_post: HashMap<i64, Vec<TaxonomyRow>> = HashMap::new();
    for tr in tag_rows {
        tags_by_post
            .entry(tr.post_id)
            .or_default()
            .push(TaxonomyRow {
                id: tr.id,
                name: tr.name,
                slug: tr.slug,
            });
    }

    Ok((categories, tags_by_post))
}

pub(super) fn resolve_post_sort_col(sort_by: Option<&str>) -> &'static str {
    match sort_by {
        Some("created_at") => "p.created_at",
        Some("updated_at") => "p.updated_at",
        Some("published_at") => "p.published_at",
        Some("title") => "p.title",
        Some("id") => "p.id",
        _ => "p.published_at",
    }
}

fn push_post_filters(
    qb: &mut QueryBuilder<MySql>,
    now: NaiveDateTime,
    category_id: Option<i64>,
    tag_id: Option<i64>,
    keyword: Option<&str>,
) {
    if tag_id.is_some() {
        qb.push(" INNER JOIN post_tags pt ON pt.post_id = p.id");
    }
    qb.push(" WHERE p.status = ");
    qb.push_bind(POST_STATUS_PUBLISHED);
    qb.push(" AND p.published_at IS NOT NULL AND p.published_at <= ");
    qb.push_bind(now);
    if let Some(cid) = category_id {
        qb.push(" AND p.category_id = ");
        qb.push_bind(cid);
    }
    if let Some(tid) = tag_id {
        qb.push(" AND pt.tag_id = ");
        qb.push_bind(tid);
    }
    if let Some(kw) = keyword {
        let pattern = format!("%{kw}%");
        qb.push(" AND (p.title LIKE ");
        qb.push_bind(pattern.clone());
        qb.push(" OR p.summary LIKE ");
        qb.push_bind(pattern);
        qb.push(")");
    }
}

pub async fn list_posts(
    State(state): State<Arc<AppState>>,
    Query(query): Query<BlogListQuery>,
) -> Result<Json<Value>, ApiError> {
    let params = PageParams::from_raw(&query.page)?;
    let now = Utc::now().naive_utc();

    let category_id = match query.category.as_deref().filter(|s| !s.is_empty()) {
        Some(slug) => {
            let id: Option<i64> = sqlx::query_scalar("SELECT id FROM categories WHERE slug = ?")
                .bind(slug)
                .fetch_optional(&state.db)
                .await
                .map_err(|e| ApiError::internal(format!("lookup category failed: {e}")))?;
            Some(id.ok_or_else(ApiError::category_not_found)?)
        }
        None => None,
    };

    let tag_id = match query.tag.as_deref().filter(|s| !s.is_empty()) {
        Some(slug) => {
            let id: Option<i64> = sqlx::query_scalar("SELECT id FROM tags WHERE slug = ?")
                .bind(slug)
                .fetch_optional(&state.db)
                .await
                .map_err(|e| ApiError::internal(format!("lookup tag failed: {e}")))?;
            Some(id.ok_or_else(ApiError::tag_not_found)?)
        }
        None => None,
    };

    let mut count_qb: QueryBuilder<MySql> = QueryBuilder::new("SELECT COUNT(*) FROM posts p");
    push_post_filters(
        &mut count_qb,
        now,
        category_id,
        tag_id,
        params.keyword.as_deref(),
    );
    let total: i64 = count_qb
        .build_query_scalar()
        .fetch_one(&state.db)
        .await
        .map_err(|e| ApiError::internal(format!("count posts failed: {e}")))?;

    if total == 0 {
        return Ok(page_response(Vec::<Value>::new(), 0, &params));
    }

    let sort_col = resolve_post_sort_col(params.sort_by.as_deref());
    let dir = if params.order_desc { "DESC" } else { "ASC" };

    let mut data_qb: QueryBuilder<MySql> = QueryBuilder::new(
        "SELECT p.id, p.title, p.slug, p.summary, p.cover, p.category_id, p.status, \
         p.published_at, p.created_at, p.updated_at FROM posts p",
    );
    push_post_filters(
        &mut data_qb,
        now,
        category_id,
        tag_id,
        params.keyword.as_deref(),
    );
    data_qb.push(format!(" ORDER BY {sort_col} {dir}, p.id {dir} LIMIT "));
    data_qb.push_bind(params.limit());
    data_qb.push(" OFFSET ");
    data_qb.push_bind(params.offset());

    let rows: Vec<PostBriefRow> = data_qb
        .build_query_as()
        .fetch_all(&state.db)
        .await
        .map_err(|e| ApiError::internal(format!("list posts failed: {e}")))?;

    let (categories, tags_by_post) = load_taxonomy(&state.db, &rows).await?;
    let items: Vec<Value> = rows
        .iter()
        .map(|p| serialize_brief(p, &categories, &tags_by_post))
        .collect();

    Ok(page_response(items, total, &params))
}

pub(crate) async fn get_post(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    client: crate::identity::Client,
) -> Result<Json<Value>, ApiError> {
    let now = Utc::now().naive_utc();
    let post: Option<PostDetailRow> = sqlx::query_as(
        "SELECT id, title, slug, summary, content, cover, category_id, status, \
         published_at, created_at, updated_at FROM posts WHERE slug = ? OR id = (SELECT post_id FROM post_aliases WHERE slug = ?) ORDER BY slug = ? DESC LIMIT 1",
    )
    .bind(&slug).bind(&slug).bind(&slug)
    .fetch_optional(&state.db)
    .await
    .map_err(|e| ApiError::internal(format!("get post failed: {e}")))?;

    let post = post.ok_or_else(ApiError::post_not_found)?;
    let Some(published_at) = post.published_at else {
        return Err(ApiError::post_not_found());
    };
    if post.status != POST_STATUS_PUBLISHED || published_at > now {
        return Err(ApiError::post_not_found());
    }

    // The router replaces an old slug and then loads the canonical article. Count only the latter.
    if post.slug == slug {
        sqlx::query("UPDATE posts SET views = views + 1 WHERE id = ?")
            .bind(post.id)
            .execute(&state.db)
            .await
            .map_err(|e| ApiError::internal(format!("increment post views failed: {e}")))?;
    }
    let views: i64 = sqlx::query_scalar("SELECT views FROM posts WHERE id = ?")
        .bind(post.id)
        .fetch_one(&state.db)
        .await
        .map_err(|e| ApiError::internal(format!("fetch post views failed: {e}")))?;

    let category: Option<TaxonomyRow> = match post.category_id {
        Some(cid) => sqlx::query_as("SELECT id, name, slug FROM categories WHERE id = ?")
            .bind(cid)
            .fetch_optional(&state.db)
            .await
            .map_err(|e| ApiError::internal(format!("load post category failed: {e}")))?,
        None => None,
    };

    let tags: Vec<TaxonomyRow> = sqlx::query_as(
        "SELECT t.id, t.name, t.slug FROM post_tags pt \
         INNER JOIN tags t ON t.id = pt.tag_id \
         WHERE pt.post_id = ? ORDER BY t.name ASC",
    )
    .bind(post.id)
    .fetch_all(&state.db)
    .await
    .map_err(|e| ApiError::internal(format!("load post tags failed: {e}")))?;

    // prev = 列表上方那篇（更新），next = 列表下方那篇（更旧）
    let prev: Option<NeighborRow> = sqlx::query_as(
        "SELECT slug, title FROM posts \
         WHERE status = ? AND published_at IS NOT NULL AND published_at <= ? \
         AND id != ? AND (published_at > ? OR (published_at = ? AND id > ?)) \
         ORDER BY published_at ASC, id ASC LIMIT 1",
    )
    .bind(POST_STATUS_PUBLISHED)
    .bind(now)
    .bind(post.id)
    .bind(published_at)
    .bind(published_at)
    .bind(post.id)
    .fetch_optional(&state.db)
    .await
    .map_err(|e| ApiError::internal(format!("load prev post failed: {e}")))?;

    let next: Option<NeighborRow> = sqlx::query_as(
        "SELECT slug, title FROM posts \
         WHERE status = ? AND published_at IS NOT NULL AND published_at <= ? \
         AND id != ? AND (published_at < ? OR (published_at = ? AND id < ?)) \
         ORDER BY published_at DESC, id DESC LIMIT 1",
    )
    .bind(POST_STATUS_PUBLISHED)
    .bind(now)
    .bind(post.id)
    .bind(published_at)
    .bind(published_at)
    .bind(post.id)
    .fetch_optional(&state.db)
    .await
    .map_err(|e| ApiError::internal(format!("load next post failed: {e}")))?;

    let related: Vec<NeighborRow> = if tags.is_empty() {
        Vec::new()
    } else {
        let mut qb: QueryBuilder<MySql> = QueryBuilder::new(
            "SELECT p.slug, p.title FROM posts p \
             INNER JOIN post_tags pt ON pt.post_id = p.id \
             WHERE p.status = ",
        );
        qb.push_bind(POST_STATUS_PUBLISHED);
        qb.push(" AND p.published_at IS NOT NULL AND p.published_at <= ");
        qb.push_bind(now);
        qb.push(" AND p.id != ");
        qb.push_bind(post.id);
        qb.push(" AND pt.tag_id IN (");
        let mut sep = qb.separated(", ");
        for t in &tags {
            sep.push_bind(t.id);
        }
        sep.push_unseparated(
            ") GROUP BY p.id ORDER BY COUNT(pt.tag_id) DESC, p.published_at DESC, p.id DESC LIMIT 3",
        );
        qb.build_query_as()
            .fetch_all(&state.db)
            .await
            .map_err(|e| ApiError::internal(format!("load related posts failed: {e}")))?
    };

    // Count one successful article fetch. Statistics must never block article delivery.
    if post.slug == slug {
        if let Err(e) = super::analytics::record(&state, &client, "blog-post", post.id).await {
            tracing::warn!("浏览统计写入失败: {e:?}");
        }
    }
    Ok(ok(json!({
        "id": post.id,
        "title": post.title,
        "slug": post.slug,
        "summary": post.summary,
        "content": post.content,
        "cover": post.cover,
        "category": category,
        "tags": tags,
        "status": post.status,
        "views": views,
        "published_at": to_iso8601(published_at),
        "created_at": to_iso8601(post.created_at),
        "updated_at": to_iso8601(post.updated_at),
        "prev": prev,
        "next": next,
        "related": related,
    })))
}

pub async fn list_categories(State(state): State<Arc<AppState>>) -> Result<Json<Value>, ApiError> {
    let rows: Vec<TaxonomyRow> =
        sqlx::query_as("SELECT id, name, slug FROM categories ORDER BY name ASC")
            .fetch_all(&state.db)
            .await
            .map_err(|e| ApiError::internal(format!("list categories failed: {e}")))?;
    Ok(ok(rows))
}

pub async fn list_tags(State(state): State<Arc<AppState>>) -> Result<Json<Value>, ApiError> {
    let rows: Vec<TaxonomyRow> =
        sqlx::query_as("SELECT id, name, slug FROM tags ORDER BY name ASC")
            .fetch_all(&state.db)
            .await
            .map_err(|e| ApiError::internal(format!("list tags failed: {e}")))?;
    Ok(ok(rows))
}

pub async fn list_archive(State(state): State<Arc<AppState>>) -> Result<Json<Value>, ApiError> {
    let now = Utc::now().naive_utc();
    let rows: Vec<(Option<NaiveDateTime>,)> = sqlx::query_as(
        "SELECT published_at FROM posts \
         WHERE status = ? AND published_at IS NOT NULL AND published_at <= ?",
    )
    .bind(POST_STATUS_PUBLISHED)
    .bind(now)
    .fetch_all(&state.db)
    .await
    .map_err(|e| ApiError::internal(format!("list archive failed: {e}")))?;

    let mut counts: BTreeMap<i32, i64> = BTreeMap::new();
    for (stamp,) in rows {
        if let Some(dt) = stamp {
            *counts.entry(dt.year()).or_insert(0) += 1;
        }
    }
    let items: Vec<Value> = counts
        .into_iter()
        .rev()
        .map(|(year, total)| json!({ "year": year, "total": total }))
        .collect();
    Ok(ok(items))
}

pub async fn list_archive_grouped(
    State(state): State<Arc<AppState>>,
) -> Result<Json<Value>, ApiError> {
    let now = Utc::now().naive_utc();
    let rows: Vec<ArchiveEntryRow> = sqlx::query_as(
        "SELECT slug, title, published_at FROM posts \
         WHERE status = ? AND published_at IS NOT NULL AND published_at <= ? \
         ORDER BY published_at DESC, id DESC",
    )
    .bind(POST_STATUS_PUBLISHED)
    .bind(now)
    .fetch_all(&state.db)
    .await
    .map_err(|e| ApiError::internal(format!("list archive grouped failed: {e}")))?;

    let mut grouped: BTreeMap<i32, Vec<ArchivePostOut>> = BTreeMap::new();
    for row in rows {
        if let Some(dt) = row.published_at {
            grouped.entry(dt.year()).or_default().push(ArchivePostOut {
                slug: row.slug,
                title: row.title,
                published_at: Some(to_iso8601(dt)),
            });
        }
    }

    let result: Vec<ArchiveYearGroup> = grouped
        .into_iter()
        .rev()
        .map(|(year, posts)| ArchiveYearGroup {
            year,
            total: posts.len(),
            posts,
        })
        .collect();
    Ok(ok(result))
}

pub async fn list_archive_year(
    State(state): State<Arc<AppState>>,
    Path(year): Path<i32>,
) -> Result<Json<Value>, ApiError> {
    if !(1900..=9999).contains(&year) {
        return Err(ApiError::param_invalid("year 必须在 1900–9999 之间"));
    }
    let start = NaiveDate::from_ymd_opt(year, 1, 1)
        .and_then(|d| d.and_hms_opt(0, 0, 0))
        .ok_or_else(|| ApiError::param_invalid("无效年份"))?;
    let end = NaiveDate::from_ymd_opt(year + 1, 1, 1)
        .and_then(|d| d.and_hms_opt(0, 0, 0))
        .ok_or_else(|| ApiError::param_invalid("无效年份"))?;
    let now = Utc::now().naive_utc();

    let rows: Vec<PostBriefRow> = sqlx::query_as(
        "SELECT id, title, slug, summary, cover, category_id, status, \
         published_at, created_at, updated_at FROM posts \
         WHERE status = ? AND published_at IS NOT NULL AND published_at <= ? \
         AND published_at >= ? AND published_at < ? \
         ORDER BY published_at DESC, id DESC",
    )
    .bind(POST_STATUS_PUBLISHED)
    .bind(now)
    .bind(start)
    .bind(end)
    .fetch_all(&state.db)
    .await
    .map_err(|e| ApiError::internal(format!("list archive year failed: {e}")))?;

    let (categories, tags_by_post) = load_taxonomy(&state.db, &rows).await?;
    let items: Vec<Value> = rows
        .iter()
        .map(|p| serialize_brief(p, &categories, &tags_by_post))
        .collect();
    Ok(ok(items))
}
