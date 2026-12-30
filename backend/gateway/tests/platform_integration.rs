mod common;

#[path = "cases/account.rs"]
mod account;
#[path = "cases/cron.rs"]
mod cron;
#[path = "cases/dashboard.rs"]
mod dashboard;
#[path = "cases/editor.rs"]
mod editor;
#[path = "cases/redirects.rs"]
mod redirects;
#[path = "cases/revisions.rs"]
mod revisions;
#[path = "cases/share.rs"]
mod share_cases;
#[path = "cases/sites.rs"]
mod sites;
#[path = "cases/workspace.rs"]
mod workspace;
use std::sync::Arc;

use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use chrono::{Duration, Utc};
use http_body_util::BodyExt;
use qingci_gateway::auth::sha256_hex;
use qingci_gateway::config::GatewayConfig;
use qingci_gateway::{build_router, AppState};
use serde_json::{json, Value};
use sqlx::mysql::MySqlPoolOptions;
use sqlx::MySqlPool;
use tower::ServiceExt;
fn multipart_body(boundary: &str, parts: &[(&str, Option<&str>, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    for (name, filename, data) in parts {
        out.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
        if let Some(fname) = filename {
            out.extend_from_slice(
                format!(
                    "Content-Disposition: form-data; name=\"{name}\"; filename=\"{fname}\"\r\n\
                     Content-Type: application/octet-stream\r\n\r\n"
                )
                .as_bytes(),
            );
        } else {
            out.extend_from_slice(
                format!("Content-Disposition: form-data; name=\"{name}\"\r\n\r\n").as_bytes(),
            );
        }
        out.extend_from_slice(data);
        out.extend_from_slice(b"\r\n");
    }
    out.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    out
}

async fn req_raw(
    app: &axum::Router,
    method: Method,
    uri: &str,
    cookie: Option<&str>,
    content_type: Option<&str>,
    body: Body,
) -> (StatusCode, axum::http::HeaderMap, Vec<u8>) {
    let mut b = Request::builder().method(method).uri(uri);
    if let Some(c) = cookie {
        b = b.header(header::COOKIE, c);
    }
    if let Some(ct) = content_type {
        b = b.header(header::CONTENT_TYPE, ct);
    }
    let resp = app
        .clone()
        .oneshot(b.body(body).expect("build req"))
        .await
        .expect("send req");
    let status = resp.status();
    let hdrs = resp.headers().clone();
    let bytes = resp
        .into_body()
        .collect()
        .await
        .expect("collect")
        .to_bytes()
        .to_vec();
    (status, hdrs, bytes)
}

async fn req_json(
    app: &axum::Router,
    method: Method,
    uri: &str,
    cookie: Option<&str>,
    payload: Option<Value>,
) -> (StatusCode, Value) {
    let (ct, body) = match payload {
        Some(v) => (Some("application/json"), Body::from(v.to_string())),
        None => (None, Body::empty()),
    };
    let (status, _, bytes) = req_raw(app, method, uri, cookie, ct, body).await;
    let val: Value = serde_json::from_slice(&bytes)
        .unwrap_or_else(|e| panic!("bad json {e}: {}", String::from_utf8_lossy(&bytes)));
    (status, val)
}

async fn seed_session(pool: &MySqlPool) -> String {
    let now = Utc::now().naive_utc();
    let exp = now + Duration::days(1);
    let _ = sqlx::query("DELETE FROM sessions").execute(pool).await;
    let _ = sqlx::query("DELETE FROM users").execute(pool).await;
    sqlx::query(
        "INSERT INTO users (singleton, username, display_name, failed_login_count, created_at) \
         VALUES (1, 'qingci', '青瓷', 0, ?)",
    )
    .bind(now)
    .execute(pool)
    .await
    .expect("insert user");
    let (user_id,): (i64,) = sqlx::query_as("SELECT id FROM users LIMIT 1")
        .fetch_one(pool)
        .await
        .expect("fetch user id");
    let token = "test-platform-session-token-123456";
    let hash = sha256_hex(token);
    sqlx::query(
        "INSERT INTO sessions (user_id, token_hash, expires_at, created_at) VALUES (?, ?, ?, ?)",
    )
    .bind(user_id)
    .bind(hash)
    .bind(exp)
    .bind(now)
    .execute(pool)
    .await
    .expect("insert session");
    format!("qingci_session={token}")
}

#[tokio::test]
async fn test_platform_modules_end_to_end() {
    let Some(db_url) = common::database_url() else {
        return;
    };
    let pool = MySqlPoolOptions::new()
        .max_connections(4)
        .connect(&db_url)
        .await
        .expect("connect test MySQL");

    for tbl in [
        "platform_cron_logs",
        "platform_cron_jobs",
        "platform_file_drops",
        "platform_pastes",
        "platform_short_links",
        "platform_portal_items",
        "platform_redirects",
        "platform_static_sites",
        "ops_proxy_rules",
    ] {
        sqlx::query(sqlx::AssertSqlSafe(format!("DELETE FROM {tbl}")))
            .execute(&pool)
            .await
            .expect("clean table");
    }

    let cookie = seed_session(&pool).await;
    let base_tmp =
        std::env::temp_dir().join(format!("qingci-gw-plat-{}", Utc::now().timestamp_millis()));
    let upload_dir = base_tmp.join("uploads");
    let cert_dir = base_tmp.join("certs");
    let sites_dir = base_tmp.join("sites");
    let drops_dir = base_tmp.join("drops");
    let cfg = GatewayConfig {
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
        cert_dir,
        sites_dir,
        drops_dir,
        upload_dir: upload_dir.clone(),
        session_expire_days: 7,
        session_max_age_days: 30,
        setup_requires_token: false,
        cert_reload_cmd: String::new(),
    };
    let make_state = |cmd: &str| {
        let mut config = cfg.clone();
        config.cert_reload_cmd = cmd.into();
        Arc::new(AppState::new(config, pool.clone()))
    };
    let build = |cmd: &str| build_router(make_state(cmd));
    let state = make_state("");
    let app = build_router(state.clone());

    // 使用历史请求样本核对参数校验规则。
    let invalid: Value =
        serde_json::from_str(include_str!("fixtures/invalid_public_content.json")).unwrap();
    for (group, method, path) in [
        ("home", Method::PUT, "/api/v1/home/config"),
        ("share", Method::POST, "/api/v1/share/admin/shares"),
    ] {
        for (case, input) in invalid[group].as_object().unwrap() {
            let (status, body) = req_json(
                &app,
                method.clone(),
                path,
                Some(&cookie),
                Some(input.clone()),
            )
            .await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "{case}");
            assert_eq!(body["code"], 10001, "{case}");
        }
    }

    // Independently exercise each workload from its own address, sharing the same database and state.
    let visitor = |n: u8| {
        app.clone()
            .layer(axum::Extension(axum::extract::ConnectInfo(
                std::net::SocketAddr::from(([192, 0, 2, n], 443)),
            )))
    };
    account::verify(&visitor(1), &cookie, &pool).await;
    dashboard::verify(&visitor(2), &cookie, &pool).await;
    workspace::verify(&visitor(3), &cookie, &pool).await;
    revisions::verify(&visitor(4), &cookie, &pool).await;
    editor::verify(&visitor(5), &cookie, &state).await;
    share_cases::verify(&visitor(6), &cookie, &upload_dir).await;

    let app = visitor(7);
    // 1. Nginx auth_request verify endpoint
    let (st, _, _) = req_raw(
        &app,
        Method::GET,
        "/api/v1/gateway/auth/verify",
        None,
        None,
        Body::empty(),
    )
    .await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);
    let (st, hdrs, _) = req_raw(
        &app,
        Method::GET,
        "/api/v1/gateway/auth/verify",
        Some(&cookie),
        None,
        Body::empty(),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(hdrs.get("X-Qingci-User").unwrap(), "qingci");

    // 2. Static site administration, publishing, rollback and streaming.
    sites::verify(&visitor(8), &cookie, &cfg).await;

    // 3. Portal public vs admin visibility & module switches
    let _ = req_json(
        &app,
        Method::POST,
        "/api/v1/platform/portal/items",
        Some(&cookie),
        Some(json!({ "name": "Public App", "url": "https://example.com", "visibility": "public" })),
    )
    .await;
    let _ = req_json(
        &app,
        Method::POST,
        "/api/v1/platform/portal/items",
        Some(&cookie),
        Some(json!({ "name": "Secret Panel", "url": "https://secret.example.com", "visibility": "admin" })),
    )
    .await;
    let (_, pub_portal) = req_json(&app, Method::GET, "/api/v1/platform/portal", None, None).await;
    assert_eq!(pub_portal["data"]["items"].as_array().unwrap().len(), 1);
    let (_, adm_portal) = req_json(
        &app,
        Method::GET,
        "/api/v1/platform/portal",
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(adm_portal["data"]["items"].as_array().unwrap().len(), 2);

    let (st, mods) = req_json(
        &app,
        Method::PUT,
        "/api/v1/platform/modules",
        Some(&cookie),
        Some(json!({
            "home_mode": "portal",
            "enable_blog": true,
            "enable_share": true,
            "enable_exam": false,
            "enable_portal": true,
            "enable_tools": true,
            "enable_sites": true
        })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(mods["data"]["home_mode"], "portal");
    assert_eq!(mods["data"]["enable_exam"], false);

    // 4. Shortlink /go/{code} 302 redirect & click counter
    let (st, sl) = req_json(
        &app,
        Method::POST,
        "/api/v1/platform/shortlinks",
        Some(&cookie),
        Some(json!({ "code": "gh", "target_url": "https://github.com", "max_clicks": 2 })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "{sl}");
    let (st, hdrs, _) = req_raw(&app, Method::GET, "/go/gh", None, None, Body::empty()).await;
    assert_eq!(st, StatusCode::FOUND);
    assert_eq!(hdrs.get(header::LOCATION).unwrap(), "https://github.com");

    for (method, name, value) in [
        (Method::HEAD, "user-agent", "Browser"),
        (Method::GET, "sec-purpose", "prefetch;prerender"),
        (Method::GET, "user-agent", "WeChatShare/1"),
        (Method::GET, "user-agent", "QQShare"),
        (Method::GET, "user-agent", "TelegramBot"),
    ] {
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/go/gh")
                    .method(method)
                    .header(name, value)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::NO_CONTENT);
        assert!(!response.headers().contains_key(header::LOCATION));
    }
    let (st,audit)=req_json(&app,Method::POST,"/api/v1/links/admin/check",Some(&cookie),Some(json!({
        "slug":"check","urls":["/go/gh","/uploads/missing.jpg","https://external.example/","/uploads/proctor/img.png","/blog/no-such-post"]
    }))).await;
    assert_eq!(st, StatusCode::OK, "{audit}");
    assert_eq!(
        audit["data"],
        json!(["ok", "image", "external", "invalid", "missing"])
    );
    let visit = || req_raw(&app, Method::GET, "/go/gh", None, None, Body::empty());
    let (a, b) = tokio::join!(visit(), visit());
    assert!(matches!(
        (a.0, b.0),
        (StatusCode::NOT_FOUND, StatusCode::FOUND) | (StatusCode::FOUND, StatusCode::NOT_FOUND)
    ));
    let (st, stats) = req_json(
        &app,
        Method::GET,
        "/api/v1/links/admin/stats?code=gh",
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{stats}");
    assert_eq!(stats["data"]["top"][0], json!(["gh", 2, 1]));
    let previews: i64 = stats["data"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|row| row[1] == "preview")
        .map(|row| row[3].as_i64().unwrap())
        .sum();
    assert_eq!(previews, 5);
    // Simulate a write error. No 302 or partial counter update may escape.
    sqlx::query("UPDATE platform_short_links SET clicks=9223372036854775807,max_clicks=NULL WHERE code='gh'")
        .execute(&pool)
        .await
        .unwrap();
    let (status, headers, _) = visit().await;
    assert!(status.is_server_error());
    assert!(!headers.contains_key(header::LOCATION));

    sqlx::query("DELETE FROM platform_short_links WHERE code='gh'")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM link_stats")
            .fetch_one(&pool)
            .await
            .unwrap(),
        0
    );
    // 5. Encrypted paste with password & burn-after-read
    let (st, p) = req_json(
        &app,
        Method::POST,
        "/api/v1/platform/pastes",
        Some(&cookie),
        Some(json!({
            "title": "Secret",
            "content": "hello encrypted world",
            "password": "s3cr3t",
            "burn_after_read": true
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "{p}");
    let slug = p["data"]["slug"].as_str().unwrap().to_string();

    // GET must not reveal or burn
    let (_, locked) = req_json(
        &app,
        Method::GET,
        &format!("/api/v1/platform/pastes/s/{slug}"),
        None,
        None,
    )
    .await;
    assert_eq!(locked["data"]["locked"], true);
    // Wrong password rejected
    let (st, _) = req_json(
        &app,
        Method::POST,
        &format!("/api/v1/platform/pastes/s/{slug}/unlock"),
        None,
        Some(json!({ "password": "wrong" })),
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);
    // Correct password returns plaintext and burns
    let (st, unlocked) = req_json(
        &app,
        Method::POST,
        &format!("/api/v1/platform/pastes/s/{slug}/unlock"),
        None,
        Some(json!({ "password": "s3cr3t" })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(unlocked["data"]["content"], "hello encrypted world");
    assert_eq!(unlocked["data"]["burned"], true);
    let (st, _) = req_json(
        &app,
        Method::GET,
        &format!("/api/v1/platform/pastes/s/{slug}"),
        None,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);

    // 6. File drop upload + protected download + max_downloads=1
    let bd = "----qc-drop";
    let invalid_tail = multipart_body(
        bd,
        &[
            ("file", Some("reject.txt"), b"temp"),
            ("remark", None, &vec![b'a'; 65537]),
        ],
    );
    let (st, _, _) = req_raw(
        &app,
        Method::POST,
        "/api/v1/platform/drops",
        Some(&cookie),
        Some(&format!("multipart/form-data; boundary={bd}")),
        Body::from(invalid_tail),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert_eq!(std::fs::read_dir(&cfg.drops_dir).unwrap().count(), 0);
    let drop_body = multipart_body(
        bd,
        &[
            ("file", Some("中文 说明.txt"), b"drop-payload"),
            ("password", None, b"1234"),
            ("max_downloads", None, b"1"),
        ],
    );
    let (st, _, raw) = req_raw(
        &app,
        Method::POST,
        "/api/v1/platform/drops",
        Some(&cookie),
        Some(&format!("multipart/form-data; boundary={bd}")),
        Body::from(drop_body),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "{}", String::from_utf8_lossy(&raw));
    let drop_val: Value = serde_json::from_slice(&raw).unwrap();
    let token = drop_val["data"]["token"].as_str().unwrap();

    assert_eq!(drop_val["data"]["filename"], "中文 说明.txt");
    assert_eq!(drop_val["data"]["size_bytes"], "drop-payload".len());
    assert_eq!(drop_val["data"]["sha256"], sha256_hex("drop-payload"));
    let uri = format!("/api/v1/platform/drops/s/{token}/download");
    let download = || {
        req_raw(
            &app,
            Method::POST,
            &uri,
            None,
            Some("application/json"),
            Body::from(json!({ "password": "1234" }).to_string()),
        )
    };

    // A malformed legacy record must not consume the last slot on a header error.
    let set_type = "UPDATE platform_file_drops SET content_type=? WHERE token=?";
    sqlx::query(set_type)
        .bind("bad\nheader")
        .bind(token)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(download().await.0, StatusCode::INTERNAL_SERVER_ERROR);
    sqlx::query(set_type)
        .bind("text/plain")
        .bind(token)
        .execute(&pool)
        .await
        .unwrap();

    let (one, two) = tokio::join!(download(), download());
    let (success, rejected) = if one.0 == StatusCode::OK {
        (one, two)
    } else {
        (two, one)
    };
    assert_eq!(success.0, StatusCode::OK);
    assert_eq!(rejected.0, StatusCode::NOT_FOUND);
    assert_eq!(success.2, b"drop-payload");
    let disp = success.1[header::CONTENT_DISPOSITION].to_str().unwrap();
    let encoded = disp.split_once("filename*=UTF-8''").unwrap().1;
    assert_eq!(
        percent_encoding::percent_decode_str(encoded)
            .decode_utf8()
            .unwrap(),
        "中文 说明.txt"
    );
    let downloads: i32 =
        sqlx::query_scalar("SELECT downloads FROM platform_file_drops WHERE token=?")
            .bind(token)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(downloads, 1);

    cron::verify(&visitor(9), &cookie, &state).await;

    // 7. Redirects CRUD & Traffic summary
    redirects::verify(&visitor(10), &cookie, &cfg.cert_dir, &build, &pool).await;

    let (st, tr) = req_json(
        &app,
        Method::GET,
        "/api/v1/platform/traffic/summary",
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert!(tr["data"]["total_requests"].as_u64().unwrap() > 0);

    account::close(&visitor(1), &cookie, &pool).await;
    let _ = std::fs::remove_dir_all(&base_tmp);
}
