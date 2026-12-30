use super::links::{read_sharing, Sharing};
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use axum::extract::{Path, State};
use axum::http::{header, uri::Authority, HeaderMap, StatusCode};
use axum::response::{Html, IntoResponse, Response};
use chrono::{NaiveDateTime, Utc};
use percent_encoding::percent_decode_str;
use qingci_accel::text::derive_summary;
use reqwest::Url;
use serde_json::Value;
use sqlx::types::Json;
use sqlx::FromRow;

use crate::config::GatewayConfig;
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
struct ArticleRow {
    content: Option<String>,
    published_at: NaiveDateTime,
    updated_at: NaiveDateTime,
    slug: String,
    title: String,
    summary: Option<String>,
    cover: Option<String>,
    #[sqlx(flatten)]
    site: SiteCard,
}

#[derive(Debug, Default, FromRow, serde::Serialize)]
struct SiteCard {
    site_name: Option<String>,
    tagline: Option<String>,
    hero_images: Option<Json<Value>>,
    #[sqlx(skip)]
    sharing: Sharing,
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

const CARD_HEADERS: [(header::HeaderName, &str); 2] = [
    (header::CACHE_CONTROL, "no-store"),
    (header::VARY, "User-Agent"),
];

fn no_card() -> Response {
    (StatusCode::NOT_FOUND, CARD_HEADERS).into_response()
}

fn card_image(site_url: &str, cover: Option<&str>, site: &SiteCard) -> String {
    let heroes = site
        .hero_images
        .as_ref()
        .and_then(|images| images.as_array());
    let base = Url::parse(site_url).ok();
    cover
        .into_iter()
        .chain([site.sharing.cover.as_str()])
        .chain(heroes.into_iter().flatten().filter_map(Value::as_str))
        .filter(|s| !s.contains(['\\', '#']) && !s.chars().any(char::is_control))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .filter_map(|s| base.as_ref()?.join(s).ok())
        .find(|url| {
            matches!(url.scheme(), "http" | "https")
                && url.has_host()
                && url.username().is_empty()
                && url.password().is_none()
        })
        .map(String::from)
        .unwrap_or_else(|| format!("{site_url}/lake-card.jpg"))
}

#[derive(serde::Serialize)]
enum CardKind {
    Website,
    Article,
    LegacyArticle,
}

#[derive(serde::Serialize)]
struct Card<'a> {
    kind: CardKind,
    title: Option<&'a str>,
    description: Option<&'a str>,
    cover: Option<&'a str>,
    canonical: String,
}

// Re-check visibility and metadata on every request. An edit, restore or template
// change produces a different key even across multiple gateway processes.
#[derive(Default)]
pub struct CardCache(Mutex<VecDeque<(Instant, String, String)>>);

async fn card_response(
    state: &AppState,
    mut site: SiteCard,
    card: Card<'_>,
    page: Option<Page<'_>>,
) -> Result<Response, ApiError> {
    site.sharing = read_sharing(state).await?;
    if let Some(page) = page {
        let html = render_page(&site, &state.config.site_url, card, page);
        return Ok((CARD_HEADERS, Html(html)).into_response());
    }
    let key =
        serde_json::to_string(&(&site, &card)).map_err(|_| ApiError::internal("预览数据错误"))?;
    let mut cache = state.cards.0.lock().unwrap_or_else(|e| e.into_inner());
    while cache
        .front()
        .is_some_and(|(t, _, _)| t.elapsed() > Duration::from_secs(300))
    {
        cache.pop_front();
    }
    let html = if let Some((_, _, html)) = cache.iter().find(|(_, k, _)| *k == key) {
        html.clone()
    } else {
        let html = render_card(&site, &state.config.site_url, card);
        if key.len() + html.len() <= 32 * 1024 {
            if cache.len() >= 128 {
                cache.pop_front();
            }
            cache.push_back((Instant::now(), key, html.clone()));
        }
        html
    };
    Ok((CARD_HEADERS, Html(html)).into_response())
}

