use crate::{
    auth::AuthUser,
    response::{ok, page_response, ApiError, PageParams, RawPageQuery},
    AppState,
};
use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    routing::{get, patch, post},
    Json, Router,
};
use chrono::{NaiveDateTime, Timelike};
use pinyin::ToPinyin;
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::{types::Json as DbJson, MySqlConnection as Db};
use std::sync::Arc;
type Shared = Arc<AppState>;
type Result<T = Json<Value>> = std::result::Result<T, ApiError>;
pub fn router() -> Router<Shared> {
    let mut r = Router::new()
        .route("/blog/admin/posts", get(list).post(create))
        .route(
            "/blog/admin/posts/{id}",
            get(read).patch(edit).delete(remove),
        )
        .route("/blog/admin/posts/{id}/publish", post(publish))
        .route("/blog/admin/posts/from-share", post(from_share))
        .route("/blog/admin/tags/{id}/merge", post(merge));
    for table in ["tags", "categories"] {
        let name = format!("/blog/admin/{table}");
        r=r.route(&name,get(move|_:AuthUser,State(s):State<Shared>|async move{taxonomy(s,table).await})
 .post(move|_:AuthUser,State(s):State<Shared>,Json(v):Json<Value>|async move{save_term(s,table,None,v).await.map(|a|(StatusCode::CREATED,a))}))
 .route(&format!("{name}/{{id}}"),patch(move|_:AuthUser,State(s):State<Shared>,Path(id):Path<i64>,Json(v):Json<Value>|async move{save_term(s,table,Some(id),v).await})
 .delete(move|_:AuthUser,State(s):State<Shared>,Path(id):Path<i64>,Query(q):Query<Force>|async move{delete_term(s,table,id,q).await}));
    }
    r
}
fn bad() -> ApiError {
    ApiError::param_invalid("请检查名称、长度及参数格式")
}
fn required<'a>(v: &'a Value, key: &str, max: usize) -> Result<&'a str> {
    v[key]
        .as_str()
        .map(str::trim)
        .filter(|t| !t.is_empty() && t.chars().count() <= max)
        .ok_or_else(bad)
}
fn slugify(title: &str) -> String {
    let mut words = Vec::new();
    let mut latin = String::new();
    for c in title.chars() {
        if c.is_ascii_alphanumeric() {
            latin.push(c.to_ascii_lowercase());
            continue;
        }
        if !latin.is_empty() {
            words.push(std::mem::take(&mut latin))
        }
        if let Some(p) = c.to_pinyin() {
            // Use the ASCII keyboard form of ü (e.g. 旅行 -> lv-xing).
            let syllable = p.plain().replace('ü', "v").replace('ê', "e");
            if syllable.bytes().all(|c| c.is_ascii_alphanumeric()) {
                words.push(syllable);
            }
        }
    }
    if !latin.is_empty() {
        words.push(latin)
    }
    words.join("-")
}
fn reserved_post_slug(slug: &str) -> bool {
    slug.eq_ignore_ascii_case("search") || slug.eq_ignore_ascii_case("archive")
}

const AUTO_POST_SLUG_LIMIT: usize = 48;

// slugify only emits ASCII. Keep whole syllables/words, including a word that
// ends exactly at the limit. Only a single oversized first word needs cutting.
fn truncate_slug(base: &mut String, table: &str, limit: usize) {
    if base.len() <= limit {
        return;
    }
    let end = if table == "posts" {
        base[..=limit].rfind('-').unwrap_or(limit)
    } else {
        limit
    };
    base.truncate(end);
}

