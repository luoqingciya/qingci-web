//! Run against an isolated schema. TEMPORARY tables shadow the real schema
//! on one pooled connection for this test's lifetime.
mod common;

use axum::{
    body::Body,
    http::{header, Request},
    Router,
};
use http_body_util::BodyExt;
use qingci_gateway::{auth::sha256_hex, build_router, config::GatewayConfig, AppState};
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
async fn ai_roundtrip() {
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
        "ops_kv_state",
        "ops_audit_logs",
        "ai_providers",
        "ai_routes",
        "ai_keys",
        "ai_usage",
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
    let state = Arc::new(AppState::new(cfg, db.clone()));
    let app = build_router(state.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}/v1", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        let mock = Router::new()
            .route(
                "/v1/models",
                axum::routing::get(async || axum::Json(json!({"data":[{"id":"mock"}]}))),
            )
            .route("/v1/chat/completions", axum::routing::post(mock_completion));
        axum::serve(listener, mock).await.unwrap();
    });
    call(&app, "GET", "ai/admin", Value::Null, 401).await;
    let p=call(&app,"POST","ai/admin/providers",json!({"name":"本地","base_url":base,"api_key":"secret-test","provider_type":"openai_compat","timeout_sec":8,"enabled":true}),200).await;
    let pid = p["id"].as_i64().unwrap();
    call(&app,"POST","ai/admin/providers",json!({"id":pid,"name":"changed","base_url":"https://example.invalid/v1","provider_type":"openai_compat","timeout_sec":8,"enabled":true}),400).await;
    let secret: String = sqlx::query_scalar("SELECT api_key_encrypted FROM ai_providers")
        .fetch_one(&db)
        .await
        .unwrap();
    assert!(!secret.contains("secret-test"));
    let probe = call(
        &app,
        "POST",
        &format!("ai/admin/providers/{pid}/test"),
        json!({}),
        200,
    )
    .await;
    assert_eq!(probe["models"][0], "mock");
    let mut route = json!({"alias":"demo","provider_id":pid,"upstream_model":"mock","system_prompt":"rules","is_default":true,"enabled":true});
    let r = call(&app, "POST", "ai/admin/routes", route.clone(), 200).await;
    route["alias"] = json!("private");
    route["is_default"] = json!(false);
    call(&app, "POST", "ai/admin/routes", route.clone(), 200).await;
    let key = call(
        &app,
        "POST",
        "ai/admin/keys",
        json!({"name":"test","route_ids":[r["id"]],"rate_limit_rpm":6,"enabled":true}),
        200,
    )
    .await;
    let k = key["key"].as_str().unwrap();
    let config = call(&app, "GET", "ai/admin", Value::Null, 200).await;
    assert!(!config.to_string().contains("secret-test") && !config.to_string().contains(k));
    assert_eq!(config["keys"][0]["route_ids"][0], r["id"]);
    invoke(&app, "models", "", None, 401).await;
    let list = invoke(&app, "models", k, None, 200).await;
    assert!(list.contains("demo") && !list.contains("private"));
    let mut q = json!({"messages":[{"role":"user","content":"hi"}]});
    let answer = invoke(&app, "chat/completions", k, Some(q.to_string()), 200).await;
    assert!(answer.contains("世界") && !answer.contains("mock"));
    q["stream"] = json!(true);
    q["stream_options"] = json!({"include_usage":true});
    let stream = invoke(&app, "chat/completions", k, Some(q.to_string()), 200).await;
    assert!(
        stream.contains("世界") && stream.contains("[DONE]") && stream.contains("total_tokens")
    );
    assert_eq!(
        invoke(&app, "ask/demo", k, Some("hi".into()), 200).await,
        "世界"
    );
    q["model"] = json!("private");
    invoke(&app, "chat/completions", k, Some(q.to_string()), 403).await;
    invoke(&app, "ask", k, Some("upstream-error".into()), 429).await;
    q["model"] = json!("demo");
    q["messages"][0]["content"] =
        json!([{"type":"image_url","image_url":{"url":"https://example.invalid/never"}}]);
    invoke(&app, "chat/completions", k, Some(q.to_string()), 400).await;
    let limit = invoke(&app, "ask", k, Some("hi".into()), 429).await;
    assert!(limit.contains("rate_limit_exceeded"));
    call(
        &app,
        "POST",
        "ai/admin/settings",
        json!({"name":"test","assistant":true}),
        200,
    )
    .await;
    let summary = call(&app, "POST", "ws/ai/summarize", json!({"text":"note"}), 200).await;
    assert_eq!(summary["result"], "世界");
    let temp = call(&app, "POST", "ai/admin/sessions", json!({}), 200).await;
    let token = temp["key"].as_str().unwrap();
    let from_elsewhere = Request::builder()
        .uri("/api/v1/ai/models")
        .header("Authorization", format!("Bearer {token}"))
        .extension(axum::extract::ConnectInfo(std::net::SocketAddr::from((
            [192, 0, 2, 7],
            1234,
        ))))
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        app.clone().oneshot(from_elsewhere).await.unwrap().status(),
        401
    );
    assert!(invoke(&app, "models", token, None, 200)
        .await
        .contains("private"));
    call(&app, "DELETE", "ai/admin/sessions/all", Value::Null, 200).await;
    invoke(&app, "models", token, None, 401).await;
    let logs = call(&app, "GET", "ai/admin/logs", Value::Null, 200).await;
    assert!(logs.as_array().unwrap().len() >= 7 && !logs.to_string().contains("upstream-error"));
    call(&app, "DELETE", "ai/admin/logs", Value::Null, 200).await;
    call(
        &app,
        "DELETE",
        &format!("ai/admin/keys/{}", key["id"]),
        Value::Null,
        200,
    )
    .await;
    invoke(&app, "models", k, None, 401).await;
    let temp = call(&app, "POST", "ai/admin/sessions", json!({}), 200).await;
    sqlx::query("DELETE FROM sessions")
        .execute(&db)
        .await
        .unwrap();
    invoke(&app, "models", temp["key"].as_str().unwrap(), None, 401).await;
    server.abort();
}
async fn invoke(
    app: &Router,
    url: &str,
    token: &str,
    body: Option<String>,
    expected: u16,
) -> String {
    let req = Request::builder()
        .method(if body.is_some() { "POST" } else { "GET" })
        .uri(format!("/api/v1/ai/{url}"))
        .header("x-api-key", token)
        .body(Body::from(body.unwrap_or_default()))
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    let status = res.status();
    let raw =
        String::from_utf8(res.into_body().collect().await.unwrap().to_bytes().to_vec()).unwrap();
    assert_eq!(status, expected, "{url} {raw}");
    raw
}
async fn mock_completion(
    h: axum::http::HeaderMap,
    axum::Json(v): axum::Json<Value>,
) -> axum::response::Response {
    use axum::response::IntoResponse;
    assert_eq!(h["authorization"], "Bearer secret-test");
    assert_eq!(v["model"], "mock");
    assert!(v["messages"][0]["content"]
        .as_str()
        .unwrap()
        .starts_with("rules"));
    if v.to_string().contains("upstream-error") {
        return (
            axum::http::StatusCode::TOO_MANY_REQUESTS,
            "private upstream error",
        )
            .into_response();
    }
    if v["stream"] == true {
        return ("data: {\"choices\":[{\"delta\":{\"content\":\"世界\"}}]}\r\n\r\ndata: {\"choices\":[],\"usage\":{\"prompt_tokens\":3,\"completion_tokens\":5}}\n\ndata: [DONE]\n\n").into_response();
    }
    axum::Json(json!({"choices":[{"message":{"content":"世界"}}],"usage":{"prompt_tokens":2,"completion_tokens":3}})).into_response()
}