fn render_card(site: &SiteCard, site_url: &str, card: Card<'_>) -> String {
    // 与首页一致，只有尚未创建配置行时才使用默认签名。
    let (name, tagline) = match site.site_name.as_deref() {
        Some(name) => (name, site.tagline.as_deref()),
        None => ("清辞", Some("记录与输出")),
    };
    let formatted = site.sharing.title(card.title.unwrap_or(name), name);
    let title = formatted.as_str();
    let description = [
        card.description,
        Some(&site.sharing.summary),
        tagline,
        Some(title),
    ]
    .into_iter()
    .flatten()
    .map(|text| derive_summary(text, 200))
    .find(|text| !text.is_empty())
    .unwrap_or_default();
    let description = html_escape(&description);
    let name = html_escape(name);
    let title = html_escape(title);
    let page_title = if title == name || !site.sharing.title_template.is_empty() {
        title.clone()
    } else {
        format!("{title} · {name}")
    };
    let url = html_escape(&card.canonical);
    let image = html_escape(&card_image(site_url, card.cover, site));
    let kind = if matches!(card.kind, CardKind::Website) {
        "website"
    } else {
        "article"
    };
    // 仅旧版分享地址需要跳转。原始页面的预览跳回自身会引发循环。
    let redirect = if matches!(card.kind, CardKind::LegacyArticle) {
        format!(
            r#"<meta name="robots" content="noindex,follow"><meta http-equiv="refresh" content="0;url={url}">"#
        )
    } else {
        String::new()
    };
    format!(
        r#"<!doctype html>
<html lang="zh-CN"><head><meta charset="utf-8"><title>{page_title}</title>
<link rel="canonical" href="{url}"><meta name="description" content="{description}">
<meta property="og:type" content="{kind}"><meta property="og:site_name" content="{name}">
<meta property="og:locale" content="zh_CN">
<meta itemprop="name" content="{title}"><meta itemprop="description" content="{description}"><meta itemprop="image" content="{image}">
<meta property="og:url" content="{url}"><meta property="og:title" content="{title}">
<meta property="og:description" content="{description}"><meta property="og:image" content="{image}">
<meta name="twitter:card" content="summary_large_image"><meta name="twitter:title" content="{title}">
<meta name="twitter:description" content="{description}"><meta name="twitter:image" content="{image}">
{redirect}</head>
<body><a href="{url}"><img src="{image}" alt="" width="300" referrerpolicy="no-referrer">{title}</a></body></html>"#
    )
}

#[derive(Default)]
struct Page<'a> {
    article: Option<(&'a str, NaiveDateTime, NaiveDateTime)>,
}

