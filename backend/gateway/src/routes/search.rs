//! Public search and authenticated index health. Index rebuilds stay with the writers.
use std::collections::HashSet;
use std::env;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use axum::extract::{rejection::QueryRejection, Query, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::Response;
use axum::Json;
use chrono::{NaiveDateTime, Utc};
use futures_util::TryStreamExt;
use reqwest::{Client, Method, RequestBuilder};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::{FromRow, MySql, MySqlPool, QueryBuilder};

use crate::auth::AuthUser;
use crate::response::{ok, private_response, to_iso8601, ApiError};
use crate::AppState;

#[path = "../../../rust/src/search_text.rs"]
mod search_text;
use search_text::{extract_snippet_core, highlight_html_core};

pub(crate) struct Meili {
    client: Client,
    base: String,
    pub(crate) index_shares: bool,
}

fn flag(key: &str, fallback: bool) -> bool {
    match env::var(key) {
        Ok(value) if !value.trim().is_empty() => matches!(
            value.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "t" | "on" | "yes" | "y"
        ),
        _ => fallback,
    }
}

impl Meili {
    pub(crate) fn configured() -> Option<&'static Self> {
        static MEILI: OnceLock<Option<Meili>> = OnceLock::new();
        MEILI
            .get_or_init(|| {
                if !flag("MEILI_ENABLED", true) {
                    return None;
                }
                let base = env::var("MEILI_URL").unwrap_or_else(|_| "http://127.0.0.1:7700".into());
                let key = env::var("MEILI_MASTER_KEY").ok()?;
                let timeout = env::var("MEILI_TIMEOUT")
                    .ok()
                    .and_then(|value| value.parse::<u64>().ok())
                    .filter(|n| *n > 0)
                    .unwrap_or(5);
                Self::new(&base, &key, timeout, flag("SEARCH_INDEX_SHARES", false))
            })
            .as_ref()
    }

    fn new(url: &str, key: &str, timeout: u64, index_shares: bool) -> Option<Self> {
        if key.trim().is_empty() {
            return None;
        }
        let base = url.trim().trim_end_matches('/').to_owned();
        let mut headers = header::HeaderMap::new();
        let mut bearer = HeaderValue::from_str(&format!("Bearer {key}")).ok()?;
        bearer.set_sensitive(true);
        headers.insert(header::AUTHORIZATION, bearer);
        // Never forward a master key or a search term to a redirect target.
        let client = Client::builder()
            .timeout(Duration::from_secs(timeout))
            .redirect(reqwest::redirect::Policy::none())
            .default_headers(headers)
            .build()
            .ok()?;
        Some(Self {
            client,
            base,
            index_shares,
        })
    }

    pub(crate) fn request(&self, method: Method, path: &str) -> RequestBuilder {
        self.client.request(method, format!("{}{path}", self.base))
    }

    async fn stats(&self) -> Option<Value> {
        let health = response_json(self.request(Method::GET, "/health")).await?;
        if health["status"] != "available" {
            return None;
        }
        let mut stats = response_json(self.request(Method::GET, "/stats")).await?;
        stats["indexes"]
            .is_object()
            .then(|| stats["indexes"].take())
    }
}

async fn response_json(request: RequestBuilder) -> Option<Value> {
    let response = request.send().await.ok()?;
    if !response.status().is_success() {
        return None;
    }
    response.json().await.ok()
}

pub async fn index_status(_user: AuthUser) -> Response {
    let Some(meili) = Meili::configured() else {
        return private_response(json!({"enabled": false, "available": false}));
    };
    match meili.stats().await {
        Some(indexes) => private_response(json!({
            "enabled": true, "available": true, "indexes": indexes,
            "index_shares": meili.index_shares,
        })),
        None => private_response(
            json!({"enabled": true, "available": false, "error": "搜索服务暂不可用"}),
        ),
    }
}

#[derive(Default, Clone, Copy, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Kind {
    #[default]
    All,
    Post,
    Share,
    Question,
}

