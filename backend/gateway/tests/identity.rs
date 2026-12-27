//! Test with TEST_DATABASE_URL pointing to a schema-initialized disposable MySQL 8 test database.
//! The single pool connection uses TEMPORARY tables, not the account of another test suite.
use axum::{
    body::Body,
    http::{header, Request},
    Router,
};
use chrono::Utc;
use data_encoding::BASE32_NOPAD;
use http_body_util::BodyExt;
use qingci_gateway::{
    build_router,
    config::{normalize_database_url, GatewayConfig},
    identity::verify_password,
    modules::traffic::TrafficTracker,
    webssh::WebSshState,
    AppState,
};
use serde_json::{json, Value};
use sqlx::mysql::MySqlPoolOptions;
use std::sync::Arc;
use totp_rs::{Algorithm, TOTP};
use tower::ServiceExt;

#[test]
fn existing_bcrypt_password() {
    let hash = "$2b$04$rHSar4Yzj8xINh8tCY0j0O4p4pDGPHLo5JvNQ476kNRNaKYRIGcey";
    assert!(verify_password("兼容旧版的账户密码就好", hash));
    assert!(!verify_password("旧密码", hash));
}

async fn call(
    app: &Router,
    name: &str,
    cookie: &str,
    body: Value,
    status: u16,
    expected: i32,
) -> (Value, String) {
    let method = if name == "sessions" || name == "me" {
        "GET"
    } else if name.starts_with("sessions/") {
        "DELETE"
    } else {
        "POST"
    };
    let req = Request::builder()
        .method(method)
        .uri(format!("/api/v1/auth/{name}"))
        .header(header::COOKIE, cookie)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), status, "{name}");
    assert!(res.headers().get_all(header::SET_COOKIE).iter().count() <= 1);
    let cookie = res
        .headers()
        .get(header::SET_COOKIE)
        .map(|v| v.to_str().unwrap().split(';').next().unwrap())
        .unwrap_or_default()
        .to_owned();
    let val: Value =
        serde_json::from_slice(&res.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert_eq!(val["code"], expected, "{name}: {}", val["message"]);
    (val["data"].clone(), cookie)
}

