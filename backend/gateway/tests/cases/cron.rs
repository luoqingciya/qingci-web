use super::req_json;
use axum::{
    http::{Method, StatusCode},
    Router,
};
use qingci_gateway::AppState;
use serde_json::json;
use std::sync::Arc;

pub(super) async fn verify(app: &Router, cookie: &str, state: &AppState) {
    // Check both the write and read paths for cron logs on MySQL.
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let target = format!("http://{}/ok", listener.local_addr().unwrap());
    let slow_target = format!("http://{}/slow", listener.local_addr().unwrap());
    let entered = Arc::new(tokio::sync::Notify::new());
    let release = Arc::new(tokio::sync::Notify::new());
    let signal = entered.clone();
    let wait = release.clone();
    let server = tokio::spawn(async move {
        let probe = axum::Router::new()
            .route("/ok", axum::routing::get(|| async { "ready" }))
            .route(
                "/slow",
                axum::routing::get(move || {
                    let signal = signal.clone();
                    let wait = wait.clone();
                    async move {
                        signal.notify_one();
                        wait.notified().await;
                        "done"
                    }
                }),
            );
        axum::serve(listener, probe).await.unwrap();
    });
    let (st, job) = req_json(
        app,
        Method::POST,
        "/api/v1/platform/cron",
        Some(cookie),
        Some(json!({ "name": "test probe", "url": target, "enabled": false })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "{job}");
    let job = format!("/api/v1/platform/cron/{}", job["data"]["id"]);
    let (st, ran) = req_json(app, Method::POST, &format!("{job}/run"), Some(cookie), None).await;
    assert_eq!(st, StatusCode::OK, "{ran}");
    assert_eq!(ran["data"]["success"], true, "{ran}");
    let (st, logs) = req_json(app, Method::GET, &format!("{job}/logs"), Some(cookie), None).await;
    assert_eq!(st, StatusCode::OK, "{logs}");
    let entry = &logs["data"][0];
    assert_eq!(entry["trigger"], "manual");
    assert_eq!(entry["success"], true);
    assert_eq!(entry["http_code"], 200);
    assert_eq!(entry["response_snippet"], "ready");
    let (st, _) = req_json(app, Method::DELETE, &job, Some(cookie), None).await;
    assert_eq!(st, StatusCode::OK);

    // An automatic run claims its own job before HTTP. A manual contender must
    // see a conflict while the first request is still in flight.
    let (st, slow) = req_json(
        app,
        Method::POST,
        "/api/v1/platform/cron",
        Some(cookie),
        Some(json!({ "name": "scheduled probe", "url": slow_target, "enabled": true })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "{slow}");
    assert_eq!(slow["data"]["running"], false);
    let path = format!("/api/v1/platform/cron/{}", slow["data"]["id"]);
    let contender = async {
        tokio::time::timeout(std::time::Duration::from_secs(4), entered.notified())
            .await
            .unwrap();
        let (st, jobs) = req_json(app, Method::GET, "/api/v1/ops/jobs", Some(cookie), None).await;
        assert_eq!(st, StatusCode::OK, "{jobs}");
        assert_eq!(jobs["data"]["custom"][0]["running"], true);
        let (st, result) = req_json(
            app,
            Method::POST,
            &format!("{path}/run"),
            Some(cookie),
            None,
        )
        .await;
        assert_eq!(st, StatusCode::CONFLICT, "{result}");
        // Neither editing the target nor deleting its log may race the in-flight request.
        for (method, input) in [
            (
                Method::PUT,
                Some(json!({"name": "changed during execution"})),
            ),
            (Method::DELETE, None),
        ] {
            let (st, result) = req_json(app, method, &path, Some(cookie), input).await;
            assert_eq!(st, StatusCode::CONFLICT, "{result}");
        }
        release.notify_one();
    };
    tokio::join!(
        qingci_gateway::modules::cron::run_due_jobs(state),
        contender
    );
    server.abort();
    let (st, logs) = req_json(
        app,
        Method::GET,
        &format!("{path}/logs"),
        Some(cookie),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{logs}");
    assert_eq!(logs["data"].as_array().unwrap().len(), 1);
    assert_eq!(logs["data"][0]["trigger"], "schedule");
    assert_eq!(logs["data"][0]["response_snippet"], "done");
    let (st, jobs) = req_json(
        app,
        Method::GET,
        "/api/v1/platform/cron",
        Some(cookie),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{jobs}");
    assert_eq!(jobs["data"][0]["running"], false);
    assert_eq!(jobs["data"][0]["last_status"], "ok");
    assert_eq!(jobs["data"][0]["name"], "scheduled probe");
    let (st, changed) = req_json(
        app,
        Method::PUT,
        &path,
        Some(cookie),
        Some(json!({"enabled": false})),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{changed}");
    assert_eq!(changed["data"]["enabled"], false);
    let (st, _) = req_json(app, Method::DELETE, &path, Some(cookie), None).await;
    assert_eq!(st, StatusCode::OK);
}
