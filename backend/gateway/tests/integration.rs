mod common;

use std::path::PathBuf;
use std::sync::Arc;

use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use chrono::{Duration, NaiveDate, Utc};
use http_body_util::BodyExt;
use qingci_gateway::config::GatewayConfig;
use qingci_gateway::modules::traffic::TrafficTracker;
use qingci_gateway::{build_router, AppState};
use serde_json::{json, Value};
use sqlx::mysql::MySqlPoolOptions;
use sqlx::MySqlPool;
use tower::ServiceExt;

fn test_config(db_url: String) -> GatewayConfig {
    GatewayConfig {
        app_name: "qingci-web".to_string(),
        app_env: "development".to_string(),
        site_domain: "localhost:5173".to_string(),
        site_url: "http://localhost:5173".to_string(),
        expose_error_detail: true,
        database_url: db_url,
        secret_key: "test-secret-key-0123456789abcdef".to_string(),
        bind_addr: "127.0.0.1:0".parse().expect("addr"),
        webssh_max_sessions: 2,
        webssh_idle_timeout_secs: 600,
        cors_origins: vec!["http://localhost:5173".to_string()],
        cert_dir: PathBuf::from("/tmp/qingci-gw-test-certs"),
        sites_dir: PathBuf::from("/tmp/qingci-gw-test-sites"),
        drops_dir: PathBuf::from("/tmp/qingci-gw-test-drops"),
        upload_dir: std::env::temp_dir().join("qingci-test-uploads"),
        session_expire_days: 7,
        session_max_age_days: 30,
        setup_requires_token: false,
        cert_reload_cmd: String::new(),
    }
}

async fn reset_tables(pool: &MySqlPool) {
    let mut conn = pool.acquire().await.expect("acquire conn");
    sqlx::query("SET FOREIGN_KEY_CHECKS = 0")
        .execute(&mut *conn)
        .await
        .expect("fk off");
    for tbl in [
        "post_tags",
        "posts",
        "categories",
        "tags",
        "shares",
        "site_config",
    ] {
        sqlx::query(sqlx::AssertSqlSafe(format!("TRUNCATE TABLE `{tbl}`")))
            .execute(&mut *conn)
            .await
            .expect("truncate");
    }
    sqlx::query("SET FOREIGN_KEY_CHECKS = 1")
        .execute(&mut *conn)
        .await
        .expect("fk on");
}

async fn send(
    app: &axum::Router,
    uri: &str,
    host: Option<&str>,
) -> (StatusCode, axum::http::HeaderMap, String) {
    let mut builder = Request::builder().method("GET").uri(uri);
    if let Some(h) = host {
        builder = builder.header(header::HOST, h);
    }
    send_request(app, builder).await
}

async fn send_request(
    app: &axum::Router,
    builder: axum::http::request::Builder,
) -> (StatusCode, axum::http::HeaderMap, String) {
    let resp = app
        .clone()
        .oneshot(builder.body(Body::empty()).expect("body"))
        .await
        .expect("oneshot");
    let status = resp.status();
    let headers = resp.headers().clone();
    let bytes = resp
        .into_body()
        .collect()
        .await
        .expect("collect")
        .to_bytes();
    (
        status,
        headers,
        String::from_utf8(bytes.to_vec()).expect("utf8"),
    )
}

