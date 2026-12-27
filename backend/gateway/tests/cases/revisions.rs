use super::req_json;
use axum::http::{Method, StatusCode};
use serde_json::json;
use sqlx::{MySqlPool, QueryBuilder};

pub(super) async fn verify(app: &axum::Router, cookie: &str, pool: &MySqlPool) {
    let auth = Some(cookie);
    let post = sqlx::query(
        "INSERT INTO posts (title, slug, content, status, created_at, updated_at)
         VALUES ('新标题', ?, '新正文', 0, NOW(), NOW())",
    )
    .bind(format!("revisions-{}", rand::random::<u64>()))
    .execute(pool)
    .await
    .unwrap()
    .last_insert_id();
    let path = format!("/api/v1/blog/admin/posts/{post}/revisions");
    for uri in [&path, &format!("{path}/1")] {
        let (status, body) = req_json(app, Method::GET, uri, None, None).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert_eq!(body["code"], 20000);
    }
    let (status, empty) = req_json(app, Method::GET, &path, auth, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(empty["data"], json!([]));

    let snapshot =
        json!({"title": "旧标题", "content": "旧正文".repeat(8192), "tags": [{"id": 7}]});
    let encoded = snapshot.to_string();
    let mut insert =
        QueryBuilder::new("INSERT INTO post_revisions (post_id, title, snapshot, created_at) ");
    insert.push_values(1..=31, |mut row, n| {
        row.push_bind(post)
            .push_bind(format!("标题{n}"))
            .push_bind(if n == 31 { encoded.as_str() } else { "{}" })
            .push("NOW()");
    });
    insert.build().execute(pool).await.unwrap();

    let (status, list) = req_json(app, Method::GET, &path, auth, None).await;
    assert_eq!(status, StatusCode::OK);
    let rows = list["data"].as_array().unwrap();
    assert_eq!(rows.len(), 30);
    assert_eq!(rows[0]["title"], "标题31");
    assert_eq!(rows[29]["title"], "标题2");
    assert!(rows[0].get("snapshot").is_none());
    let id = &rows[0]["id"];
    let (status, detail) = req_json(app, Method::GET, &format!("{path}/{id}"), auth, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(detail["data"], snapshot);

    let other = format!("/api/v1/blog/admin/posts/{}/revisions/{id}", post + 1);
    let (status, err) = req_json(app, Method::GET, &other, auth, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(err["code"], 30001);
    let (status, err) = req_json(app, Method::GET, &format!("{path}/invalid"), auth, None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(err["code"], 10001);

    sqlx::query("DELETE FROM posts WHERE id = ?")
        .bind(post)
        .execute(pool)
        .await
        .unwrap();
}
