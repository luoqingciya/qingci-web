mod common;

#[path = "cases/account.rs"]
mod account;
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
#[path = "cases/workspace.rs"]
mod workspace;
use std::io::{Cursor, Write};
use std::os::unix::fs::PermissionsExt;
use std::sync::Arc;

use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use chrono::{Duration, Utc};
use http_body_util::BodyExt;
use qingci_gateway::auth::sha256_hex;
use qingci_gateway::config::GatewayConfig;
use qingci_gateway::modules::traffic::TrafficTracker;
use qingci_gateway::webssh::WebSshState;
use qingci_gateway::{build_router, AppState};
use serde_json::{json, Value};
use sqlx::mysql::MySqlPoolOptions;
use sqlx::MySqlPool;
use tower::ServiceExt;
use zip::write::SimpleFileOptions;

fn make_zip(entries: &[(&str, &str)]) -> Vec<u8> {
    let mut buf = Cursor::new(Vec::new());
    {
        let mut writer = zip::ZipWriter::new(&mut buf);
        let opts =
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        for (name, content) in entries {
            writer.start_file(*name, opts).expect("start zip file");
            writer.write_all(content.as_bytes()).expect("write zip");
        }
        writer.finish().expect("finish zip");
    }
    buf.into_inner()
}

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
    let webssh = Arc::new(WebSshState::new(
        &cfg.secret_key,
        cfg.cors_origins.clone(),
        cfg.webssh_max_sessions,
        cfg.webssh_idle_timeout_secs,
    ));
    let make_state = |cmd: &str| {
        let mut config = cfg.clone();
        config.cert_reload_cmd = cmd.into();
        Arc::new(AppState {
            config,
            db: pool.clone(),
            webssh: webssh.clone(),
            http_client: reqwest::Client::new(),
            traffic: Arc::new(TrafficTracker::new()),
        })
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

    // 2. Static sites CRUD + ZIP deploy + Zip-Slip rejection + subpath serving
    let (st, val) = req_json(
        &app,
        Method::POST,
        "/api/v1/platform/sites",
        Some(&cookie),
        Some(json!({ "name": "Demo Docs", "slug": "demo-docs", "spa_fallback": true })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "{val}");
    let site_id = val["data"]["id"].as_i64().unwrap();

    // Zip-Slip must be rejected
    let evil_zip = make_zip(&[("../evil.txt", "pwn")]);
    let b = "----qc-evil";
    let body = multipart_body(b, &[("file", Some("evil.zip"), &evil_zip)]);
    let (st, _, _) = req_raw(
        &app,
        Method::POST,
        &format!("/api/v1/platform/sites/{site_id}/deploy"),
        Some(&cookie),
        Some(&format!("multipart/form-data; boundary={b}")),
        Body::from(body),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);

    // Valid dist/ ZIP deploys with strip_root=true
    let good_zip = make_zip(&[
        ("dist/index.html", "<h1>Hello Static</h1>"),
        ("dist/assets/app.js", "console.log('ok')"),
    ]);
    let b2 = "----qc-good";
    let body2 = multipart_body(
        b2,
        &[
            ("file", Some("site.zip"), &good_zip),
            ("strip_root", None, b"true"),
        ],
    );
    let (st, _, bytes) = req_raw(
        &app,
        Method::POST,
        &format!("/api/v1/platform/sites/{site_id}/deploy"),
        Some(&cookie),
        Some(&format!("multipart/form-data; boundary={b2}")),
        Body::from(body2),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{}", String::from_utf8_lossy(&bytes));

    let (st, _, html) = req_raw(
        &app,
        Method::GET,
        "/s/demo-docs/",
        None,
        None,
        Body::empty(),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert!(String::from_utf8_lossy(&html).contains("Hello Static"));

    // SPA fallback on unknown nested route
    let (st, _, html) = req_raw(
        &app,
        Method::GET,
        "/s/demo-docs/guide/intro",
        None,
        None,
        Body::empty(),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert!(String::from_utf8_lossy(&html).contains("Hello Static"));

    // Merge retains untouched assets. Repeated replacements only keep five snapshots.
    let releases = format!("/api/v1/platform/sites/{site_id}/releases");
    for i in 1..=7 {
        let text = format!("release {i}");
        let archive = make_zip(&[("index.html", text.as_str())]);
        let mode = if i == 1 { "merge" } else { "replace" };
        let body = multipart_body(
            b2,
            &[
                ("file", Some("bundle.zip"), &archive),
                ("mode", None, mode.as_bytes()),
            ],
        );
        let (status, _, result) = req_raw(
            &app,
            Method::POST,
            &format!("/api/v1/platform/sites/{site_id}/deploy"),
            Some(&cookie),
            Some(&format!("multipart/form-data; boundary={b2}")),
            Body::from(body),
        )
        .await;
        assert_eq!(
            status,
            StatusCode::OK,
            "{}",
            String::from_utf8_lossy(&result)
        );
        let val: Value = serde_json::from_slice(&result).unwrap();
        assert_eq!(
            val["data"]["site"]["file_count"],
            if i == 1 { 2 } else { 1 }
        );
    }
    let (status, versions) = req_json(&app, Method::GET, &releases, Some(&cookie), None).await;
    assert_eq!(status, StatusCode::OK);
    let versions = versions["data"]["items"].as_array().unwrap();
    assert_eq!(versions.len(), 5);
    let restore = format!("{releases}/{}/restore", versions[0]["version"]);
    let (status, _) = req_json(&app, Method::POST, &restore, None, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _) = req_json(&app, Method::POST, &restore, Some(&cookie), None).await;
    assert_eq!(status, StatusCode::OK);
    let (_, _, html) = req_raw(
        &app,
        Method::GET,
        "/s/demo-docs/",
        None,
        None,
        Body::empty(),
    )
    .await;
    assert_eq!(html, b"release 6");
    let (_, versions) = req_json(&app, Method::GET, &releases, Some(&cookie), None).await;
    let undo = format!(
        "{releases}/{}/restore",
        versions["data"]["items"][0]["version"]
    );
    let (status, _) = req_json(&app, Method::POST, &undo, Some(&cookie), None).await;
    assert_eq!(status, StatusCode::OK);
    let (_, _, html) = req_raw(
        &app,
        Method::GET,
        "/s/demo-docs/",
        None,
        None,
        Body::empty(),
    )
    .await;
    assert_eq!(html, b"release 7");

    // A tar.gz requires a second pass after detecting the common dist/ directory.
    let mut tar = tar::Builder::new(flate2::write::GzEncoder::new(
        Vec::new(),
        flate2::Compression::fast(),
    ));
    let mut file = tar::Header::new_gnu();
    file.set_size(5);
    file.set_mode(0o644);
    file.set_cksum();
    tar.append_data(&mut file, "dist/index.html", &b"hello"[..])
        .unwrap();
    let tgz = tar.into_inner().unwrap().finish().unwrap();
    let body = multipart_body(b2, &[("file", Some("dist.tar.gz"), &tgz)]);
    let (status, _, result) = req_raw(
        &app,
        Method::POST,
        &format!("/api/v1/platform/sites/{site_id}/deploy"),
        Some(&cookie),
        Some(&format!("multipart/form-data; boundary={b2}")),
        Body::from(body),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&result)
    );
    let site = cfg.sites_dir.join("demo-docs");
    assert_eq!(std::fs::read(site.join("index.html")).unwrap(), b"hello");

    // The path may follow the file. The public response should arrive in multiple frames.
    let payload = vec![0x42; 256 * 1024];
    let body = multipart_body(
        b2,
        &[
            ("file", Some("large.bin"), &payload),
            ("path", None, b"assets"),
        ],
    );
    let (status, _, result) = req_raw(
        &app,
        Method::POST,
        &format!("/api/v1/platform/sites/{site_id}/files"),
        Some(&cookie),
        Some(&format!("multipart/form-data; boundary={b2}")),
        Body::from(body),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&result)
    );
    let meta = std::fs::metadata(site.join("assets/large.bin")).unwrap();
    assert_ne!(meta.permissions().mode() & 0o004, 0);
    let request = Request::get("/s/demo-docs/assets/large.bin")
        .body(Body::empty())
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.headers()[header::CONTENT_LENGTH],
        payload.len().to_string()
    );
    assert_eq!(
        response.headers()[header::CONTENT_TYPE],
        "application/octet-stream"
    );
    assert_eq!(
        response.headers()[header::CACHE_CONTROL],
        "public, max-age=31536000, immutable"
    );
    let mut body = response.into_body();
    let first = body.frame().await.unwrap().unwrap().into_data().unwrap();
    assert!(first.len() < payload.len());
    assert_eq!(first, &payload[..first.len()]);
    assert_eq!(
        body.collect().await.unwrap().to_bytes(),
        &payload[first.len()..]
    );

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

    // Check both the write and read paths for cron logs on MySQL.
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let target = format!("http://{}/ok", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        let probe = axum::Router::new().route("/ok", axum::routing::get(|| async { "ready" }));
        axum::serve(listener, probe).await.unwrap();
    });
    let (st, job) = req_json(
        &app,
        Method::POST,
        "/api/v1/platform/cron",
        Some(&cookie),
        Some(json!({ "name": "test probe", "url": target, "enabled": false })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "{job}");
    let job = format!("/api/v1/platform/cron/{}", job["data"]["id"]);
    let (st, ran) = req_json(
        &app,
        Method::POST,
        &format!("{job}/run"),
        Some(&cookie),
        None,
    )
    .await;
    server.abort();
    assert_eq!(st, StatusCode::OK, "{ran}");
    assert_eq!(ran["data"]["success"], true, "{ran}");
    let (st, logs) = req_json(
        &app,
        Method::GET,
        &format!("{job}/logs"),
        Some(&cookie),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{logs}");
    let entry = &logs["data"][0];
    assert_eq!(entry["trigger"], "manual");
    assert_eq!(entry["success"], true);
    assert_eq!(entry["http_code"], 200);
    assert_eq!(entry["response_snippet"], "ready");
    let (st, _) = req_json(&app, Method::DELETE, &job, Some(&cookie), None).await;
    assert_eq!(st, StatusCode::OK);

    // 7. Redirects CRUD & Traffic summary
    redirects::verify(&app, &cookie, &cfg.cert_dir, &build, &pool).await;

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

    account::close(&app, &cookie, &pool).await;
    let _ = std::fs::remove_dir_all(&base_tmp);
}