async fn slug(
    db: &mut Db,
    table: &'static str,
    name: &str,
    v: &Value,
    id: Option<i64>,
) -> Result<String> {
    let explicit = v["slug"].as_str().map(str::trim).filter(|s| !s.is_empty());
    let limit = match table {
        "posts" if explicit.is_none() => AUTO_POST_SLUG_LIMIT,
        "posts" => 255,
        _ => 64,
    };
    let mut base = match explicit {
        Some(value) if table == "posts" && reserved_post_slug(value) => {
            return Err(ApiError::param_invalid(
                "文章网址不能使用保留名称 search 或 archive，请更换地址",
            ));
        }
        Some(value) => value.to_owned(),
        None => {
            let mut generated = slugify(name);
            if generated.is_empty() {
                generated = crate::crypto::random_code(12);
            }
            truncate_slug(&mut generated, table, limit);
            if table == "posts" && reserved_post_slug(&generated) {
                generated.push_str("-post");
            }
            generated
        }
    };
    if explicit.is_some()
        && !base
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
    {
        // Previously generated pinyin can contain ü. Keep existing links intact, but
        // don't allow arbitrary non-ASCII identifiers on new posts or renames.
        if let Some(id) = id {
            let stored: String = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                "SELECT slug FROM {table} WHERE id=?"
            )))
            .bind(id)
            .fetch_one(&mut *db)
            .await?;
            if stored == base {
                return Ok(stored);
            }
        }
        return Err(ApiError::param_invalid(
            "地址仅支持英文字母、数字、短横线和下划线",
        ));
    }
    if explicit.is_some() && base.len() > limit {
        return Err(bad());
    }
    let mut candidate = base.clone();
    for i in 2..=1000 {
        let reserved = table == "posts"
            && sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM post_aliases WHERE slug=? AND post_id<>?)",
            )
            .bind(&candidate)
            .bind(id.unwrap_or(0))
            .fetch_one(&mut *db)
            .await?;
        if !reserved
            && !sqlx::query_scalar::<_, bool>(sqlx::AssertSqlSafe(format!(
                "SELECT EXISTS(SELECT 1 FROM {table} WHERE slug=? AND id<>?)"
            )))
            .bind(&candidate)
            .bind(id.unwrap_or(0))
            .fetch_one(&mut *db)
            .await?
        {
            return Ok(candidate);
        }
        if explicit.is_some() {
            let message = if table == "posts" {
                "文章网址已被使用，请换一个地址"
            } else {
                "URL 标识已使用"
            };
            return Err(ApiError::new(StatusCode::CONFLICT, 30002, message));
        }
        let suffix = format!("-{i}");
        truncate_slug(&mut base, table, limit - suffix.len());
        candidate = format!("{base}{suffix}");
    }
    Err(ApiError::conflict("请另选标识"))
}
#[derive(Deserialize)]
struct Filter {
    #[serde(flatten)]
    page: RawPageQuery,
    status: Option<i8>,
}
async fn list(_: AuthUser, State(s): State<Shared>, Query(q): Query<Filter>) -> Result {
    let p = PageParams::from_raw(&q.page)?;
    let status = q.status;
    let pattern = format!("%{}%", p.keyword.as_deref().unwrap_or_default());
    let filter = "FROM posts p WHERE (? IS NULL OR status=?) AND (title LIKE ? OR summary LIKE ? OR content LIKE ?)";
    let count: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT COUNT(*) {filter}")))
        .bind(status)
        .bind(status)
        .bind(&pattern)
        .bind(&pattern)
        .bind(&pattern)
        .fetch_one(&s.db)
        .await?;
    let sort = super::blog::resolve_post_sort_col(p.sort_by.as_deref().or(Some("updated_at")));
    let order = if p.order_desc { "DESC" } else { "ASC" };
    let rows: Vec<super::blog::PostBriefRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT p.id,title,slug,summary,cover,category_id,status,published_at,created_at,updated_at
         {filter} ORDER BY {sort} {order}, id DESC LIMIT ? OFFSET ?"
    )))
    .bind(status)
    .bind(status)
    .bind(&pattern)
    .bind(&pattern)
    .bind(&pattern)
    .bind(p.limit())
    .bind(p.offset())
    .fetch_all(&s.db)
    .await?;
    let (cats, tags) = super::blog::load_taxonomy(&s.db, &rows).await?;
    Ok(page_response(
        rows.iter()
            .map(|r| super::blog::serialize_brief(r, &cats, &tags))
            .collect(),
        count,
        &p,
    ))
}
async fn detail(db: &mut Db, id: i64, lock: bool) -> Result<Value> {
    let suffix = if lock { "FOR UPDATE" } else { "" };
    let DbJson(mut row):DbJson<Value>=sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT JSON_OBJECT('id',p.id,'title',p.title,'slug',p.slug,'content',p.content,'summary',p.summary,'cover',p.cover,'status',p.status,'views',p.views,'created_at',DATE_FORMAT(p.created_at,'%Y-%m-%dT%H:%i:%sZ'),'updated_at',DATE_FORMAT(p.updated_at,'%Y-%m-%dT%H:%i:%sZ'),'published_at',DATE_FORMAT(p.published_at,'%Y-%m-%dT%H:%i:%sZ'),'category',IF(c.id IS NULL,NULL,JSON_OBJECT('id',c.id,'name',c.name,'slug',c.slug)),'prev',NULL,'next',NULL,'related',JSON_ARRAY()) FROM posts p LEFT JOIN categories c ON c.id=p.category_id WHERE p.id=? {suffix}"))).bind(id).fetch_optional(&mut *db).await?.ok_or_else(ApiError::post_not_found)?;
    let tags:Vec<super::blog::TaxonomyRow>=sqlx::query_as("SELECT t.id,t.name,t.slug FROM tags t JOIN post_tags pt ON t.id=pt.tag_id WHERE pt.post_id=? ORDER BY t.name").bind(id).fetch_all(db).await?;
    row["tags"] = json!(tags);
    Ok(row)
}
async fn read(_: AuthUser, State(s): State<Shared>, Path(id): Path<i64>) -> Result {
    Ok(ok(detail(&mut *s.db.acquire().await?, id, false).await?))
}
async fn create(
    _: AuthUser,
    State(s): State<Shared>,
    Json(v): Json<Value>,
) -> Result<(StatusCode, Json<Value>)> {
    Ok((StatusCode::CREATED, save(s, None, v).await?))
}
async fn from_share(
    _: AuthUser,
    State(s): State<Shared>,
    Json(mut v): Json<Value>,
) -> Result<(StatusCode, Json<Value>)> {
    let (text, imgs): (String, Option<DbJson<Vec<String>>>) =
        sqlx::query_as("SELECT content,images FROM shares WHERE id=?")
            .bind(v["share_id"].as_i64().ok_or_else(bad)?)
            .fetch_optional(&s.db)
            .await?
            .ok_or_else(ApiError::share_not_found)?;
    let imgs = imgs.map(|i| i.0).unwrap_or_default();
    v["cover"] = json!(imgs.first());
    let mut parts = vec![text.trim().to_owned()];
    parts.extend(imgs.iter().map(|u| format!("![图片]({u})")));
    v["content"] = json!(parts.join("\n\n").trim());
    Ok((StatusCode::CREATED, save(s, None, v).await?))
}
async fn edit(
    _: AuthUser,
    State(s): State<Shared>,
    Path(id): Path<i64>,
    Json(v): Json<Value>,
) -> Result {
    save(s, Some(id), v).await
}
async fn save(s: Shared, id: Option<i64>, patch: Value) -> Result {
    let mut db = s.db.begin().await?;
    // Serialize changes to the shared posts/aliases namespace before taking a snapshot.
    sqlx::query("INSERT INTO ops_kv_state(`key`, value_json, updated_at) VALUES ('blog.slug_lock','{}',UTC_TIMESTAMP()) ON DUPLICATE KEY UPDATE updated_at=UTC_TIMESTAMP()").execute(&mut *db).await?;
    let old = if let Some(key) = id {
        detail(&mut db, key, true).await?
    } else {
        json!({"content":""})
    };
    let mut v = old.clone();
    v["category_id"] = old["category"]["id"].clone();
    for (k, val) in patch.as_object().ok_or_else(bad)? {
        // Blank editor fields must not regenerate an existing permalink.
        if k == "slug" && id.is_some() && val.as_str().is_none_or(|s| s.trim().is_empty()) {
            continue;
        }
        if matches!(
            k.as_str(),
            "category_id" | "title" | "slug" | "summary" | "content" | "cover" | "tag_ids"
        ) {
            v[k] = val.clone()
        }
    }
    let title = required(&v, "title", 255)?;
    let slug = slug(&mut db, "posts", title, &v, id).await?;
    let body = v["content"].as_str().ok_or_else(bad)?;
    let summary = v["summary"]
        .as_str()
        .filter(|t| !t.is_empty())
        .map(String::from)
        .unwrap_or_else(|| qingci_accel::text::derive_summary(body, 160));
    let cover = v["cover"].as_str();
    if summary.chars().count() > 500
        || cover.is_some_and(|v| {
            v.chars().count() > 255
                || !(v.starts_with("/uploads/")
                    || v.starts_with("https://")
                    || v.starts_with("http://"))
        })
    {
        return Err(bad());
    }
    let cat = v["category_id"].as_i64();
    let key = if let Some(key) = id {
        if old["slug"] != slug {
            // The ID is stable across renames. No chains, including A -> B -> A.
            sqlx::query(
                "INSERT INTO post_aliases(slug,post_id,created_at) SELECT slug,id,UTC_TIMESTAMP() FROM posts WHERE id=? AND published_at<=UTC_TIMESTAMP()",
            )
            .bind(key)
            .execute(&mut *db)
            .await?;
            sqlx::query("DELETE FROM post_aliases WHERE post_id=? AND slug=?")
                .bind(key)
                .bind(&slug)
                .execute(&mut *db)
                .await?;
        }
        sqlx::query("INSERT INTO post_revisions(post_id,title,snapshot,created_at) VALUES(?,?,?,UTC_TIMESTAMP())").bind(key).bind(old["title"].as_str()).bind(old.to_string()).execute(&mut *db).await?;
        sqlx::query("DELETE FROM post_revisions WHERE post_id=? AND id < (SELECT id FROM (SELECT id FROM post_revisions WHERE post_id=? ORDER BY id DESC LIMIT 1 OFFSET 29) AS cutoff)").bind(key).bind(key).execute(&mut *db).await?;
        sqlx::query("UPDATE posts SET title=?,slug=?,summary=?,content=?,cover=?,category_id=?,updated_at=UTC_TIMESTAMP() WHERE id=?").bind(title).bind(slug).bind(summary).bind(body).bind(cover).bind(cat).bind(key).execute(&mut *db).await?;
        key
    } else {
        sqlx::query("INSERT INTO posts(title,slug,summary,content,cover,category_id,status,created_at,updated_at) VALUES(?,?,?,?,?,?,0,UTC_TIMESTAMP(),UTC_TIMESTAMP())").bind(title).bind(slug).bind(summary).bind(body).bind(cover).bind(cat).execute(&mut *db).await?.last_insert_id() as i64
    };
    if let Some(tags) = v.get("tag_ids").filter(|t| !t.is_null()) {
        sqlx::query("DELETE FROM post_tags WHERE post_id=?")
            .bind(key)
            .execute(&mut *db)
            .await?;
        let mut seen = std::collections::HashSet::new();
        for t in tags.as_array().ok_or_else(bad)? {
            let tid = t.as_i64().ok_or_else(bad)?;
            if seen.insert(tid) {
                sqlx::query("INSERT INTO post_tags(post_id,tag_id) VALUES(?,?)")
                    .bind(key)
                    .bind(tid)
                    .execute(&mut *db)
                    .await?;
            }
        }
    }
    let post = detail(&mut db, key, false).await?;
    db.commit().await?;
    if post["status"] == 1 {
        crate::indexer::sync_post(s, key).await
    }
    Ok(ok(post))
}
#[derive(Deserialize)]
struct Publish {
    status: i8,
    #[serde(default)]
    auto_share: bool,
    published_at: Option<chrono::DateTime<chrono::Utc>>,
}
fn publish_key(id: i64) -> String {
    format!("blog.publish:{id}")
}
async fn clear_schedule(db: &mut Db, id: i64) -> Result<()> {
    sqlx::query("DELETE FROM ops_kv_state WHERE `key`=?")
        .bind(publish_key(id))
        .execute(db)
        .await?;
    Ok(())
}
async fn insert_share(db: &mut Db, s: &AppState, title: &str, slug: &str) -> Result<i64> {
    let inserted = sqlx::query(
        "INSERT INTO shares(content,images,created_at) VALUES(?,JSON_ARRAY(),UTC_TIMESTAMP())",
    )
    .bind(format!(
        "发布了新文章《{}》 {}",
        title,
        s.config.post_url(slug)
    ))
    .execute(db)
    .await?;
    Ok(inserted.last_insert_id() as i64)
}