#[derive(Deserialize)]
pub struct SearchQuery {
    q: String,
    #[serde(default, rename = "type")]
    kind: Kind,
    exam_token: Option<String>,
    #[serde(default = "default_limit")]
    limit: u32,
    #[serde(default)]
    offset: u32,
}

fn default_limit() -> u32 {
    10
}

impl SearchQuery {
    fn validate(&mut self) -> Result<(), ApiError> {
        if !(1..=100).contains(&self.q.chars().count())
            || !(1..=50).contains(&self.limit)
            || self.offset > 1000
        {
            return Err(ApiError::param_invalid("参数校验失败"));
        }
        self.q = self.q.trim().to_owned();
        if self.q.is_empty() {
            return Err(ApiError::param_invalid("搜索关键词不能为空"));
        }
        if self.kind == Kind::Question && self.exam_token.as_deref().unwrap_or_default().is_empty()
        {
            return Err(ApiError::param_invalid(
                "检索题目需要提供 exam_token（考试题目仅在对应考试内可搜）",
            ));
        }
        Ok(())
    }

    fn wants(&self, kind: Kind) -> bool {
        self.kind == Kind::All || self.kind == kind
    }
}

#[derive(FromRow)]
struct Exam {
    id: i64,
    title: String,
    mode: i8,
    status: i8,
    start_at: Option<NaiveDateTime>,
    end_at: Option<NaiveDateTime>,
}

fn exam_not_found() -> ApiError {
    ApiError::new(StatusCode::NOT_FOUND, 33001, "考试不存在或已结束")
}

async fn open_exam(pool: &MySqlPool, token: &str) -> Result<Exam, ApiError> {
    let exam: Exam = sqlx::query_as(
        "SELECT id, title, mode, status, start_at, end_at FROM exams \
         WHERE token = ? AND deleted_at IS NULL LIMIT 1",
    )
    .bind(token)
    .fetch_optional(pool)
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?
    .ok_or_else(exam_not_found)?;
    let now = Utc::now().naive_utc();
    if exam.status == 0 {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            33003,
            "该考试尚未开放",
        ));
    }
    if exam.status != 1 || exam.end_at.is_some_and(|end| now >= end) {
        return Err(exam_not_found());
    }
    if exam.start_at.is_some_and(|start| now < start) {
        return Err(ApiError::new(StatusCode::FORBIDDEN, 33003, "考试尚未开始"));
    }
    if exam.mode != 1 {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            33006,
            "仅刷题模式支持题目检索",
        ));
    }
    Ok(exam)
}

#[derive(Serialize)]
struct Group {
    #[serde(rename = "type")]
    kind: Kind,
    label: String,
    total: u64,
    items: Vec<Value>,
}

pub async fn search(
    State(state): State<Arc<AppState>>,
    query: Result<Query<SearchQuery>, QueryRejection>,
) -> Result<Json<Value>, ApiError> {
    let Query(mut params) = query.map_err(|_| ApiError::param_invalid("参数校验失败"))?;
    params.validate()?;
    run(&state.db, &params, Meili::configured()).await
}

async fn run(
    pool: &MySqlPool,
    params: &SearchQuery,
    meili: Option<&Meili>,
) -> Result<Json<Value>, ApiError> {
    // Validate before checking engine availability, including type=all with a token.
    let exam = match params.exam_token.as_deref() {
        Some(token) if params.wants(Kind::Question) && !token.is_empty() => {
            Some(open_exam(pool, token).await?)
        }
        _ => None,
    };
    let indexed = match meili {
        Some(engine) => search_indexes(pool, engine, params, exam.as_ref()).await?,
        None => None,
    };
    let degraded = indexed.is_none();
    let mut groups = match indexed {
        Some(groups) => groups,
        None if params.wants(Kind::Post) => vec![search_sql(pool, params).await?],
        None => vec![],
    };
    let total: u64 = groups.iter().map(|g| g.total).sum();
    groups.retain(|g| !g.items.is_empty());
    Ok(ok(json!({
        "query": params.q, "kind": params.kind, "limit": params.limit, "offset": params.offset,
        "total": total, "groups": groups, "degraded": degraded,
    })))
}

