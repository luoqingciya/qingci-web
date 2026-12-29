//! Run against an isolated schema. TEMPORARY tables shadow the real schema
//! on one pooled connection for this test's lifetime.
mod common;

use axum::{
    body::Body,
    http::{header, Request},
    Router,
};
use http_body_util::BodyExt;
use qingci_gateway::{
    auth::sha256_hex, build_router, config::GatewayConfig, modules::traffic::TrafficTracker,
    webssh::WebSshState, AppState,
};
use serde_json::{json, Value};
use sqlx::mysql::MySqlPoolOptions;
use std::sync::Arc;
use tower::ServiceExt;
async fn call(app: &Router, method: &str, url: &str, body: Value, expected: u16) -> Value {
    let mut req = Request::builder()
        .method(method)
        .uri(format!("/api/v1/{url}"))
        .header(header::CONTENT_TYPE, "application/json");
    if expected != 401 {
        req = req.header(header::COOKIE, "qingci_session=ops-test")
    }
    let res = app
        .clone()
        .oneshot(req.body(Body::from(body.to_string())).unwrap())
        .await
        .unwrap();
    let status = res.status();
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    let value: Value = serde_json::from_slice(&bytes).expect("JSON response");
    assert_eq!(status, expected, "{method} {url} {}", value["message"]);
    value["data"].clone()
}
#[tokio::test]
async fn ops_roundtrip() {
    let Some(url) = common::database_url() else {
        return;
    };
    let root = tempfile::tempdir().unwrap();
    std::env::set_var("DATABASE_URL", &url);
    std::env::set_var("FERNET_KEY", "MDEyMzQ1Njc4OWFiY2RlZjAxMjM0NTY3ODlhYmNkZWY=");
    std::env::set_var("SECRET_KEY", "integration-only-test-session-key");
    std::env::set_var("LOG_DIR", root.path());
    let manifest = root.path().join("status.json");
    std::env::set_var("QINGCI_OPS_STATUS_FILE", &manifest);
    let mut cfg = GatewayConfig::from_env();
    cfg.cert_dir = root.path().into();
    cfg.cert_reload_cmd.clear();
    let db = MySqlPoolOptions::new()
        .max_connections(1)
        .max_lifetime(None)
        .idle_timeout(None)
        .connect(&url)
        .await
        .unwrap();
    for t in [
        "users",
        "sessions",
        "ops_proxy_rules",
        "platform_portal_items",
        "webdav_configs",
        "platform_cron_jobs",
        "ops_alert_history",
        "ops_alert_configs",
        "ops_audit_logs",
        "ops_kv_state",
        "login_ip_windows",
        "login_rate_buckets",
        "ssl_acme_accounts",
        "ssl_dns_accounts",
        "ssl_certificates",
    ] {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "CREATE TEMPORARY TABLE ops_test_{t} LIKE {t}"
        )))
        .execute(&db)
        .await
        .unwrap();
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "ALTER TABLE ops_test_{t} RENAME TO {t}"
        )))
        .execute(&db)
        .await
        .unwrap();
    }
    sqlx::query("INSERT INTO users(id,username,display_name,created_at) VALUES(1,'ops','ops',UTC_TIMESTAMP())").execute(&db).await.unwrap();
    sqlx::query("INSERT INTO sessions(user_id,token_hash,expires_at,created_at) VALUES(1,?,UTC_TIMESTAMP()+INTERVAL 1 DAY,UTC_TIMESTAMP())").bind(sha256_hex("ops-test")).execute(&db).await.unwrap();
    let state = Arc::new(AppState {
        webssh: Arc::new(WebSshState::new(&cfg.secret_key, vec![], 1, 600)),
        config: cfg,
        db: db.clone(),
        http_client: reqwest::Client::new(),
        traffic: Arc::new(TrafficTracker::new()),
    });
    let app = build_router(state.clone());
    for route in [
        "ops/logs",
        "ssl/overview",
        "system/status",
        "ops/runtime-settings",
        "ops/login-protection",
        "ops/request-protection",
        "ops/deployment",
        "ops/jobs",
    ] {
        call(&app, "GET", route, Value::Null, 401).await;
    }
    call(&app, "POST", "ops/deployment/check", Value::Null, 401).await;
    call(&app, "POST", "ops/jobs/checks/run", Value::Null, 401).await;
    let blank = call(&app, "GET", "ops/deployment", Value::Null, 200).await;
    assert!(blank["previous"].is_null());
    assert_eq!(blank["snapshots"], json!([]));
    std::fs::write(&manifest,json!({"current":blank["current"],"previous":"v0.0.1","status":"success",
        "snapshots":[{"id":"demo","version":"v0.0.1","kind":"upgrade","size_bytes":900,"created_at":"2026-01-01T00:00:00Z","integrity":"verified","key":"hidden"}]}).to_string()).unwrap();
    let deployment = call(&app, "GET", "ops/deployment", Value::Null, 200).await;
    assert_eq!(deployment["previous"], "v0.0.1");
    assert!(!deployment.to_string().contains("hidden"));
    call(&app, "POST", "ops/jobs/unknown/run", Value::Null, 404).await;
    let cfg = call(
        &app,
        "PUT",
        "ops/runtime-settings",
        json!({"ai_api_key":"demo-key","upload_max_size_mb":21}),
        200,
    )
    .await;
    assert!(!cfg.to_string().contains("demo-key"));
    assert_eq!(cfg["has_ai_api_key"], true);
    assert_eq!(
        qingci_gateway::operations::runtime(&state).await.unwrap()["ai_api_key"],
        "demo-key"
    );
    let a = call(
        &app,
        "PUT",
        "ops/alerts/config",
        json!({"webhook_url":"https://example.test/secret","enabled":false}),
        200,
    )
    .await;
    assert_eq!(a["enabled"], false);
    call(&app, "POST", "ops/jobs/checks/run", Value::Null, 200).await;
    let jobs = call(&app, "GET", "ops/jobs", Value::Null, 200).await;
    assert_eq!(jobs["jobs"][0]["history"][0]["trigger"], "manual");
    assert_eq!(jobs["jobs"][0]["history"][0]["success"], true);
    assert!(!jobs.to_string().contains("secret"));
    assert_eq!(a["has_webhook_url"], true);
    assert!(!a.to_string().contains("example.test"));
    call(&app, "GET", "ops/alerts/history", Value::Null, 200).await;
    let protection = "ops/request-protection";
    let release = "ops/request-protection/release";
    call(&app, "PUT", protection, json!({}), 401).await;
    call(&app, "POST", release, json!({"ip":"127.0.0.1"}), 401).await;
    let defaults = call(&app, "GET", protection, Value::Null, 200).await;
    let mut policy = defaults["rules"].clone();
    policy["content_burst"] = json!(0);
    call(&app, "PUT", protection, policy.clone(), 400).await;
    policy["content_burst"] = json!(5);
    policy["content_per_minute"] = json!(10);
    policy["strike_limit"] = json!(3);
    call(&app, "PUT", protection, policy.clone(), 200).await;
    let restored = Arc::new(AppState {
        webssh: state.webssh.clone(),
        config: GatewayConfig::from_env(),
        db: db.clone(),
        http_client: state.http_client.clone(),
        traffic: Arc::new(TrafficTracker::new()),
    });
    qingci_gateway::operations::load_protection(&restored).await;
    let restarted = build_router(restored);
    assert_eq!(
        call(&restarted, "GET", protection, Value::Null, 200).await["rules"],
        policy
    );
    for i in 0..8 {
        let request = Request::builder()
            .method("POST")
            .uri(format!("/api/v1/blog/posts/article-{i}?page={i}"))
            .header("x-real-ip", format!("192.0.2.{i}"))
            .body(Body::empty())
            .unwrap();
        let response = app.clone().oneshot(request).await.unwrap();
        assert_eq!(response.status(), if i < 5 { 405 } else { 429 });
        if i == 7 {
            assert_eq!(response.headers()[header::RETRY_AFTER], "300");
        }
    }
    let report = call(&app, "GET", protection, Value::Null, 200).await;
    assert_eq!(report["bans"][0]["ip"], "127.0.0.1");
    assert_eq!(report["throttled"], 3);
    assert_eq!(report["bans"][0]["reason"], "公开内容请求持续超限");
    call(&app, "POST", release, json!({"ip":"127.0.0.1"}), 200).await;
    assert_eq!(
        call(&app, "GET", protection, Value::Null, 200).await["total"],
        0
    );
    call(&app, "PUT", protection, defaults["rules"].clone(), 200).await;
    let p = json!({"requests_per_minute":80,"burst":8,"failure_limit":4,"window_minutes":11,"ban_minutes":10});
    call(&app, "PUT", "ops/login-protection", p.clone(), 200).await;
    call(
        &app,
        "POST",
        "ops/ip-ban",
        json!({"ip":"192.0.2.0/24","reason":"demo"}),
        200,
    )
    .await;
    let bans = call(&app, "GET", "ops/login-protection", Value::Null, 200).await;
    assert_eq!(bans["rules"], p);
    assert_eq!(bans["bans"][0]["reason"], "demo");
    call(
        &app,
        "POST",
        "ops/ip-unban",
        json!({"ip":"192.0.2.0/24","kind":"manual"}),
        200,
    )
    .await;
    assert_eq!(
        std::fs::read_to_string(root.path().join(".ip-blacklist.txt")).unwrap(),
        ""
    );
    std::fs::write(
        root.path().join("gateway.log"),
        "INFO ok\nWARN token=secret\n",
    )
    .unwrap();
    let logs = call(
        &app,
        "GET",
        "ops/logs?source=gateway&level=warning",
        Value::Null,
        200,
    )
    .await;
    assert_eq!(logs["lines"], json!(["WARN token=[hidden]"]));
    let proxy = call(
        &app,
        "POST",
        "ssl/proxy-rules",
        json!({"name":"demo","domain":"demo.test","upstream_url":"http://127.0.0.1:8081"}),
        201,
    )
    .await;
    assert_eq!(
        std::fs::read_to_string(root.path().join(".proxy-rules.tsv")).unwrap(),
        "demo.test|http://127.0.0.1:8081|1|50|0\n"
    );
    call(
        &app,
        "DELETE",
        &format!("ssl/proxy-rules/{}", proxy["id"]),
        Value::Null,
        200,
    )
    .await;
    call(
        &app,
        "PUT",
        "ssl/runtime-config",
        json!({"site_domain":"demo.test","force_https":true}),
        400,
    )
    .await;
    call(
        &app,
        "PUT",
        "ssl/runtime-config",
        json!({"site_domain":"demo.test","enable_hsts":true}),
        200,
    )
    .await;
    let dns = call(
        &app,
        "POST",
        "ssl/dns-accounts",
        json!({"name":"test","provider":"cloudflare","credentials":{"api_token":"never-expose"}}),
        200,
    )
    .await;
    assert!(!dns.to_string().contains("never-expose"));
    let ca = call(
        &app,
        "POST",
        "ssl/acme-accounts",
        json!({"name":"test","ca_provider":"letsencrypt_staging"}),
        200,
    )
    .await;
    assert_eq!(ca["has_account_key"], true);
    let cert=call(&app,"POST","ssl/certificates",json!({"name":"test","dns_account_id":dns["id"],"acme_account_id":ca["id"],"domains":["example.test","*.example.test"]}),200).await;
    assert_eq!(cert["domains"].as_array().unwrap().len(), 2);
    call(&app, "GET", "ssl/overview", Value::Null, 200).await;
    let status = call(&app, "GET", "system/status", Value::Null, 200).await;
    // SHOW GLOBAL STATUS must still provide live counters without Performance Schema.
    let db_status = &status["database"];
    assert!(db_status["threads_connected"].as_u64().unwrap() > 0);
    assert!(db_status["questions"].as_u64().unwrap() > 0);
    assert!(db_status["slow_query_threshold_seconds"].is_number());
    call(&app, "GET", "system/history", Value::Null, 200).await;
    call(&app, "GET", "ops/audit?module=ssl", Value::Null, 200).await;
    let pem = std::process::Command::new("openssl")
        .current_dir(root.path())
        .args([
            "req",
            "-x509",
            "-newkey",
            "ec",
            "-pkeyopt",
            "ec_paramgen_curve:prime256v1",
            "-nodes",
            "-days",
            "2",
            "-subj",
            "/CN=manual.test",
            "-addext",
            "subjectAltName=DNS:manual.test,DNS:*.manual.test",
            "-keyout",
            "private",
            "-out",
            "leaf",
        ])
        .output()
        .unwrap();
    assert!(pem.status.success());
    let chain = std::fs::read_to_string(root.path().join("leaf")).unwrap();
    let key = std::fs::read_to_string(root.path().join("private")).unwrap();
    let row = call(
        &app,
        "POST",
        "ssl/certificates/upload",
        json!({"name":"manual","fullchain_pem":chain,"privkey_pem":key}),
        200,
    )
    .await;
    assert_eq!(row["domains"], json!(["manual.test", "*.manual.test"]));
    assert_eq!(row["has_certificate"], true);
    assert!(!row.to_string().contains("PRIVATE KEY"));
    assert_eq!(
        std::fs::read_to_string(root.path().join("manual.test/privkey.pem")).unwrap(),
        key
    );
    assert_eq!(
        qingci_gateway::operations::refresh_certs(&state)
            .await
            .unwrap(),
        1
    );

    // A failed reload must restore both the generated files and MySQL state.
    let mut config = state.config.clone();
    config.cert_reload_cmd = "/bin/false".into();
    let rollback = build_router(Arc::new(AppState {
        webssh: state.webssh.clone(),
        config,
        db: db.clone(),
        http_client: state.http_client.clone(),
        traffic: state.traffic.clone(),
    }));
    call(
        &rollback,
        "POST",
        "ops/ip-ban",
        json!({"ip":"192.0.2.22","reason":"rollback"}),
        500,
    )
    .await;
    assert_eq!(
        std::fs::read_to_string(root.path().join(".ip-blacklist.txt")).unwrap(),
        ""
    );
    let persisted = call(&app, "GET", "ops/login-protection", Value::Null, 200).await;
    assert_eq!(persisted["bans"], json!([]));
}