async fn publish(
    _: AuthUser,
    State(s): State<Shared>,
    Path(id): Path<i64>,
    Json(v): Json<Publish>,
) -> Result {
    if !matches!(v.status, 0 | 1) {
        return Err(bad());
    }
    let mut db = s.db.begin().await?;
    let (title, slug, old, now): (String, String, Option<NaiveDateTime>, NaiveDateTime) =
        sqlx::query_as(
            "SELECT title,slug,published_at,UTC_TIMESTAMP() FROM posts WHERE id=? FOR UPDATE",
        )
        .bind(id)
        .fetch_optional(&mut *db)
        .await?
        .ok_or_else(ApiError::post_not_found)?;
    if v.status == 1 && reserved_post_slug(&slug) {
        return Err(ApiError::param_invalid(
            "请先将文章地址更改为 search 和 archive 以外的名称",
        ));
    }
    // Keep a real first publication time, but never carry a cancelled schedule into a draft.
    let previous = old.filter(|time| *time <= now);
    let at = if v.status == 1 {
        Some(
            v.published_at
                .and_then(|t| t.naive_utc().with_nanosecond(0))
                .or(previous)
                .unwrap_or(now),
        )
    } else {
        previous
    };
    sqlx::query("UPDATE posts SET status=?, published_at=?, updated_at=UTC_TIMESTAMP() WHERE id=?")
        .bind(v.status)
        .bind(at)
        .bind(id)
        .execute(&mut *db)
        .await?;
    // An idempotent retry just after the due time must not cancel a job still
    // waiting for the next worker tick.
    if v.status == 0 || previous.is_none() || at != previous {
        clear_schedule(&mut db, id).await?;
    }
    let share = v.status == 1 && v.auto_share && previous.is_none();
    let share_id = if let Some(time) = at.filter(|time| *time > now) {
        // Persist the work in the same transaction as the schedule, including index-only jobs.
        sqlx::query(
            "INSERT INTO ops_kv_state(`key`,value_json,updated_at) VALUES(?,?,UTC_TIMESTAMP())",
        )
        .bind(publish_key(id))
        .bind(json!({"at":time, "share":share}).to_string())
        .execute(&mut *db)
        .await?;
        None
    } else if share {
        Some(insert_share(&mut db, &s, &title, &slug).await?)
    } else {
        None
    };
    let result = detail(&mut db, id, false).await?;
    db.commit().await?;
    if let Some(share_id) = share_id {
        super::share::schedule_sync(&s.db, share_id);
    }
    crate::indexer::sync_post(s, id).await;
    Ok(ok(result))
}