enum Index<'a> {
    Posts,
    Questions(&'a Exam),
    Shares,
}

impl Index<'_> {
    fn spec(&self) -> (Kind, &'static str, String, Option<String>) {
        match self {
            Self::Posts => (
                Kind::Post,
                "posts",
                "博客文章".into(),
                Some("status = 1".into()),
            ),
            Self::Questions(exam) => (
                Kind::Question,
                "questions",
                format!("题目（{}）", exam.title),
                Some(format!("exam_id = {}", exam.id)),
            ),
            Self::Shares => (Kind::Share, "shares", "生活分享".into(), None),
        }
    }

    // Index updates are asynchronous. Discard stale documents after deletion, unpublishing,
    // rescheduling or replacing an exam's questions, even if the index still lists them.
    async fn visible_ids(
        &self,
        pool: &MySqlPool,
        hits: &[Value],
    ) -> Result<HashSet<i64>, ApiError> {
        let ids: Vec<_> = hits.iter().filter_map(document_id).collect();
        if ids.is_empty() {
            return Ok(HashSet::new());
        }
        let mut sql = match self {
            Self::Posts => QueryBuilder::new(
                "SELECT id FROM posts WHERE status = 1 AND published_at <= UTC_TIMESTAMP() AND id IN (",
            ),
            Self::Questions(exam) => {
                let mut sql = QueryBuilder::new("SELECT id FROM exam_questions WHERE exam_id = ");
                sql.push_bind(exam.id).push(" AND id IN (");
                sql
            }
            Self::Shares => QueryBuilder::new("SELECT id FROM shares WHERE id IN ("),
        };
        let mut args = sql.separated(", ");
        for id in ids {
            args.push_bind(id);
        }
        sql.push(")");
        let visible: Vec<i64> = sql
            .build_query_scalar()
            .fetch_all(pool)
            .await
            .map_err(|e| ApiError::internal(e.to_string()))?;
        Ok(visible.into_iter().collect())
    }
}

fn document_id(hit: &Value) -> Option<i64> {
    hit["id"]
        .as_i64()
        .or_else(|| hit["id"].as_str()?.parse().ok())
}

async fn search_indexes(
    pool: &MySqlPool,
    meili: &Meili,
    params: &SearchQuery,
    exam: Option<&Exam>,
) -> Result<Option<Vec<Group>>, ApiError> {
    let mut indexes = Vec::new();
    if params.wants(Kind::Post) {
        indexes.push(Index::Posts);
    }
    if let Some(exam) = exam {
        indexes.push(Index::Questions(exam));
    }
    if params.wants(Kind::Share) && meili.index_shares {
        indexes.push(Index::Shares);
    }

    let mut groups = Vec::new();
    for index in indexes {
        let (kind, uid, label, filter) = index.spec();
        let mut body = json!({
            "q": params.q,
            "limit": params.limit,
            "offset": params.offset,
            "attributesToHighlight": ["title", "summary", "stem", "content"],
            "showRankingScore": true,
        });
        if let Some(value) = filter {
            body["filter"] = json!(value);
        }
        let request = meili
            .request(Method::POST, &format!("/indexes/{uid}/search"))
            .json(&body);
        let Some(response) = response_json(request).await else {
            return Ok(None);
        };
        let Some(hits) = response["hits"].as_array() else {
            return Ok(None);
        };
        let visible = index.visible_ids(pool, hits).await?;
        let mut items = Vec::new();
        for hit in hits {
            if !document_id(hit).is_some_and(|id| visible.contains(&id)) {
                continue;
            }
            if let Index::Questions(exam) = &index {
                if hit["exam_id"].as_i64() != Some(exam.id) {
                    continue;
                }
            }
            items.push(public_hit(hit));
        }
        let total = response["estimatedTotalHits"]
            .as_u64()
            .unwrap_or(hits.len() as u64)
            .saturating_sub((hits.len() - items.len()) as u64);
        groups.push(Group {
            kind,
            label,
            total,
            items,
        });
    }
    Ok(Some(groups))
}

