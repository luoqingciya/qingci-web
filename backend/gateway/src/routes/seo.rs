use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{Html, IntoResponse, Response};
use chrono::{NaiveDateTime, Utc};
use reqwest::Url;
use sqlx::FromRow;

use crate::modules::portal::try_read_modules;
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

#[derive(Debug, FromRow)]
struct SocialCardRow {
    slug: String,
    title: String,
    summary: Option<String>,
    cover: Option<String>,
    site_name: Option<String>,
    tagline: Option<String>,
}

fn escape_markup(input: &str, quote: bool) -> String {
    let mut out = String::with_capacity(input.len() + 16);
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' if quote => out.push_str("&quot;"),
            '\'' if quote => out.push_str("&#x27;"),
            _ => out.push(ch),
        }
    }
    out
}

fn xml_escape(input: &str) -> String {
    escape_markup(input, false)
}

fn html_escape(input: &str) -> String {
    escape_markup(input, true)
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
    let modules = try_read_modules(&state).await?;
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
        if modules.enable_tools {
            add(format!("{}/cube", state.config.site_url));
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
            "{}User-agent: *\nAllow: /\nDisallow: /admin\nDisallow: /api/\nDisallow: /exam/\nDisallow: /d/\nDisallow: /p/\n\nSitemap: {}/sitemap.xml\n",
            state.traffic.protection.robots(),
            sitemap_base(&state, &sub)
        )
    };
    body.into_response()
}

pub async fn feed(State(state): State<Arc<AppState>>) -> Result<Response, ApiError> {
    if !try_read_modules(&state).await?.enable_blog {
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

fn card_image(site_url: &str, cover: Option<&str>) -> String {
    cover
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|s| Url::parse(&format!("{site_url}/")).ok()?.join(s).ok())
        .filter(|url| matches!(url.scheme(), "http" | "https") && url.host().is_some())
        .map(String::from)
        .unwrap_or_else(|| format!("{site_url}/lake-card.jpg"))
}

fn render_card(post: &SocialCardRow, canonical: &str, site_url: &str) -> String {
    // 与首页一致，只有尚未创建配置行时才使用默认签名。
    let (name, tagline) = match post.site_name.as_deref() {
        Some(name) => (name, post.tagline.as_deref()),
        None => ("清辞", Some("记录与输出")),
    };
    let description: String = post
        .summary
        .as_deref()
        .filter(|s| !s.is_empty())
        .or_else(|| tagline.filter(|s| !s.is_empty()))
        .unwrap_or(&post.title)
        .chars()
        .take(200)
        .collect();
    let description = html_escape(&description);
    let name = html_escape(name);
    let title = html_escape(&post.title);
    let url = html_escape(canonical);
    let image = html_escape(&card_image(site_url, post.cover.as_deref()));
    format!(
        r#"<!doctype html>
<html lang="zh-CN"><head><meta charset="utf-8"><title>{title} · {name}</title>
<link rel="canonical" href="{url}"><meta name="robots" content="noindex,follow">
<meta property="og:type" content="article"><meta property="og:site_name" content="{name}">
<meta property="og:url" content="{url}"><meta property="og:title" content="{title}">
<meta property="og:description" content="{description}"><meta property="og:image" content="{image}">
<meta name="twitter:card" content="summary_large_image"><meta name="twitter:title" content="{title}">
<meta name="twitter:description" content="{description}"><meta name="twitter:image" content="{image}">
<meta http-equiv="refresh" content="0;url={url}"></head>
<body><a href="{url}">{title}</a></body></html>"#
    )
}

pub async fn social_card(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
) -> Result<Response, ApiError> {
    let headers = [(header::CACHE_CONTROL, "no-store")];
    if !try_read_modules(&state).await?.enable_blog {
        return Ok((StatusCode::NOT_FOUND, headers).into_response());
    }
    // 分享抓取不读取正文，也不走会递增阅读数的文章详情接口。
    let post: Option<SocialCardRow> = sqlx::query_as(
        "SELECT p.slug, p.title, p.summary, p.cover, s.site_name, s.tagline FROM posts p \
         LEFT JOIN (SELECT site_name, tagline FROM site_config ORDER BY id LIMIT 1) s ON TRUE \
         WHERE p.slug = ? AND p.status = ? AND p.published_at IS NOT NULL AND p.published_at <= ?",
    )
    .bind(slug)
    .bind(POST_STATUS_PUBLISHED)
    .bind(Utc::now().naive_utc())
    .fetch_optional(&state.db)
    .await
    .map_err(|e| ApiError::internal(format!("load social card failed: {e}")))?;
    let Some(post) = post else {
        return Ok((StatusCode::NOT_FOUND, headers).into_response());
    };
    let canonical = state.config.post_url(&post.slug);
    let html = render_card(&post, &canonical, &state.config.site_url);
    Ok((headers, Html(html)).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn card_resolves_covers_and_rejects_unsafe_schemes() {
        let site = "https://example.org";
        assert_eq!(
            card_image(site, Some("/uploads/pic.jpg")),
            "https://example.org/uploads/pic.jpg"
        );
        assert_eq!(
            card_image(site, Some("//cdn.example.org/image")),
            "https://cdn.example.org/image"
        );
        for invalid in [
            None,
            Some(""),
            Some("javascript:alert(1)"),
            Some("data:text/html,unsafe"),
            Some("https://["),
        ] {
            assert_eq!(
                card_image(site, invalid),
                "https://example.org/lake-card.jpg"
            );
        }
    }

    #[test]
    fn card_escapes_fields_after_truncating_description_by_character() {
        let mut post = SocialCardRow {
            slug: "test".into(),
            title: "\"'标题\" & <script>".into(),
            summary: Some(format!("{}&截断", "诗".repeat(199))),
            cover: Some("/uploads/pic?a=1&b=2".into()),
            site_name: Some("<站名>".into()),
            tagline: Some("站点签名".into()),
        };
        let render = |p: &SocialCardRow| {
            render_card(p, "https://blog.example.org/test", "https://example.org")
        };
        let html = render(&post);
        assert!(html.contains("&quot;&#x27;标题&quot; &amp; &lt;script&gt; · &lt;站名&gt;"));
        assert!(!html.contains("<script>"));
        assert!(html.contains(&format!("{}&amp;\"", "诗".repeat(199))));
        assert!(!html.contains("截断"));
        assert!(html.contains("https://example.org/uploads/pic?a=1&amp;b=2"));
        post.summary = Some(String::new());
        assert!(render(&post).contains("站点签名"));
        post.site_name = None;
        assert!(render(&post).contains("记录与输出"));
    }
}
