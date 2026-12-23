use std::sync::Arc;

use axum::extract::State;
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use chrono::{NaiveDateTime, Utc};
use sqlx::FromRow;

use crate::response::{to_iso8601, to_rfc822, ApiError};
use crate::AppState;

const XML_HEADER: &str = r#"<?xml version="1.0" encoding="UTF-8"?>"#;
const FEED_LIMIT: i64 = 20;
const POST_STATUS_PUBLISHED: i8 = 1;

#[derive(Debug, FromRow)]
struct SitemapRow {
    slug: String,
    updated_at: NaiveDateTime,
}

#[derive(Debug, FromRow)]
struct FeedRow {
    slug: String,
    title: String,
    summary: Option<String>,
    published_at: Option<NaiveDateTime>,
    created_at: NaiveDateTime,
}

fn xml_escape(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 16);
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#x27;"),
            _ => out.push(ch),
        }
    }
    out
}

fn subdomain_of(headers: &HeaderMap) -> String {
    let host = headers
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .split(':')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    host.split('.').next().unwrap_or("").to_string()
}

fn sitemap_base(state: &AppState, sub: &str) -> String {
    if state.config.is_production() && matches!(sub, "blog" | "share") {
        state.config.area_url(sub)
    } else {
        state.config.site_url.clone()
    }
}

pub async fn sitemap(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let sub = subdomain_of(&headers);
    let blocked = matches!(sub.as_str(), "admin" | "exam");
    let single = !state.config.is_production();
    let modules = crate::modules::portal::read_modules(&state).await;
    let mut lines = vec![
        XML_HEADER.to_string(),
        r#"<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">"#.to_string(),
    ];
    let mut add = |url: String| lines.push(format!("  <url><loc>{}</loc></url>", xml_escape(&url)));
    if !blocked && (single || !matches!(sub.as_str(), "blog" | "share")) {
        add(format!("{}/", state.config.site_url));
        add(format!("{}/about", state.config.site_url));
        if modules.enable_portal {
            add(format!("{}/portal", state.config.site_url));
        }
    }
    if !blocked && modules.enable_share && (single || sub == "share") {
        add(format!("{}/", state.config.area_url("share")));
    }
    if !blocked && modules.enable_blog && (single || sub == "blog") {
        add(format!("{}/", state.config.blog_base_url()));
        add(format!("{}/archive", state.config.blog_base_url()));
        let posts: Vec<SitemapRow> = sqlx::query_as(
            "SELECT slug, updated_at FROM posts \
             WHERE status = ? AND published_at IS NOT NULL AND published_at <= ? \
             ORDER BY published_at DESC, id DESC",
        )
        .bind(POST_STATUS_PUBLISHED)
        .bind(Utc::now().naive_utc())
        .fetch_all(&state.db)
        .await
        .map_err(|e| ApiError::internal(format!("load sitemap entries failed: {e}")))?;
        for post in posts {
            let loc = xml_escape(&state.config.post_url(&post.slug));
            let lastmod = xml_escape(&to_iso8601(post.updated_at));
            lines.push(format!(
                "  <url><loc>{loc}</loc><lastmod>{lastmod}</lastmod></url>"
            ));
        }
    }
    lines.push("</urlset>".to_string());

    Ok((
        StatusCode::OK,
        [(header::CONTENT_TYPE, "application/xml")],
        lines.join("\n"),
    )
        .into_response())
}

pub async fn robots(State(state): State<Arc<AppState>>, headers: HeaderMap) -> Response {
    let sub = subdomain_of(&headers);
    let body = if sub == "admin" || sub == "exam" {
        "User-agent: *\nDisallow: /\n".to_string()
    } else {
        format!(
            "User-agent: *\nAllow: /\nDisallow: /admin\nDisallow: /api/\n\nSitemap: {}/sitemap.xml\n",
            sitemap_base(&state, &sub)
        )
    };
    (StatusCode::OK, [(header::CONTENT_TYPE, "text/plain")], body).into_response()
}

pub async fn feed(State(state): State<Arc<AppState>>) -> Result<Response, ApiError> {
    if !crate::modules::portal::read_modules(&state)
        .await
        .enable_blog
    {
        return Ok(StatusCode::NOT_FOUND.into_response());
    }
    let now = Utc::now().naive_utc();
    let posts: Vec<FeedRow> = sqlx::query_as(
        "SELECT slug, title, summary, published_at, created_at FROM posts \
         WHERE status = ? AND published_at IS NOT NULL AND published_at <= ? \
         ORDER BY published_at DESC, id DESC LIMIT ?",
    )
    .bind(POST_STATUS_PUBLISHED)
    .bind(now)
    .bind(FEED_LIMIT)
    .fetch_all(&state.db)
    .await
    .map_err(|e| ApiError::internal(format!("load feed entries failed: {e}")))?;

    let mut lines = vec![
        XML_HEADER.to_string(),
        r#"<rss version="2.0">"#.to_string(),
        "  <channel>".to_string(),
        format!(
            "    <title>{}</title>",
            xml_escape(&format!("{} 博客", state.config.app_name))
        ),
        format!(
            "    <link>{}</link>",
            xml_escape(&state.config.blog_base_url())
        ),
        format!(
            "    <description>{}</description>",
            xml_escape(&state.config.app_name)
        ),
        "    <language>zh-CN</language>".to_string(),
        format!("    <lastBuildDate>{}</lastBuildDate>", to_rfc822(now)),
    ];

    for post in posts {
        let link = state.config.post_url(&post.slug);
        let esc_link = xml_escape(&link);
        let pub_date = to_rfc822(post.published_at.unwrap_or(post.created_at));
        lines.push(format!(
            "    <item><title>{}</title><link>{esc_link}</link><guid isPermaLink=\"true\">{esc_link}</guid><pubDate>{pub_date}</pubDate><description>{}</description></item>",
            xml_escape(&post.title),
            xml_escape(post.summary.as_deref().unwrap_or("")),
        ));
    }

    lines.push("  </channel>".to_string());
    lines.push("</rss>".to_string());

    Ok((
        StatusCode::OK,
        [(header::CONTENT_TYPE, "application/rss+xml; charset=utf-8")],
        lines.join("\n"),
    )
        .into_response())
}