// Public visibility is determined by the post itself. Deliver its side effects once,
// even after a restart, using the same lock order as publish/remove.
pub async fn release_scheduled(s: &Shared) -> Result<()> {
    let ids: Vec<i64> = sqlx::query_scalar(
        "SELECT p.id FROM ops_kv_state k JOIN posts p ON p.id=CAST(SUBSTRING_INDEX(k.`key`,':',-1) AS UNSIGNED)
         WHERE k.`key` LIKE 'blog.publish:%' AND p.status=1 AND p.published_at<=UTC_TIMESTAMP() LIMIT 50",
    )
    .fetch_all(&s.db)
    .await?;
    for id in ids {
        let mut db = s.db.begin().await?;
        let post: Option<(String, String, NaiveDateTime)> = sqlx::query_as(
            "SELECT title,slug,published_at FROM posts WHERE id=? AND status=1 AND published_at<=UTC_TIMESTAMP() FOR UPDATE",
        ).bind(id).fetch_optional(&mut *db).await?;
        let Some((title, slug, at)) = post else {
            continue;
        };
        let job: Option<String> =
            sqlx::query_scalar("SELECT value_json FROM ops_kv_state WHERE `key`=? FOR UPDATE")
                .bind(publish_key(id))
                .fetch_optional(&mut *db)
                .await?;
        let Some(raw) = job else { continue };
        let data = serde_json::from_str::<Value>(&raw).unwrap_or_default();
        let share = if data["at"] == json!(at) && data["share"] == true {
            Some(insert_share(&mut db, s, &title, &slug).await?)
        } else {
            None
        };
        clear_schedule(&mut db, id).await?;
        db.commit().await?;
        if let Some(share_id) = share {
            super::share::schedule_sync(&s.db, share_id);
        }
        crate::indexer::sync_post(s.clone(), id).await;
    }
    Ok(())
}
async fn remove(_: AuthUser, State(s): State<Shared>, Path(id): Path<i64>) -> Result {
    let mut db = s.db.begin().await?;
    if sqlx::query("DELETE FROM posts WHERE id=?")
        .bind(id)
        .execute(&mut *db)
        .await?
        .rows_affected()
        == 0
    {
        return Err(ApiError::post_not_found());
    }
    clear_schedule(&mut db, id).await?;
    db.commit().await?;
    crate::indexer::sync_post(s, id).await;
    Ok(ok(Value::Null))
}
#[derive(Deserialize)]
struct Force {
    #[serde(default)]
    force: bool,
}
fn usage(table: &'static str) -> &'static str {
    if table == "tags" {
        "post_tags WHERE tag_id"
    } else {
        "posts WHERE category_id"
    }
}
async fn taxonomy(s: Shared, table: &'static str) -> Result {
    let rows:Vec<(i64,String,String,i64)>=sqlx::query_as(sqlx::AssertSqlSafe(format!("SELECT id,name,slug,(SELECT COUNT(*) FROM {}=t.id) AS post_count FROM {table} t ORDER BY name",usage(table)))).fetch_all(&s.db).await?;
    Ok(ok(rows
        .into_iter()
        .map(|(id, name, slug, n)| json!({"id":id,"name":name,"slug":slug,"post_count":n}))
        .collect::<Vec<_>>()))
}
async fn save_term(s: Shared, table: &'static str, id: Option<i64>, mut v: Value) -> Result {
    if !v.is_object() {
        return Err(bad());
    }
    let mut db = s.db.begin().await?;
    if let Some(i) = id {
        let (name, slug): (String, String) = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT name,slug FROM {table} WHERE id=? FOR UPDATE"
        )))
        .bind(i)
        .fetch_one(&mut *db)
        .await?;
        if v.get("name").is_none() {
            v["name"] = json!(name)
        }
        if v.get("slug").is_none() {
            v["slug"] = json!(slug)
        }
    }
    let name = required(&v, "name", 64)?;
    let existing: Option<super::blog::TaxonomyRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT id,name,slug FROM {table} WHERE name=? AND id<>? LIMIT 1 FOR UPDATE"
    )))
    .bind(name)
    .bind(id.unwrap_or(0))
    .fetch_optional(&mut *db)
    .await?;
    if let Some(row) = existing {
        if id.is_none() {
            return Ok(ok(row));
        }
        return Err(ApiError::conflict("名称已存在"));
    }
    let slug = slug(&mut db, table, name, &v, id).await?;
    let key = if let Some(i) = id {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "UPDATE {table} SET name=?,slug=? WHERE id=?"
        )))
        .bind(name)
        .bind(&slug)
        .bind(i)
        .execute(&mut *db)
        .await?;
        i
    } else {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "INSERT INTO {table}(name,slug) VALUES(?,?)"
        )))
        .bind(name)
        .bind(&slug)
        .execute(&mut *db)
        .await?
        .last_insert_id() as i64
    };
    db.commit().await?;
    if id.is_some() {
        crate::indexer::schedule_posts(s)
    }
    Ok(ok(json!({"id":key,"name":name,"slug":slug})))
}
async fn delete_term(s: Shared, table: &'static str, id: i64, q: Force) -> Result {
    let mut db = s.db.begin().await?;
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT id FROM {table} WHERE id=? FOR UPDATE"
    )))
    .bind(id)
    .fetch_one(&mut *db)
    .await?;
    let n: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT COUNT(*) FROM {}=?",
        usage(table)
    )))
    .bind(id)
    .fetch_one(&mut *db)
    .await?;
    if n > 0 && !q.force {
        return Err(ApiError::conflict("仍有文章关联").with_detail(json!({"post_count":n})));
    }
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "DELETE FROM {table} WHERE id=?"
    )))
    .bind(id)
    .execute(&mut *db)
    .await?;
    db.commit().await?;
    crate::indexer::schedule_posts(s);
    Ok(ok(Value::Null))
}
async fn merge(
    _: AuthUser,
    State(s): State<Shared>,
    Path(id): Path<i64>,
    Json(v): Json<Value>,
) -> Result {
    let target = v["target_id"]
        .as_i64()
        .filter(|k| *k != id)
        .ok_or_else(bad)?;
    let mut db = s.db.begin().await?;
    let tag: super::blog::TaxonomyRow =
        sqlx::query_as("SELECT id,name,slug FROM tags WHERE id=? FOR UPDATE")
            .bind(target)
            .fetch_one(&mut *db)
            .await?;
    sqlx::query("SELECT id FROM tags WHERE id=? FOR UPDATE")
        .bind(id)
        .fetch_one(&mut *db)
        .await?;
    sqlx::query("INSERT IGNORE INTO post_tags(post_id,tag_id) SELECT post_id,? FROM post_tags WHERE tag_id=?").bind(target).bind(id).execute(&mut *db).await?;
    sqlx::query("DELETE FROM tags WHERE id=?")
        .bind(id)
        .execute(&mut *db)
        .await?;
    db.commit().await?;
    crate::indexer::schedule_posts(s);
    Ok(ok(tag))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn post_slug_shortens_at_a_word_or_pinyin_boundary() {
        let mut value = slugify(" 旅行…  --  Rust & SQL   2026 ");
        assert_eq!(value, "lv-xing-rust-sql-2026");
        truncate_slug(&mut value, "posts", 16);
        assert_eq!(value, "lv-xing-rust-sql");
        truncate_slug(&mut value, "posts", 14);
        assert_eq!(value, "lv-xing-rust");
        truncate_slug(&mut value, "posts", 6);
        assert_eq!(value, "lv");
        let mut single = "a".repeat(120);
        truncate_slug(&mut single, "posts", AUTO_POST_SLUG_LIMIT);
        assert_eq!(single.len(), AUTO_POST_SLUG_LIMIT);
    }
}