async fn preview(app: &axum::Router, host: &str, path: &str, expected: StatusCode) -> String {
    let builder = Request::get("/social-card/_/meta")
        .header(header::HOST, host)
        .header("X-Qingci-Page", path);
    let (status, headers, html) = send_request(app, builder).await;
    assert_eq!(status, expected, "{host}{path}");
    assert_eq!(headers[header::CACHE_CONTROL], "no-store");
    assert!(headers
        .get_all(header::VARY)
        .iter()
        .any(|v| v == "User-Agent"));
    assert!(!headers.contains_key(header::LOCATION));
    assert!(!html.contains("refresh") && !html.contains("secret"));
    if expected == StatusCode::NOT_FOUND {
        assert!(html.is_empty());
    } else {
        assert_eq!(headers[header::CONTENT_TYPE], "text/html; charset=utf-8");
        assert!(html.contains(r#"name="twitter:card" content="summary_large_image""#));
    }
    html
}

async fn verify_previews(config: &GatewayConfig, pool: &MySqlPool) -> axum::Router {
    let app = build_router(Arc::new(AppState::new(config.clone(), pool.clone())));
    for (path, title) in [
        ("/", "测试站点"),
        ("/about", "关于"),
        ("/portal", "服务导航"),
        ("/cube", "三阶魔方复原"),
        ("/blog/", "博客"),
        ("/blog/archive", "归档"),
        ("/blog/archive/2025", "2025 年归档"),
        ("/share/", "生活分享"),
    ] {
        let html = preview(&app, "127.0.0.1:8090", path, StatusCode::OK).await;
        assert!(html.contains(&format!(
            r#"rel="canonical" href="http://localhost:5173{path}""#
        )));
        assert!(html.contains(&format!(r#"property="og:title" content="{title}""#)));
        assert!(html.contains(r#"property="og:type" content="website""#));
        assert!(html.contains("http://localhost:5173/uploads/a.webp"));
    }
    for path in [
        "/d/secret",
        "/p/secret",
        "/admin",
        "/exam/secret",
        "/blog/search",
        "/blog/post-draft",
        "/blog/post-future",
        "/blog/archive/1899",
        "/blog/archive/2025/1",
        "/share/secret",
    ] {
        preview(&app, "localhost", path, StatusCode::NOT_FOUND).await;
    }

    let mut prod = config.clone();
    prod.app_env = "production".into();
    prod.site_domain = "example.org".into();
    prod.site_url = "https://www.example.org".into();
    let production = build_router(Arc::new(AppState::new(prod, pool.clone())));
    let html = preview(&production, "example.org", "/?token=secret", StatusCode::OK).await;
    assert!(html.contains(r#"property="og:url" content="https://www.example.org/""#));
    let html = preview(
        &production,
        "BLOG.EXAMPLE.ORG:443",
        "/post-old?tag=secret",
        StatusCode::OK,
    )
    .await;
    assert!(html.contains(r#"property="og:url" content="https://blog.example.org/post-old""#));
    assert!(html.contains(r#"property="og:type" content="article""#));
    assert!(!html.contains("old body"));
    let html = preview(
        &production,
        "blog.example.org",
        "/?page=2&tag=rust&utm_source=secret&category=tech",
        StatusCode::OK,
    )
    .await;
    assert!(html.contains("https://blog.example.org/?category=tech&amp;tag=rust&amp;page=2"));
    let html = preview(
        &production,
        "share.example.org",
        "/?tag=secret&mood=%E5%BC%80%E5%BF%83&page=1",
        StatusCode::OK,
    )
    .await;
    assert!(html.contains(r#"https://share.example.org/?mood=%E5%BC%80%E5%BF%83""#));
    for host in [
        "admin.example.org",
        "exam.example.org",
        "blog.example.org.evil.test",
        "evil.test",
    ] {
        preview(&production, host, "/", StatusCode::NOT_FOUND).await;
    }

    // Settings edits alter the preview immediately, without leaking a cached page.
    sqlx::query("INSERT INTO ops_kv_state(`key`,value_json,updated_at) VALUES('links.sharing',?,UTC_TIMESTAMP())")
        .bind(r#"{"title_template":"{title} | {site}","cover":"/uploads/social.jpg","summary":"中文摘要"}"#)
        .execute(pool).await.unwrap();
    let updated = preview(&app, "localhost", "/", StatusCode::OK).await;
    for sample in [
        r#"property="og:title" content="测试站点""#,
        "中文摘要",
        "http://localhost:5173/uploads/social.jpg",
    ] {
        assert!(updated.contains(sample), "{updated}");
    }
    let article = preview(&app, "localhost", "/blog/post-new", StatusCode::OK).await;
    assert!(article.contains("Rust 最新篇 | 测试站点"));
    sqlx::query("DELETE FROM ops_kv_state WHERE `key`='links.sharing'")
        .execute(pool)
        .await
        .unwrap();
    let original = preview(&app, "localhost", "/", StatusCode::OK).await;
    assert!(!original.contains("中文摘要"));
    assert!(original.contains("uploads/a.webp"));
    sqlx::query("UPDATE posts SET slug = 'lü-xing', cover = '/uploads/trip.webp' WHERE id = 3")
        .execute(pool)
        .await
        .unwrap();
    let html = preview(&app, "localhost", "/blog/l%C3%BC-xing", StatusCode::OK).await;
    assert!(html.contains("http://localhost:5173/uploads/trip.webp"));
    for path in ["/feed.xml", "/sitemap.xml", "/social-card/l%C3%BC-xing"] {
        let (_, _, body) = send(&app, path, None).await;
        assert!(body.contains("http://localhost:5173/blog/l%C3%BC-xing"));
    }
    app
}

async fn get_json(app: &axum::Router, uri: &str) -> (StatusCode, Value) {
    let (status, _, text) = send(app, uri, None).await;
    let val: Value = serde_json::from_str(&text).unwrap_or_else(|e| panic!("bad json {e}: {text}"));
    (status, val)
}

#[tokio::test]
async fn test_public_read_only_gateway_endpoints() {
    let Some(db_url) = common::database_url() else {
        return;
    };
    let pool = MySqlPoolOptions::new()
        .max_connections(4)
        .connect(&db_url)
        .await
        .expect("connect test MySQL");

    reset_tables(&pool).await;

    let cfg = test_config(db_url);
    let app = build_router(Arc::new(AppState::new(cfg.clone(), pool.clone())));

    // 1. Health endpoints
    let (status, val) = get_json(&app, "/api/v1/gateway/health").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(val["service"], "qingci-gateway");

    let (status, val) = get_json(&app, "/api/v1/health").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(val["code"], 0);
    assert_eq!(val["data"]["server"], "rust");
    assert_eq!(val["data"]["accel"]["backend"], "rust");
    assert_eq!(val["data"]["version"], env!("CARGO_PKG_VERSION"));

    let (status, val) = get_json(&app, "/api/v1/health/db").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(val["data"]["database"], "up");

    // 2. Home config & about (empty table defaults -> populated row with partial theme merge)
    let (status, val) = get_json(&app, "/api/v1/home/config").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(val["data"]["site_name"], "清辞");
    assert_eq!(val["data"]["hero_images"], json!([]));
    assert_eq!(val["data"]["theme"]["background_blur"], 6);
    assert!(val["data"]["updated_at"].is_null());

    let (status, val) = get_json(&app, "/api/v1/home/about").await;
    assert_eq!(status, StatusCode::OK);
    assert!(val["data"]["about_content"]
        .as_str()
        .expect("str")
        .contains("## 关于"));

    let now = Utc::now().naive_utc();
    sqlx::query(
        "INSERT INTO site_config (id, site_name, tagline, about_content, hero_images, social_links, theme, \
         icp_enabled, icp_link, police_enabled, police_link, updated_at) \
         VALUES (1, '测试站点', 'Rust Gateway', '你好世界', ?, ?, ?, 1, 'https://beian.miit.gov.cn/', 0, 'https://beian.mps.gov.cn/', ?)",
    )
    .bind(sqlx::types::Json(json!(["/uploads/a.webp"])))
    .bind(sqlx::types::Json(json!([])))
    .bind(sqlx::types::Json(json!({ "accent": "#ff88aa" })))
    .bind(now)
    .execute(&pool)
    .await
    .expect("insert site_config");

    let (status, val) = get_json(&app, "/api/v1/home/config").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(val["data"]["site_name"], "测试站点");
    assert_eq!(val["data"]["theme"]["accent"], "#ff88aa");
    assert_eq!(val["data"]["theme"]["background_blur"], 6);
    assert_eq!(val["data"]["icp_enabled"], true);

    let startup = "/api/v1/home/bootstrap";
    let (status, headers, response) = send(&app, startup, None).await;
    assert_eq!(status, StatusCode::OK);
    let snapshot: Value = serde_json::from_str(&response).unwrap();
    assert_eq!(snapshot["data"]["config"], val["data"]);
    assert!(snapshot["data"]["modules"]["enable_blog"].is_boolean());
    let tag = &headers[header::ETAG];
    assert_eq!(headers["x-request-id"].len(), 20);
    let (status, headers, body) = send_request(
        &app,
        Request::get(startup).header(header::IF_NONE_MATCH, tag),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_MODIFIED);
    assert_eq!(headers[header::ETAG], tag);
    assert!(body.is_empty());
    assert_eq!(
        send(&app, "/api/v1/home/background/missing.webp", None)
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        send(&app, "/api/v1/ops/performance", None).await.0,
        StatusCode::UNAUTHORIZED
    );

    let (status, val) = get_json(&app, "/api/v1/home/about").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(val["data"]["about_content"], "你好世界");

    // 3. Seed blog taxonomy & posts (2025 old, 2026 mid, 2026 latest, draft, future scheduled)
    sqlx::query("INSERT INTO categories (id, name, slug) VALUES (1, '技术', 'tech')")
        .execute(&pool)
        .await
        .expect("insert cat");
    sqlx::query(
        "INSERT INTO tags (id, name, slug) VALUES (1, 'Rust', 'rust'), (2, 'Axum', 'axum')",
    )
    .execute(&pool)
    .await
    .expect("insert tags");

    // 固定已发布文章的归档年份，避免元旦前后相对日期落在三个不同年份。
    let t_mid = NaiveDate::from_ymd_opt(2026, 1, 1)
        .and_then(|day| day.and_hms_opt(0, 0, 0))
        .expect("2026 archive boundary");
    let t_2025 = t_mid - Duration::seconds(1);
    let t_new = t_mid + Duration::days(1);
    let t_future = now + Duration::days(2);

    sqlx::query(
        "INSERT INTO posts (id, title, slug, summary, content, category_id, status, published_at, views, created_at, updated_at) VALUES \
         (1, 'Rust & <Axum> 入门', 'post-old', '旧文摘要', 'old body', 1, 1, ?, 0, ?, ?), \
         (2, 'Axum 实战', 'post-mid', '中篇摘要', 'mid body', 1, 1, ?, 0, ?, ?), \
         (3, 'Rust 最新篇', 'post-new', '新篇摘要', 'new body', 1, 1, ?, 0, ?, ?), \
         (4, '草稿文章', 'post-draft', '不应可见', 'draft', 1, 0, NULL, 0, ?, ?), \
         (5, '定时文章', 'post-future', '未来发布', 'future', 1, 1, ?, 0, ?, ?)",
    )
    .bind(t_2025)
    .bind(t_2025)
    .bind(t_2025)
    .bind(t_mid)
    .bind(t_mid)
    .bind(t_mid)
    .bind(t_new)
    .bind(t_new)
    .bind(t_new)
    .bind(now)
    .bind(now)
    .bind(t_future)
    .bind(t_future)
    .bind(t_future)
    .execute(&pool)
    .await
    .expect("insert posts");

    sqlx::query("INSERT INTO post_tags (post_id, tag_id) VALUES (1,1),(1,2),(2,1),(2,2),(3,1)")
        .execute(&pool)
        .await
        .expect("insert post_tags");

    // Blog categories & tags
    let (status, val) = get_json(&app, "/api/v1/blog/categories").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(val["data"][0]["slug"], "tech");

    let (status, val) = get_json(&app, "/api/v1/blog/tags").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(val["data"].as_array().expect("arr").len(), 2);
    assert_eq!(val["data"][0]["slug"], "axum");

    // Blog list filtering, pagination, validation
    let (status, val) = get_json(&app, "/api/v1/blog/posts?page=1&page_size=200").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(val["data"]["total"], 3);
    assert_eq!(val["data"]["page_size"], 100);
    assert_eq!(val["data"]["items"][0]["slug"], "post-new");
    assert!(val["data"]["items"][0].get("content").is_none());

    let (status, val) = get_json(&app, "/api/v1/blog/posts?tag=axum&category=tech").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(val["data"]["total"], 2);

    let (status, val) = get_json(&app, "/api/v1/blog/posts?keyword=最新").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(val["data"]["total"], 1);
    assert_eq!(val["data"]["items"][0]["slug"], "post-new");

    let (status, val) = get_json(&app, "/api/v1/blog/posts?category=missing").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(val["code"], 30003);

    let (status, val) = get_json(&app, "/api/v1/blog/posts?tag=missing").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(val["code"], 30004);

    let (status, val) = get_json(&app, "/api/v1/blog/posts?order=sideways").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(val["code"], 10001);

    // Blog detail + atomic views increment + prev/next + related
    let (status, val) = get_json(&app, "/api/v1/blog/posts/post-mid").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(val["data"]["views"], 1);
    assert_eq!(val["data"]["content"], "mid body");
    assert_eq!(val["data"]["prev"]["slug"], "post-new");
    assert_eq!(val["data"]["next"]["slug"], "post-old");
    assert_eq!(val["data"]["related"][0]["slug"], "post-old");

    let (_, val2) = get_json(&app, "/api/v1/blog/posts/post-mid").await;
    assert_eq!(val2["data"]["views"], 2);

    let (status, val) = get_json(&app, "/api/v1/blog/posts/post-draft").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(val["code"], 30001);

    let (status, val) = get_json(&app, "/api/v1/blog/posts/post-future").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(val["code"], 30001);

    // Blog archive endpoints
    let (status, val) = get_json(&app, "/api/v1/blog/archive").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        val["data"],
        json!([{"year": 2026, "total": 2}, {"year": 2025, "total": 1}])
    );

    let (status, val) = get_json(&app, "/api/v1/blog/archive/all").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(val["data"][0]["total"], 2);

    let (status, val) = get_json(&app, "/api/v1/blog/archive/2026").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(val["data"].as_array().expect("arr").len(), 2);

    // 4. SEO & RSS endpoints
    let (status, headers, body) = send(&app, "/sitemap.xml", None).await;
    assert_eq!(status, StatusCode::OK);
    assert!(headers
        .get(header::CONTENT_TYPE)
        .expect("ct")
        .to_str()
        .expect("str")
        .starts_with("application/xml"));
    assert!(body.contains("post-new"));
    assert!(!body.contains("post-draft"));
    assert!(!body.contains("post-future"));
    assert_eq!(body.matches("<url>").count(), 10);
    for page in ["/portal", "/cube", "/blog/", "/blog/archive", "/share/"] {
        assert!(body.contains(&format!("{page}</loc>")));
    }

    let (status, headers, body) = send(&app, "/feed.xml", None).await;
    assert_eq!(status, StatusCode::OK);
    assert!(headers
        .get(header::CONTENT_TYPE)
        .expect("ct")
        .to_str()
        .expect("str")
        .starts_with("application/rss+xml"));
    assert!(body.contains("Rust &amp; &lt;Axum&gt; 入门"));
    assert!(!body.contains("草稿文章"));

    let (status, headers, card) =
        send(&app, "/social-card/post-old", Some("other.example.org")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers[header::CACHE_CONTROL], "no-store");
    assert_eq!(headers[header::CONTENT_TYPE], "text/html; charset=utf-8");
    assert!(card.contains(r#"rel="canonical" href="http://localhost:5173/blog/post-old""#));
    assert!(card.contains(r#"property="og:site_name" content="测试站点""#));
    assert!(card.contains(r#"property="og:title" content="Rust &amp; &lt;Axum&gt; 入门""#));
    assert!(card.contains(r#"name="twitter:description" content="旧文摘要""#));
    assert!(card.contains("http://localhost:5173/uploads/a.webp"));
    assert!(card
        .contains(r#"http-equiv="refresh" content="0;url=http://localhost:5173/blog/post-old""#));
    assert!(!card.contains("old body"));
    let preview_app = verify_previews(&cfg, &pool).await;
    let views: i64 = sqlx::query_scalar("SELECT views FROM posts WHERE slug = 'post-old'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(views, 0);
    for slug in ["post-draft", "post-future", "missing"] {
        let (status, headers, body) = send(&app, &format!("/social-card/{slug}"), None).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(headers[header::CACHE_CONTROL], "no-store");
        assert!(body.is_empty());
    }

    let (status, _, body) = send(&app, "/robots.txt", Some("www.example.com")).await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("Allow: /"));
    assert!(body.contains("User-agent: GPTBot"));
    assert!(body.contains("Disallow: /d/"));
    assert!(body.contains("Sitemap: http://localhost:5173/sitemap.xml"));

    let (_, _, admin_robots) = send(&app, "/robots.txt", Some("admin.example.com")).await;
    assert!(admin_robots.contains("Disallow: /"));
    assert!(!admin_robots.contains("Allow: /"));

    let (_, _, exam_robots) = send(&app, "/robots.txt", Some("exam.example.com:443")).await;
    assert!(exam_robots.contains("Disallow: /"));

    sqlx::query(
        "INSERT INTO ops_kv_state (`key`, value_json, updated_at) VALUES ('platform_modules', ?, NOW()) \
         ON DUPLICATE KEY UPDATE value_json = VALUES(value_json)",
    )
    .bind(r#"{"enable_blog":false,"enable_portal":false,"enable_share":false,"enable_tools":false}"#)
    .execute(&pool)
    .await
    .unwrap();
    let (_, _, hidden) = send(&app, "/sitemap.xml", None).await;
    assert!(!hidden.contains("/cube</loc>"));
    for path in ["/portal", "/cube", "/blog", "/blog/post-old", "/share"] {
        preview(&preview_app, "localhost", path, StatusCode::NOT_FOUND).await;
    }
    sqlx::query("UPDATE ops_kv_state SET value_json = ? WHERE `key` = 'platform_modules'")
        .bind(r#"{"enable_blog":false,"enable_portal":false,"enable_share":false,"enable_tools":true}"#)
        .execute(&pool)
        .await
        .unwrap();
    let (_, _, tools_only) = send(&app, "/sitemap.xml", None).await;
    assert!(tools_only.contains("<loc>http://localhost:5173/cube</loc>"));
    assert!(!tools_only.contains("/portal</loc>"));
    let (feed_status, _, _) = send(&app, "/feed.xml", None).await;
    let (card_status, _, _) = send(&app, "/social-card/post-old", None).await;
    sqlx::query("DELETE FROM ops_kv_state WHERE `key` = 'platform_modules'")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(hidden.matches("<url>").count(), 2);
    assert_eq!(feed_status, StatusCode::NOT_FOUND);
    assert_eq!(card_status, StatusCode::NOT_FOUND);

    // 5. Share endpoints
    // 独立访客访问动态，避免与上方的文章、订阅及站点地图测试共用突发额度。
    let app = app.layer(axum::Extension(axum::extract::ConnectInfo(
        std::net::SocketAddr::from(([192, 0, 2, 40], 443)),
    )));
    sqlx::query(
        "INSERT INTO shares (id, content, images, mood, created_at) VALUES \
         (1, '第一条动态', ?, '开心', ?), \
         (2, '第二条分享', NULL, '平静', ?)",
    )
    .bind(sqlx::types::Json(json!(["/uploads/s1.webp"])))
    .bind(t_mid)
    .bind(t_new)
    .execute(&pool)
    .await
    .expect("insert shares");

    let (status, val) = get_json(&app, "/api/v1/share/shares?mood=开心").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(val["data"]["total"], 1);
    assert_eq!(
        val["data"]["items"][0]["images"],
        json!(["/uploads/s1.webp"])
    );

    let (status, val) = get_json(&app, "/api/v1/share/shares?keyword=第二").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(val["data"]["total"], 1);
    assert_eq!(val["data"]["items"][0]["images"], json!([]));

    let (status, val) = get_json(&app, "/api/v1/share/shares/1").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(val["data"]["mood"], "开心");

    let (status, val) = get_json(&app, "/api/v1/share/shares/99999").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(val["code"], 31001);

    reset_tables(&pool).await;
}

/// Check the public mount without needing credentials or a database.
fn offline_router(traffic: Arc<TrafficTracker>) -> axum::Router {
    let db_url = String::from("mysql://localhost/unused");
    let pool = MySqlPoolOptions::new().connect_lazy(&db_url).unwrap();
    let mut config = test_config(db_url);
    config.cors_origins.clear();
    let mut state = AppState::new(config, pool);
    state.traffic = traffic;
    build_router(Arc::new(state))
}

#[tokio::test]
async fn traffic_uses_templates_and_api_responses_default_to_no_store() {
    let traffic = Arc::new(TrafficTracker::new());
    let app = offline_router(traffic.clone());
    for id in ["1234", "5678"] {
        let path = format!("/api/v1/exam/proctor/snapshots/{id}/file?ticket=private-value");
        let (status, headers, _) = send(&app, &path, None).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert_eq!(headers[header::CACHE_CONTROL], "private, no-store");
    }
    let (_, headers, _) = send(&app, "/api/v1/health", None).await;
    assert_eq!(headers[header::CACHE_CONTROL], "private, no-store");
    send(&app, "/unknown-private-value", None).await;
    let summary = traffic.summary();
    assert_eq!(
        summary["top_paths"],
        json!([
            {"path":"/api/v1/exam/proctor/snapshots/{id}/file","count":2},
            {"path":"[unmatched]","count":1}
        ])
    );
}

#[tokio::test]
async fn website_api_is_registered_only_under_v1() {
    let app = offline_router(Arc::new(TrafficTracker::new()));
    let contracts: std::collections::BTreeMap<String, Vec<String>> =
        serde_json::from_str(include_str!("contracts.json")).unwrap();
    for path in ["/health", "/api/v2/health", "/api/v1/api/v1/health"] {
        assert_eq!(
            send(&app, path, None).await.0,
            StatusCode::NOT_FOUND,
            "{path}"
        );
    }
    for (index, (template, methods)) in contracts.into_iter().enumerate() {
        let path = template
            .split('/')
            .map(|p| if p.starts_with('{') { "1" } else { p })
            .collect::<Vec<_>>()
            .join("/");
        let suffix = path.strip_prefix("/api/v1/").expect("versioned API path");
        let legacy = Request::builder()
            .method("OPTIONS")
            .uri(format!("/api/{suffix}"))
            .body(Body::empty())
            .unwrap();
        assert_eq!(
            app.clone().oneshot(legacy).await.unwrap().status(),
            StatusCode::NOT_FOUND,
            "unexpected unversioned route for {template}"
        );
        let req = Request::builder()
            .method("OPTIONS")
            .uri(&path)
            // Probe the complete contract without charging all routes to one test client.
            .extension(axum::extract::ConnectInfo(std::net::SocketAddr::from((
                [192, 0, 2, (index / 32 + 1) as u8],
                1234,
            ))))
            .body(Body::empty())
            .unwrap();
        let resp = app.clone().oneshot(req).await.unwrap();
        let allow = resp
            .headers()
            .get(header::ALLOW)
            .and_then(|h| h.to_str().ok())
            .unwrap_or("");
        for method in methods {
            assert!(
                allow
                    .split(',')
                    .any(|m| m.trim().eq_ignore_ascii_case(&method)),
                "missing {method} {template}"
            );
        }
    }
}

#[test]
fn only_explicit_test_database_names_are_allowed() {
    for url in [
        "mysql://localhost/qingci_web_test",
        "mysql://localhost/qingci_web_test?charset=utf8mb4",
    ] {
        assert!(common::is_test_database(url));
    }
    for url in [
        "mysql://localhost",
        "mysql://localhost/qingci_web?user=_test",
        "mysql://localhost/app_test_live",
        "mysql://localhost/app%2Fother_test",
        "mysql://localhost/app%00_test",
        "postgres://localhost/qingci_web_test",
    ] {
        assert!(!common::is_test_database(url));
    }
}
