use super::{req_json, req_raw};
use axum::{
    body::Body,
    http::{header, Method, Request, StatusCode},
    Router,
};
use serde_json::json;
use sqlx::MySqlPool;
use tower::ServiceExt;

pub(super) async fn verify(app: &Router, cookie: &str, pool: &MySqlPool) {
    let (status, setup) = req_json(app, Method::GET, "/api/v1/auth/setup/status", None, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        setup["data"],
        json!({"initialized":true,"has_passkey":false,"requires_token":false})
    );
    for (method, path) in [
        (Method::GET, "/api/v1/auth/me"),
        (Method::GET, "/api/v1/search/status"),
        (Method::PUT, "/api/v1/home/config"),
    ] {
        let (status, body) = req_json(app, method, path, None, None).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert_eq!(body["code"], 20000);
    }
    // Earlier checks may have renewed the seed. Reset both dates to exercise the hard cap.
    sqlx::query(
        "UPDATE sessions SET created_at = UTC_TIMESTAMP() - INTERVAL 28 DAY,
         expires_at = UTC_TIMESTAMP() + INTERVAL 1 DAY",
    )
    .execute(pool)
    .await
    .unwrap();
    let (status, headers, bytes) = req_raw(
        app,
        Method::GET,
        "/api/v1/auth/me",
        Some(cookie),
        None,
        Body::empty(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers["x-qingci-runtime"], "rust");
    let refresh = headers[header::SET_COOKIE].to_str().unwrap();
    assert!(
        refresh.starts_with(cookie)
            && refresh.contains("HttpOnly")
            && refresh.contains("SameSite=Lax")
    );
    let age: i64 = refresh
        .split("Max-Age=")
        .nth(1)
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .parse()
        .unwrap();
    assert!((172790..=172800).contains(&age));
    let user = serde_json::from_slice::<serde_json::Value>(&bytes).unwrap();
    assert_eq!(user["data"]["username"], "qingci");
    assert_eq!(user["data"]["passkey_count"], 0);
    assert_eq!(user["data"]["password_set"], false);
    assert_eq!(user["data"]["totp_enabled"], false);
    assert_eq!(user["data"]["recovery_codes_remaining"], 0);
    let (_, headers, _) = req_raw(
        app,
        Method::GET,
        "/api/v1/auth/me",
        Some(cookie),
        None,
        Body::empty(),
    )
    .await;
    assert!(!headers.contains_key(header::SET_COOKIE));
    assert_eq!(headers[header::CACHE_CONTROL], "private, no-store");
    for (key, origin) in [
        ("origin", "https://blog.example.org"),
        ("origin", "http://admin.example.org"),
        ("sec-fetch-site", "same-site"),
        ("sec-fetch-site", "cross-site"),
    ] {
        let req = Request::builder()
            .method(Method::POST)
            .uri("/api/v1/auth/logout")
            .header(header::HOST, "admin.example.org")
            .header("x-forwarded-proto", "https")
            .header(header::COOKIE, cookie)
            .header(key, origin)
            .body(Body::empty())
            .unwrap();
        let resp = app.clone().oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::FORBIDDEN);
    }
    let req=Request::builder().method(Method::PUT).uri("/api/v1/home/config")
        .header(header::HOST,"admin.example.org").header("x-forwarded-proto","https")
        .header(header::ORIGIN,"https://admin.example.org").header(header::COOKIE,cookie)
        .header(header::CONTENT_TYPE,"application/json")
        .body(Body::from(json!({"site_name":"测试","about_content":"独立正文","theme":{"accent":"#AABB11"},"hero_images":["/uploads/image.webp"]}).to_string())).unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let (st, body) = req_json(
        app,
        Method::PUT,
        "/api/v1/home/config",
        Some(cookie),
        Some(json!({"theme":{"background_blur":3},"tagline":null,"icp_enabled":true})),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(body["data"]["theme"]["background_blur"], 3);
    assert_eq!(body["data"]["theme"]["accent"], "#aabb11");
    assert_eq!(body["data"]["icp_enabled"], true);
    assert_eq!(body["data"]["hero_images"], json!(["/uploads/image.webp"]));
    assert!(body["data"].get("about_content").is_none());
    let (_, about) = req_json(app, Method::GET, "/api/v1/home/about", None, None).await;
    assert_eq!(about["data"]["about_content"], "独立正文");
    let (st, _) = req_json(
        app,
        Method::GET,
        "/api/v1/search?q=rust&type=post",
        None,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
}

pub(super) async fn close(app: &Router, cookie: &str, pool: &MySqlPool) {
    sqlx::query("UPDATE sessions SET created_at = UTC_TIMESTAMP() - INTERVAL 31 DAY")
        .execute(pool)
        .await
        .unwrap();
    for path in [
        "/api/v1/auth/me",
        "/api/v1/gateway/auth/verify",
        "/api/v1/search/status",
    ] {
        let (status, _, _) =
            req_raw(app, Method::GET, path, Some(cookie), None, Body::empty()).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }
    sqlx::query("UPDATE sessions SET created_at = UTC_TIMESTAMP()")
        .execute(pool)
        .await
        .unwrap();
    for _ in 0..2 {
        let (st, h, _) = req_raw(
            app,
            Method::POST,
            "/api/v1/auth/logout",
            Some(cookie),
            None,
            Body::empty(),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert!(h[header::SET_COOKIE]
            .to_str()
            .unwrap()
            .contains("Max-Age=0"));
    }
    let (st, _) = req_json(app, Method::GET, "/api/v1/auth/me", Some(cookie), None).await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);
}
