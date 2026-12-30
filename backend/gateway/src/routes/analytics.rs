//! Only aggregate whitelisted page names. No raw URLs, query strings, IPs or persistent visitor IDs.
use crate::{
    auth::AuthUser,
    identity::Client,
    modules::portal::try_read_modules,
    response::{ok, ApiError},
    AppState,
};
use axum::{
    extract::{DefaultBodyLimit, Query, State},
    routing::{get, post},
    Json, Router,
};
use chrono::{Duration, NaiveDate, Utc};
use hmac::{Hmac, Mac};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::Sha256;
use std::sync::Arc;

type Reply = Result<Json<Value>, ApiError>;

pub fn router() -> Router<Arc<AppState>> {
    Router::new()
        .route("/analytics/views", post(track))
        .route("/analytics/summary", get(summary))
        .layer(DefaultBodyLimit::max(512))
}

fn today() -> NaiveDate {
    (Utc::now() + Duration::hours(8)).date_naive()
}

fn visitor(key: &str, day: NaiveDate, ip: &str) -> Vec<u8> {
    let mut mac = Hmac::<Sha256>::new_from_slice(key.as_bytes()).expect("HMAC key");
    mac.update(format!("page-visits:{day}:{ip}").as_bytes());
    mac.finalize().into_bytes()[..16].to_vec()
}

pub(super) async fn record(
    s: &AppState,
    client: &Client,
    page: &str,
    post_id: i64,
) -> Result<(), ApiError> {
    let day = today();
    sqlx::query(
        "INSERT INTO page_visits(day,page,post_id,visitor) VALUES (?,?,?,?)
                 ON DUPLICATE KEY UPDATE views=views+1",
    )
    .bind(day)
    .bind(page)
    .bind(post_id)
    .bind(visitor(&s.config.secret_key, day, &client.ip))
    .execute(&s.db)
    .await?;
    Ok(())
}

pub(crate) async fn cleanup(s: &AppState) {
    if let Err(e) =
        sqlx::query("DELETE FROM link_stats WHERE day_utc<UTC_DATE()-INTERVAL 29 DAY LIMIT 10000")
            .execute(&s.db)
            .await
    {
        tracing::warn!("短链统计清理失败: {e}");
    }
    if let Err(e) = sqlx::query("DELETE FROM page_visits WHERE day<? LIMIT 10000")
        .bind(today() - Duration::days(29))
        .execute(&s.db)
        .await
    {
        tracing::warn!("浏览统计清理失败: {e}");
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct View {
    page: String,
}

async fn track(State(s): State<Arc<AppState>>, client: Client, Json(data): Json<View>) -> Reply {
    let modules = try_read_modules(&s).await?;
    let enabled = match data.page.as_str() {
        "home" | "about" => true,
        "portal" => modules.enable_portal,
        "cube" => modules.enable_tools,
        "blog" | "blog-archive" | "blog-search" => modules.enable_blog,
        "share" => modules.enable_share,
        _ => return Err(ApiError::param_invalid("不支持的页面")),
    };
    if enabled {
        record(&s, &client, &data.page, 0).await?;
    }
    Ok(ok(Value::Null))
}

#[derive(Deserialize)]
struct Range {
    days: i64,
}

async fn summary(_: AuthUser, State(s): State<Arc<AppState>>, Query(range): Query<Range>) -> Reply {
    if !matches!(range.days, 7 | 30) {
        return Err(ApiError::param_invalid("请选择 7 天或 30 天"));
    }
    let end = today();
    let start = end - Duration::days(range.days - 1);
    let mut tx = s.db.begin().await?;
    let rows = sqlx::query_as::<_, (NaiveDate, i64, i64, i64)>(
        "SELECT day,CAST(SUM(views) AS SIGNED),COUNT(DISTINCT visitor),
                CAST(SUM(IF(post_id>0,views,0)) AS SIGNED)
         FROM page_visits WHERE day BETWEEN ? AND ? GROUP BY day ORDER BY day",
    )
    .bind(start)
    .bind(end)
    .fetch_all(&mut *tx)
    .await?;
    let days: Vec<_> = (0..range.days)
        .map(|offset| {
            let date = start + Duration::days(offset);
            let (_, views, visitors, articles) = rows
                .iter()
                .find(|r| r.0 == date)
                .copied()
                .unwrap_or((date, 0, 0, 0));
            json!({"date":date,"views":views,"visitors":visitors,"articles":articles})
        })
        .collect();
    let pages = sqlx::query_as::<_, (String, i64)>(
        "SELECT page,CAST(SUM(views) AS SIGNED) AS pv FROM page_visits
        WHERE day BETWEEN ? AND ? GROUP BY page ORDER BY pv DESC,page",
    )
    .bind(start)
    .bind(end)
    .fetch_all(&mut *tx)
    .await?;
    let posts = sqlx::query_as::<_,(i64,String,String,i64)>(
        "SELECT p.id,p.title,p.slug,CAST(SUM(v.views) AS SIGNED) AS pv
        FROM page_visits v JOIN posts p ON p.id=v.post_id WHERE v.day BETWEEN ? AND ? AND p.status=1 AND p.published_at<=UTC_TIMESTAMP()
        GROUP BY p.id,p.title,p.slug ORDER BY pv DESC,p.id DESC LIMIT 10",
    )
        .bind(start).bind(end).fetch_all(&mut *tx).await?;
    tx.commit().await?;
    Ok(ok(json!({"days":days,
        "pages":pages.into_iter().map(|(page,views)|json!({"page":page,"views":views})).collect::<Vec<_>>(),
        "posts":posts.into_iter().map(|(id,title,slug,views)|json!({"id":id,"title":title,"slug":slug,"views":views})).collect::<Vec<_>>()
    })))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tokens_rotate_daily() {
        let day = today();
        let key = visitor("test", day, "192.0.2.1");
        assert_eq!(key, visitor("test", day, "192.0.2.1"));
        assert_ne!(key, visitor("test", day.succ_opt().unwrap(), "192.0.2.1"));
        assert_ne!(key, visitor("test", day, "192.0.2.2"));
    }
}
