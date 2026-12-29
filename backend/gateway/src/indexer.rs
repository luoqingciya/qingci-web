//! Rebuild one bounded batch at a time; acknowledge the actual Meilisearch task result.
use crate::{
    auth::AuthUser,
    response::{ok, ApiError},
    routes::search::Meili,
    AppState,
};
use axum::{extract::State, http::StatusCode, Json};
use reqwest::{Method, RequestBuilder};
use serde_json::{json, Value};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Duration,
};
use tokio::{
    sync::{Mutex, Semaphore},
    time::sleep,
};
pub(crate) static LOCK: Mutex<()> = Mutex::const_new(());

fn unavailable() -> ApiError {
    ApiError::new(
        StatusCode::SERVICE_UNAVAILABLE,
        10503,
        "搜索服务不可用或索引更新失败",
    )
}
async fn request(req: RequestBuilder) -> Result<Value, ApiError> {
    req.send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|_| unavailable())?
        .json()
        .await
        .map_err(|_| unavailable())
}
async fn wait(m: &Meili, req: RequestBuilder) -> Result<(), ApiError> {
    let task = request(req).await?["taskUid"]
        .as_i64()
        .ok_or_else(unavailable)?;
    let end = tokio::time::Instant::now() + Duration::from_secs(120);
    while tokio::time::Instant::now() < end {
        let v = request(m.request(Method::GET, &format!("/tasks/{task}"))).await?;
        match v["status"].as_str() {
            Some("succeeded") => return Ok(()),
            Some("enqueued" | "processing") => sleep(Duration::from_millis(90)).await,
            _ => return Err(unavailable()),
        }
    }
    Err(unavailable())
}
const POSTS:&str="SELECT p.id,JSON_OBJECT('id',CAST(p.id AS CHAR),'slug',p.slug,'title',p.title,'summary',COALESCE(p.summary,''),'content',p.content,'cover',p.cover,'status',p.status,'category_id',COALESCE(p.category_id,0),'category_name',COALESCE(c.name,''),'tags',COALESCE((SELECT JSON_ARRAYAGG(t.name) FROM tags t INNER JOIN post_tags pt ON pt.tag_id=t.id WHERE pt.post_id=p.id),JSON_ARRAY()),'published_at',DATE_FORMAT(p.published_at,'%Y-%m-%dT%H:%i:%sZ'),'published_ts',UNIX_TIMESTAMP(p.published_at),'created_ts',UNIX_TIMESTAMP(p.created_at)) FROM posts p LEFT JOIN categories c ON p.category_id=c.id WHERE p.status=1 AND p.published_at<=UTC_TIMESTAMP() AND p.id";
const QUESTIONS:&str="SELECT q.id,JSON_OBJECT('id',CAST(q.id AS CHAR),'exam_id',q.exam_id,'exam_title',e.title,'type',q.type,'order_no',q.order_no,'type_label',ELT(q.type,'单选','多选','判断','填空','代码','简答'),'stem',q.stem,'options',COALESCE(q.options,JSON_ARRAY()),'knowledge_tags',COALESCE(q.knowledge_tags,JSON_ARRAY()),'score',q.score) FROM exam_questions q JOIN exams e ON e.id=q.exam_id WHERE q.id";
const SHARES:&str="SELECT id,JSON_OBJECT('id',CAST(id AS CHAR),'content',content,'mood',mood,'images',COALESCE(images,JSON_ARRAY()),'created_at',DATE_FORMAT(created_at,'%Y-%m-%dT%H:%i:%sZ'),'created_ts',UNIX_TIMESTAMP(created_at)) FROM shares WHERE id";
pub async fn rebuild(
    _: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Result<Json<Value>, ApiError> {
    rebuild_db(&state, false).await.map(ok)
}
pub async fn rebuild_db(s: &AppState, missing_only: bool) -> Result<Value, ApiError> {
    let _lock = LOCK.lock().await;
    rebuild_locked(s, missing_only, None).await
}
async fn rebuild_locked(
    s: &AppState,
    missing_only: bool,
    only: Option<&str>,
) -> Result<Value, ApiError> {
    let m = Meili::configured().ok_or_else(unavailable)?;
    let mut counts = json!({});
    let mut indexes = vec![];
    for (uid, sql, searchable, filters, sort) in [
        (
            "posts",
            POSTS,
            json!(["title", "summary", "content", "tags"]),
            json!(["status", "category_id"]),
            json!(["published_ts", "created_ts"]),
        ),
        (
            "questions",
            QUESTIONS,
            json!(["stem", "knowledge_tags", "exam_title"]),
            json!(["exam_id", "type"]),
            json!(["order_no"]),
        ),
        (
            "shares",
            SHARES,
            json!(["content", "mood"]),
            json!([]),
            json!(["created_ts"]),
        ),
    ] {
        if only.is_some_and(|index| index != uid) || (uid == "shares" && !m.index_shares) {
            continue;
        }
        let base = format!("/indexes/{uid}");
        let response = m
            .request(Method::GET, &base)
            .send()
            .await
            .map_err(|_| unavailable())?;
        if response.status() == StatusCode::NOT_FOUND {
            wait(
                m,
                m.request(Method::POST, "/indexes")
                    .json(&json!({"uid":uid,"primaryKey":"id"})),
            )
            .await?;
        } else if !response.status().is_success() {
            return Err(unavailable());
        } else if missing_only {
            continue;
        }
        // Keep serving the previous index until the entire replacement is ready.
        let stage = format!("qingci_stage_{uid}");
        let target = format!("/indexes/{stage}");
        let old = m
            .request(Method::GET, &target)
            .send()
            .await
            .map_err(|_| unavailable())?;
        if old.status().is_success() {
            wait(m, m.request(Method::DELETE, &target)).await?;
        } else if old.status() != StatusCode::NOT_FOUND {
            return Err(unavailable());
        }
        wait(
            m,
            m.request(Method::POST, "/indexes")
                .json(&json!({"uid":stage,"primaryKey":"id"})),
        )
        .await?;
        let settings = json!({
            "searchableAttributes":searchable,
            "filterableAttributes":filters,
            "sortableAttributes":sort
        });
        let result = async {
            wait(
                m,
                m.request(Method::PATCH, &format!("{target}/settings"))
                    .json(&settings),
            )
            .await?;
            let mut after = 0i64;
            let mut total = 0usize;
            let query = format!("{sql} > ? ORDER BY 1 LIMIT 50");
            loop {
                let rows: Vec<(i64, sqlx::types::Json<Value>)> =
                    sqlx::query_as(sqlx::AssertSqlSafe(query.as_str()))
                        .bind(after)
                        .fetch_all(&s.db)
                        .await?;
                let Some(last) = rows.last() else { break };
                after = last.0;
                total += rows.len();
                let documents: Vec<_> = rows.into_iter().map(|(_, doc)| doc.0).collect();
                let request = m
                    .request(Method::POST, &format!("{target}/documents"))
                    .json(&documents);
                // The request owns the encoded batch. Release the source texts before polling.
                drop(documents);
                wait(m, request).await?;
            }
            let swap = json!([{"indexes":[uid, stage]}]);
            wait(m, m.request(Method::POST, "/swap-indexes").json(&swap)).await?;
            Ok::<_, ApiError>(total)
        }
        .await;
        let cleanup = wait(m, m.request(Method::DELETE, &target)).await;
        let total = result?;
        cleanup?;
        counts[uid] = json!(total);
        indexes.push(uid)
    }
    Ok(json!({"indexes":indexes,"documents":counts}))
}
pub fn schedule(state: Arc<AppState>) {
    static ALL: AtomicBool = AtomicBool::new(false);
    schedule_index(state, None, &ALL)
}
pub fn schedule_questions(state: Arc<AppState>) {
    static QUESTIONS: AtomicBool = AtomicBool::new(false);
    schedule_index(state, Some("questions"), &QUESTIONS)
}
pub fn schedule_posts(state: Arc<AppState>) {
    static POSTS: AtomicBool = AtomicBool::new(false);
    schedule_index(state, Some("posts"), &POSTS)
}
fn schedule_index(state: Arc<AppState>, only: Option<&'static str>, pending: &'static AtomicBool) {
    if Meili::configured().is_none() || pending.swap(true, Ordering::AcqRel) {
        return;
    }
    tokio::spawn(async move {
        sleep(Duration::from_secs(1)).await;
        // Merge edits while waiting for the previous rebuild, but allow one
        // follow-up as soon as this rebuild starts reading a fresh snapshot.
        let _lock = LOCK.lock().await;
        pending.store(false, Ordering::Release);
        if rebuild_locked(&state, false, only).await.is_err() {
            tracing::warn!("搜索索引同步失败")
        }
    });
}
pub async fn sync_post(state: Arc<AppState>, id: i64) {
    let Some(m) = Meili::configured() else { return };
    // Timing out the caller leaves the task running. Collapse excess pending
    // edits into a single refresh when the search service falls behind.
    static UPDATES: Semaphore = Semaphore::const_new(16);
    let Ok(permit) = UPDATES.try_acquire() else {
        schedule_posts(state);
        return;
    };
    let update = tokio::spawn(async move {
        let _permit = permit;
        let _lock = LOCK.lock().await;
        let row = sqlx::query_as::<_, (i64, sqlx::types::Json<Value>)>(sqlx::AssertSqlSafe(
            format!("{POSTS}=?"),
        ))
        .bind(id)
        .fetch_optional(&state.db)
        .await;
        let req = match row {
            Ok(Some((_, doc))) => m
                .request(Method::POST, "/indexes/posts/documents")
                .json(&[doc.0]),
            Ok(None) => m.request(Method::DELETE, &format!("/indexes/posts/documents/{id}")),
            Err(_) => return,
        };
        if wait(m, req).await.is_err() {
            tracing::warn!("文章索引同步失败")
        }
    });
    // Do not block publishing if the optional search engine is slow or offline.
    let _ = tokio::time::timeout(Duration::from_secs(2), update).await;
}