// Only server-controlled markup reaches the SSI filter. All authored content
// is plain text, including Markdown, inline HTML and SSI-looking comments.
fn render_page(site: &SiteCard, base: &str, card: Card<'_>, page: Page<'_>) -> String {
    let mut schema = serde_json::json!({"@context":"https://schema.org","@type":"WebPage","url":card.canonical,"name":card.title.or(site.site_name.as_deref()).unwrap_or("清辞")});
    let mut body = String::new();
    if let Some((content, published, changed)) = page.article {
        let title = card.title.unwrap_or_default();
        let root = card.canonical.rsplit_once('/').map_or(base, |v| v.0);
        schema = serde_json::json!({"@context":"https://schema.org","@graph":[
          {"@type":"Article","headline":title,"url":card.canonical,"datePublished":published.and_utc().to_rfc3339(),"dateModified":changed.and_utc().to_rfc3339(),
           "image":card_image(base,card.cover,site),"description":card.description.unwrap_or_default()},
          {"@type":"BreadcrumbList","itemListElement":[{"@type":"ListItem","position":1,"name":"博客","item":format!("{root}/")},{"@type":"ListItem","position":2,"name":title,"item":card.canonical}]}
        ]});
        body = format!("<article><h1>{}</h1>", html_escape(title));
        for p in content.split("\n\n").take(512) {
            let text = derive_summary(p, 4096);
            if !text.is_empty() {
                body.push_str(&format!("<p>{}</p>", html_escape(&text)));
            }
        }
        body.push_str("</article>");
    }
    let data = schema
        .to_string()
        .replace('<', r"\u003c")
        .replace('>', r"\u003e")
        .replace('&', r"\u0026");
    let meta = render_card(site, base, card);
    let head = meta.split_once("</head>").expect("fixed card template").0;
    format!(
        r##"{head}<meta name="viewport" content="width=device-width,initial-scale=1,interactive-widget=resizes-content">
<meta name="theme-color" content="#070810"><link rel="icon" href="/favicon.svg">
<style>html{{background:#070810;color:#f6f0e3}} #app>article{{max-width:46rem;margin:auto;padding:1rem;overflow-wrap:anywhere}}@media(prefers-reduced-motion:no-preference){{@view-transition{{navigation:auto}}}}</style>
<script id="qc-schema" type="application/ld+json">{data}</script>
<!--# include virtual="/qc-entry.html" --></head><body><div id="app">{body}</div></body></html>"##
    )
}

async fn article_card(
    state: &AppState,
    slug: &str,
    kind: CardKind,
    page: bool,
) -> Result<Response, ApiError> {
    // 分享抓取不读取正文，也不走会递增阅读数的文章详情接口。
    let post: Option<ArticleRow> = sqlx::query_as(
        "SELECT IF(?,LEFT(p.content,131072),NULL) AS content,p.published_at,p.updated_at,p.slug, p.title, p.summary, p.cover, s.site_name, s.tagline, s.hero_images FROM posts p \
         LEFT JOIN (SELECT site_name, tagline, hero_images FROM site_config ORDER BY id LIMIT 1) s ON TRUE \
         WHERE (p.slug = ? OR p.id=(SELECT post_id FROM post_aliases WHERE slug=?)) AND p.status = ? AND p.published_at IS NOT NULL AND p.published_at <= ?",
    )
    .bind(page).bind(slug).bind(slug)
    .bind(POST_STATUS_PUBLISHED)
    .bind(Utc::now().naive_utc())
    .fetch_optional(&state.db)
    .await
    .map_err(|e| ApiError::internal(format!("load social card failed: {e}")))?;
    let Some(post) = post else {
        return Ok(no_card());
    };
    if matches!(kind, CardKind::Article) && slug != post.slug {
        return Ok(permanent(state, &post.slug));
    }
    card_response(
        state,
        post.site,
        Card {
            kind,
            title: Some(&post.title),
            description: post.summary.as_deref(),
            cover: post.cover.as_deref(),
            canonical: state.config.post_url(&post.slug),
        },
        page.then(|| Page {
            article: Some((
                post.content.as_deref().unwrap_or_default(),
                post.published_at,
                post.updated_at,
            )),
        }),
    )
    .await
}

pub async fn social_card(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
) -> Result<Response, ApiError> {
    if !try_read_modules(&state).await?.enable_blog {
        return Ok(no_card());
    }
    article_card(&state, &slug, CardKind::LegacyArticle, false).await
}

// 代理传入原始请求 URI。先去掉查询，再按路径段解码一次，拒绝借编码改变路由层级。
fn preview_path(uri: &str) -> Option<String> {
    let path = uri.split('?').next()?.strip_prefix('/')?;
    if path.starts_with('/') || path.contains("//") || path.contains('#') {
        return None;
    }
    for part in path.split('%').skip(1) {
        let digits = part.get(..2)?;
        if !digits.bytes().all(|b| b.is_ascii_hexdigit()) || digits.eq_ignore_ascii_case("2f") {
            return None;
        }
    }
    let path = percent_decode_str(path.trim_end_matches('/'))
        .decode_utf8()
        .ok()?;
    if path.contains('\\')
        || path.chars().any(char::is_control)
        || path.split('/').any(|segment| matches!(segment, "." | ".."))
    {
        return None;
    }
    Some(path.into_owned())
}

fn hostname(authority: &str) -> Option<String> {
    if authority.contains('@') {
        return None;
    }
    let parsed = authority.parse::<Authority>().ok()?;
    Some(parsed.host().trim_end_matches('.').to_ascii_lowercase())
}

// Host 仅用于匹配已配置站点，绝不用于拼接 canonical 或图片地址。
fn preview_route(
    config: &GatewayConfig,
    headers: &HeaderMap,
    uri: &str,
) -> Option<(&'static str, String)> {
    let host = hostname(headers.get(header::HOST)?.to_str().ok()?)?;
    let path = preview_path(uri)?;
    let domain = hostname(&config.site_domain)?;
    let origin = Url::parse(&config.site_url).ok()?;
    let site = origin.host_str()?;
    if !config.is_production() {
        if host != domain
            && host != site
            && !matches!(host.as_str(), "localhost" | "127.0.0.1" | "[::1]")
        {
            return None;
        }
        let (prefix, rest) = path.split_once('/').unwrap_or((&path, ""));
        return match prefix {
            "blog" => Some(("blog", rest.into())),
            "share" => Some(("share", rest.into())),
            _ => Some(("home", path)),
        };
    }
    for configured in [domain.as_str(), site] {
        let root = configured.strip_prefix("www.").unwrap_or(configured);
        if host == root || host.strip_prefix("www.") == Some(root) {
            return Some(("home", path));
        }
        for area in ["blog", "share"] {
            if host == format!("{area}.{root}") {
                return Some((area, path));
            }
        }
    }
    None
}

// 与浏览器端一致，只有列表页保留有效筛选和分页，固定顺序并重新编码。
fn list_url(area: &str, base: String, uri: &str) -> String {
    let base = format!("{base}/");
    let (Ok(mut url), Some((_, query))) = (Url::parse(&base), uri.split_once('?')) else {
        return base;
    };
    let mut source = url.clone();
    source.set_query(Some(query));
    let first = |name: &str| {
        source
            .query_pairs()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value)
    };
    let fields: &[(&str, usize)] = match area {
        "blog" => &[("category", 64), ("tag", 64)],
        "share" => &[("mood", 32)],
        _ => return base,
    };
    for &(name, max) in fields {
        let Some(raw) = first(name) else {
            continue;
        };
        let value = raw.trim();
        if !value.is_empty() && value.chars().count() <= max && !value.chars().any(char::is_control)
        {
            url.query_pairs_mut().append_pair(name, value);
        }
    }
    if let Some(page @ 2..) = first("page")
        .filter(|s| s.bytes().all(|b| b.is_ascii_digit()))
        .and_then(|s| s.parse::<u32>().ok())
    {
        url.query_pairs_mut().append_pair("page", &page.to_string());
    }
    url.into()
}

async fn read_site(state: &AppState) -> Result<SiteCard, ApiError> {
    Ok(sqlx::query_as(
        "SELECT site_name, tagline, hero_images FROM site_config ORDER BY id LIMIT 1",
    )
    .fetch_optional(&state.db)
    .await?
    .unwrap_or_default())
}
fn permanent(state: &AppState, slug: &str) -> Response {
    (
        StatusCode::MOVED_PERMANENTLY,
        CARD_HEADERS,
        [(header::LOCATION, state.config.post_url(slug))],
    )
        .into_response()
}

// Internal lookup; Nginx serves the SPA on a miss. Never expose a draft or a future post.
pub async fn resolve_alias(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let Some(("blog", slug)) = headers
        .get("x-qingci-page")
        .and_then(|v| v.to_str().ok())
        .and_then(|uri| preview_route(&state.config, &headers, uri))
    else {
        return Ok([("x-accel-redirect", "/index.html")].into_response());
    };
    if slug.is_empty()
        || slug.contains('/')
        || slug.chars().count() > 255
        || matches!(slug.as_str(), "archive" | "search")
    {
        return Ok([("x-accel-redirect", "/index.html")].into_response());
    }
    let current:Option<String>=sqlx::query_scalar("SELECT p.slug FROM post_aliases a JOIN posts p ON p.id=a.post_id WHERE a.slug=? AND p.status=1 AND p.published_at<=UTC_TIMESTAMP() AND NOT EXISTS(SELECT 1 FROM posts WHERE slug=?)")
        .bind(&slug).bind(&slug).fetch_optional(&state.db).await?;
    if let Some(name) = current {
        if name != slug && try_read_modules(&state).await?.enable_blog {
            return Ok(permanent(&state, &name));
        }
    }
    Ok([("x-accel-redirect", "/index.html")].into_response())
}

pub async fn public_page(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let response = page_response(state, headers, true).await?;
    // A real route miss may fall through to Vue. Leave direct requests to
    // Nginx internal locations as 404 instead of rewriting every 404.
    if response.status() == StatusCode::NOT_FOUND {
        return Ok([("x-accel-redirect", "/index.html")].into_response());
    }
    Ok(response)
}
pub async fn social_meta(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    page_response(state, headers, false).await
}
async fn page_response(
    state: Arc<AppState>,
    headers: HeaderMap,
    page: bool,
) -> Result<Response, ApiError> {
    let config = &state.config;
    let Some(uri) = headers
        .get("x-qingci-page")
        .and_then(|v| std::str::from_utf8(v.as_bytes()).ok())
    else {
        return Ok(no_card());
    };
    let Some((area, path)) = preview_route(config, &headers, uri) else {
        return Ok(no_card());
    };
    let modules = try_read_modules(&state).await?;
    let home = &config.site_url;
    let year_title;
    let (title, description, canonical) = match (area, path.as_str()) {
        ("home", "") => (None, None, format!("{home}/")),
        ("home", "about") => (
            Some("关于"),
            Some("站点与作者介绍。"),
            format!("{home}/about"),
        ),
        ("home", "portal") if modules.enable_portal => (
            Some("服务导航"),
            Some("常用服务与实用工具，一站直达。"),
            format!("{home}/portal"),
        ),
        ("home", "cube") if modules.enable_tools => (
            Some("三阶魔方复原"),
            Some("拍照识别或手动填入六面颜色，在浏览器内比较复原方案，跟随立体动画逐步还原。"),
            format!("{home}/cube"),
        ),
        ("share", "") if modules.enable_share => (
            Some("生活分享"),
            Some("记录当下的状态。"),
            list_url(area, config.area_url(area), uri),
        ),
        ("share", p) if modules.enable_share && p.starts_with("moment/") => {
            let Ok(id) = p[7..].parse::<i64>() else {
                return Ok(no_card());
            };
            if id <= 0 || id.to_string() != p[7..] {
                return Ok(no_card());
            }
            let Some((content, images)) = sqlx::query_as::<_, (String, Option<Json<Vec<String>>>)>(
                "SELECT LEFT(content,1000),images FROM shares WHERE id=?",
            )
            .bind(id)
            .fetch_optional(&state.db)
            .await?
            else {
                return Ok(no_card());
            };
            let site = read_site(&state).await?;
            return card_response(
                &state,
                site,
                Card {
                    kind: CardKind::Article,
                    title: Some("生活分享"),
                    description: Some(&content),
                    cover: images.as_ref().and_then(|v| v.first()).map(String::as_str),
                    canonical: format!("{}/moment/{id}", config.area_url(area)),
                },
                page.then(Page::default),
            )
            .await;
        }
        ("blog", _) if !modules.enable_blog => return Ok(no_card()),
        ("blog", "") => (
            Some("博客"),
            Some("长文、笔记与沉淀。"),
            list_url(area, config.area_url(area), uri),
        ),
        ("blog", "archive") => (
            Some("归档"),
            Some("按年份浏览全部文章。"),
            format!("{}/archive", config.blog_base_url()),
        ),
        ("blog", path) if path.starts_with("archive/") => {
            let year = &path["archive/".len()..];
            if year.len() != 4
                || !year
                    .parse::<u16>()
                    .is_ok_and(|n| (1900..=9999).contains(&n))
            {
                return Ok(no_card());
            }
            year_title = format!("{year} 年归档");
            (
                Some(year_title.as_str()),
                Some("按年份浏览全部文章。"),
                format!("{}/archive/{year}", config.blog_base_url()),
            )
        }
        ("blog", slug)
            if !slug.contains('/')
                && !slug.eq_ignore_ascii_case("search")
                && !slug.eq_ignore_ascii_case("archive")
                && slug.chars().count() <= 255 =>
        {
            return article_card(&state, slug, CardKind::Article, page).await;
        }
        _ => return Ok(no_card()),
    };
    let site = read_site(&state).await?;
    card_response(
        &state,
        site,
        Card {
            kind: CardKind::Website,
            title,
            description,
            cover: None,
            canonical,
        },
        page.then(Page::default),
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn public_article_escapes_markup_and_keeps_one_entry_fragment() {
        let title = "</script><script>alert(1)</script><!--# include virtual=\"/bad\" -->";
        let now = Utc::now().naive_utc();
        let html = render_page(
            &SiteCard::default(),
            "https://example.org",
            Card {
                kind: CardKind::Article,
                title: Some(title),
                description: Some(title),
                cover: None,
                canonical: "https://blog.example.org/article".into(),
            },
            Page {
                article: Some(("公开段落\n\n<!--# echo var=\"request_uri\" -->", now, now)),
            },
        );
        assert_eq!(html.matches("<!--#").count(), 1);
        assert!(html.contains("公开段落") && html.contains("qc-entry.html"));
        assert!(!html.contains("<script>"));
        let data = html
            .split_once("application/ld+json\">")
            .unwrap()
            .1
            .split_once("</script>")
            .unwrap()
            .0;
        let schema: serde_json::Value = serde_json::from_str(data).unwrap();
        assert_eq!(schema["@graph"][0]["headline"], title);
        assert_eq!(schema["@graph"][1]["@type"], "BreadcrumbList");
    }

    #[test]
    fn card_resolves_covers_and_rejects_unsafe_schemes() {
        let site = "https://example.org";
        let settings = SiteCard {
            hero_images: Some(Json(serde_json::json!([
                null,
                "data:text/plain,x",
                "/first.webp",
                "/other.webp"
            ]))),
            ..SiteCard::default()
        };
        assert_eq!(
            card_image(site, Some("/uploads/pic.jpg"), &settings),
            "https://example.org/uploads/pic.jpg"
        );
        assert_eq!(
            card_image(site, Some("//cdn.example.org/image"), &SiteCard::default()),
            "https://cdn.example.org/image"
        );
        for invalid in [
            None,
            Some(""),
            Some("javascript:alert(1)"),
            Some("data:text/html,unsafe"),
            Some("https://["),
            Some("https://u:secret@example.org/image"),
        ] {
            assert_eq!(
                card_image(site, invalid, &settings),
                "https://example.org/first.webp"
            );
            assert_eq!(
                card_image(site, invalid, &SiteCard::default()),
                "https://example.org/lake-card.jpg"
            );
        }
    }

    #[test]
    fn canonical_lists_only_retain_the_first_valid_filter_and_page() {
        let base = "https://blog.example.org";
        let list = |uri: &str| list_url("blog", base.into(), uri);
        assert_eq!(
            list("/?tag=a%26b&tag=other&category=+web+&mood=test&page=003&token=secret"),
            "https://blog.example.org/?category=web&tag=a%26b&page=3"
        );
        for page in ["1", "0", "3.5", "%2B5", "4294967296"] {
            assert_eq!(
                list(&format!(
                    "/?tag=a%0Db&category={}&page={page}",
                    "x".repeat(65)
                )),
                "https://blog.example.org/"
            );
        }
    }

    #[test]
    fn card_escapes_fields_after_truncating_description_by_character() {
        let mut site = SiteCard {
            site_name: Some("<站名>".into()),
            tagline: Some("站点签名".into()),
            hero_images: None,
            sharing: Sharing::default(),
        };
        let render = |site: &SiteCard, description: &str| {
            render_card(
                site,
                "https://example.org",
                Card {
                    kind: CardKind::Article,
                    title: Some("\"'标题\" & <script>"),
                    description: Some(description),
                    cover: Some("/uploads/pic?a=1&b=2"),
                    canonical: "https://blog.example.org/test".into(),
                },
            )
        };
        let html = render(&site, &format!("{}&截断", "诗".repeat(199)));
        assert!(html.contains("&quot;&#x27;标题&quot; &amp; &lt;script&gt; · &lt;站名&gt;"));
        assert!(!html.contains("<script>"));
        assert!(html.contains(&format!("{}&amp;\"", "诗".repeat(199))));
        assert!(!html.contains("截断"));
        assert!(html.contains("https://example.org/uploads/pic?a=1&amp;b=2"));
        assert!(
            render(&site, " **重点** \n[示例](https://example.org) <b>文字</b>")
                .contains(r#"content="重点 示例 文字""#)
        );
        assert!(render(&site, "").contains("站点签名"));
        site.site_name = None;
        assert!(render(&site, "").contains("记录与输出"));
    }

    #[test]
    fn preview_path_decodes_each_segment_once_and_discards_query() {
        assert_eq!(
            preview_path("/blog/l%C3%BC%25/?token=a+%2Fb").as_deref(),
            Some("blog/lü%")
        );
        assert_eq!(preview_path("/%252F").as_deref(), Some("%2F"));
        for invalid in [
            "",
            "https://x",
            "//x",
            "/blog//a",
            "/blog/a%2Fb",
            "/%5C",
            "/a/%2e.",
            "/./",
            "/%0d",
            "/%ff",
            "/%2",
            "/%zz",
        ] {
            assert!(preview_path(invalid).is_none(), "{invalid}");
        }
    }
}