fn first_text<'a>(fields: &[&'a Value]) -> &'a str {
    fields
        .iter()
        .filter_map(|v| v.as_str())
        .find(|s| !s.is_empty())
        .unwrap_or_default()
}

// Keep the response allowlist explicit: never forward answer, analysis, options,
// raw document content, ranking metadata or other engine internals.
fn public_hit(doc: &Value) -> Value {
    let formatted = &doc["_formatted"];
    let tags = doc["tags"]
        .as_array()
        .filter(|t| !t.is_empty())
        .or_else(|| doc["knowledge_tags"].as_array());
    json!({
        "id": doc["id"],
        "title": first_text(&[&formatted["title"], &formatted["stem"], &doc["title"], &doc["stem"]]),
        "snippet": first_text(&[&formatted["content"], &formatted["summary"]]),
        "slug": doc["slug"],
        "tags": tags.map(Vec::as_slice).unwrap_or_default(),
        "category_name": doc["category_name"].as_str().unwrap_or_default(),
        "published_at": doc["published_at"],
        "exam_id": doc["exam_id"],
        "exam_title": doc["exam_title"],
        "order_no": doc["order_no"],
        "type": doc["type"],
        "type_label": doc["type_label"],
        "stem": doc["stem"],
        "score": doc["score"],
        "created_at": doc["created_at"],
        "mood": doc["mood"],
    })
}

#[derive(FromRow)]
struct Post {
    id: i64,
    title: String,
    slug: String,
    snippet: String,
    created_at: NaiveDateTime,
    published_at: NaiveDateTime,
}

fn matching_posts<'a>(
    select: &str,
    pattern: &'a str,
    now: NaiveDateTime,
) -> QueryBuilder<'a, MySql> {
    let mut sql = QueryBuilder::new(select.to_owned());
    sql.push(" FROM posts WHERE status = 1 AND published_at <= ")
        .push_bind(now)
        .push(" AND (title LIKE ")
        .push_bind(pattern)
        .push(" ESCAPE '!' OR summary LIKE ")
        .push_bind(pattern)
        .push(" ESCAPE '!' OR content LIKE ")
        .push_bind(pattern)
        .push(" ESCAPE '!')");
    sql
}

async fn search_sql(pool: &MySqlPool, params: &SearchQuery) -> Result<Group, ApiError> {
    let keyword = &params.q;
    let escaped = keyword
        .replace('!', "!!")
        .replace('%', "!%")
        .replace('_', "!_");
    let pattern = format!("%{escaped}%");
    let now = Utc::now().naive_utc();
    let total: i64 = matching_posts("SELECT COUNT(*)", &pattern, now)
        .build_query_scalar()
        .fetch_one(pool)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    let mut sql = matching_posts(
        "SELECT id, title, slug, COALESCE(NULLIF(summary,''), content, '') AS snippet, created_at, published_at",
        &pattern, now,
    );
    sql.push(" ORDER BY published_at DESC, id DESC LIMIT ")
        .push_bind(params.limit)
        .push(" OFFSET ")
        .push_bind(params.offset);
    // Large articles should not be retained together for the whole result page.
    let mut rows = sql.build_query_as::<Post>().fetch(pool);
    let mut items = Vec::new();
    while let Some(post) = rows
        .try_next()
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?
    {
        let snippet = extract_snippet_core(&post.snippet, keyword, 160);
        items.push(public_hit(&json!({
            "id": post.id,
            "title": highlight_html_core(&post.title, keyword),
            "_formatted": {"summary": highlight_html_core(&snippet, keyword)},
            "slug": post.slug,
            "created_at": to_iso8601(post.created_at),
            "published_at": to_iso8601(post.published_at),
        })));
    }
    Ok(Group {
        kind: Kind::Post,
        label: "博客文章".into(),
        total: total as u64,
        items,
    })
}

#[cfg(test)]
#[path = "search_tests.rs"]
mod tests;