#[tokio::test]
async fn identity_flow() {
    let Ok(raw) = std::env::var("TEST_DATABASE_URL") else {
        return;
    };
    let url = normalize_database_url(&raw);
    assert!(url.ends_with("_test"));
    std::env::set_var("DATABASE_URL", &url);
    std::env::set_var("SETUP_TOKEN", "integration-token");
    std::env::set_var("FERNET_KEY", "MDEyMzQ1Njc4OWFiY2RlZjAxMjM0NTY3ODlhYmNkZWY=");
    std::env::set_var("SECRET_KEY", "integration-only-test-session-key");
    let cfg = GatewayConfig::from_env();
    let db = MySqlPoolOptions::new()
        .max_connections(1)
        .max_lifetime(None)
        .idle_timeout(None)
        .connect(&url)
        .await
        .unwrap();
    for table in [
        "users",
        "sessions",
        "totp_secrets",
        "recovery_codes",
        "pending_2fa_tokens",
        "passkey_credentials",
        "passkey_challenges",
        "login_rate_buckets",
        "login_ip_windows",
        "ops_kv_state",
        "ops_audit_logs",
        "ops_alert_configs",
    ] {
        sqlx::query(&format!(
            "CREATE TEMPORARY TABLE scratch_{table} LIKE {table}"
        ))
        .execute(&db)
        .await
        .unwrap();
        sqlx::query(&format!("ALTER TABLE scratch_{table} RENAME TO {table}"))
            .execute(&db)
            .await
            .unwrap();
    }
    let app = build_router(Arc::new(AppState {
        webssh: Arc::new(WebSshState::new(&cfg.secret_key, vec![], 1, 600)),
        config: cfg,
        db: db.clone(),
        http_client: reqwest::Client::new(),
        traffic: Arc::new(TrafficTracker::new()),
    }));
    let pw = "initial test passphrase";
    let mut setup = json!({"username":"local-test","display_name":"测试管理员","password":pw});
    call(&app, "setup", "", setup.clone(), 403, 20005).await;
    setup["setup_token"] = json!("integration-token");
    let (_, cookie) = call(&app, "setup", "", setup.clone(), 201, 0).await;
    call(&app, "setup", "", setup, 409, 20004).await;
    let password = json!({"password":pw});
    let (_, session) = call(&app, "password/login", "", password.clone(), 200, 0).await;
    let (devices, _) = call(&app, "sessions", &cookie, Value::Null, 200, 0).await;
    assert_eq!(devices["items"].as_array().unwrap().len(), 2);
    let current = devices["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["current"] == true)
        .unwrap()["id"]
        .as_i64()
        .unwrap();
    call(
        &app,
        &format!("sessions/{current}"),
        &cookie,
        Value::Null,
        400,
        20013,
    )
    .await;
    // 临近滑动续期时改密，旧 Cookie 不应被响应中间件写回浏览器。
    sqlx::query("UPDATE sessions SET expires_at=UTC_TIMESTAMP()+INTERVAL 1 HOUR WHERE id=?")
        .bind(current)
        .execute(&db)
        .await
        .unwrap();
    let old_cookie = cookie.clone();
    let (_, cookie) = call(
        &app,
        "password/change",
        &cookie,
        json!({"new_password":pw,"current_password":pw}),
        200,
        0,
    )
    .await;
    assert!(!cookie.is_empty() && cookie != old_cookie);
    call(&app, "me", &old_cookie, Value::Null, 401, 20000).await;
    call(&app, "me", &session, Value::Null, 401, 20000).await;
    let (enroll, _) = call(&app, "totp/setup", &cookie, Value::Null, 200, 0).await;
    let key = BASE32_NOPAD
        .decode(enroll["secret"].as_str().unwrap().as_bytes())
        .unwrap();
    let otp = TOTP::new(Algorithm::SHA1, 6, 1, 30, key).unwrap();
    let (codes, _) = call(
        &app,
        "totp/confirm",
        &cookie,
        json!({"code":otp.generate_current().unwrap()}),
        200,
        0,
    )
    .await;
    assert_eq!(codes["recovery_codes"].as_array().unwrap().len(), 8);
    call(&app, "totp/setup", &cookie, Value::Null, 401, 20002).await;
    call(&app, "totp/disable", &cookie, json!({}), 401, 20002).await;
    // A fixed legacy Fernet value from pre-migration, independent of the Rust encoder.
    let old=b"gAAAAABrLdvnb60dlf_OxyOu1S4soqGWniTQkt3rfzfSxFbS4ETC-qepLC2Ll9c0c4XMHXVC2c-caHuMdCaxbt691XLnF1mVKe941_5QmXdDlS7OjFpTbK_jt7VQHfqOQUKcDgu4MWwU";
    sqlx::query("UPDATE totp_secrets SET secret_encrypted=?")
        .bind(&old[..])
        .execute(&db)
        .await
        .unwrap();
    let key = BASE32_NOPAD
        .decode(b"JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP")
        .unwrap();
    let otp = TOTP::new(Algorithm::SHA1, 6, 1, 30, key).unwrap();
    let (challenge, empty) = call(&app, "password/login", "", password.clone(), 200, 0).await;
    assert!(empty.is_empty());
    let mut second = json!({"pending_token":challenge["pending_token"],"code":otp.generate(Utc::now().timestamp() as u64)});
    call(&app, "totp/verify", "", second.clone(), 200, 0).await;
    call(&app, "totp/verify", "", second.clone(), 401, 20000).await;
    let (challenge, _) = call(&app, "password/login", "", password.clone(), 200, 0).await;
    second["pending_token"] = challenge["pending_token"].clone();
    call(&app, "totp/verify", "", second.clone(), 401, 20002).await;
    second["code"] = codes["recovery_codes"][0].clone();
    let (data, _) = call(&app, "recovery/verify", "", second, 200, 0).await;
    assert_eq!(data["recovery_codes_remaining"], 7);
    call(&app, "totp/disable", &cookie, password, 200, 0).await;
    sqlx::query("INSERT INTO ops_kv_state(`key`,value_json,updated_at) VALUES('auth_ip_policy_v1',?,UTC_TIMESTAMP())")
        .bind(json!({"failure_limit":2,"window_minutes":10,"ban_minutes":1,"requests_per_minute":10,"burst":5}).to_string())
        .execute(&db).await.unwrap();
    sqlx::query("DELETE FROM login_rate_buckets")
        .execute(&db)
        .await
        .unwrap();
    for _ in 0..2 {
        call(
            &app,
            "password/login",
            "",
            json!({"password":"incorrect"}),
            401,
            20007,
        )
        .await;
    }
    call(
        &app,
        "password/login",
        "",
        json!({"password":pw}),
        429,
        20009,
    )
    .await;
    sqlx::query("UPDATE login_rate_buckets SET next_ms=?")
        .bind(Utc::now().timestamp_millis() + 600_000)
        .execute(&db)
        .await
        .unwrap();
    call(
        &app,
        "password/login",
        "",
        json!({"password":pw}),
        429,
        10004,
    )
    .await;
    // 到达绝对上限的会话即使 expires_at 仍在未来也不能访问后台。
    sqlx::query("UPDATE sessions SET created_at=UTC_TIMESTAMP()-INTERVAL 36501 DAY WHERE id=?")
        .bind(current)
        .execute(&db)
        .await
        .unwrap();
    call(&app, "me", &cookie, Value::Null, 401, 20000).await;
}
