use super::req_json;
use axum::http::{Method, StatusCode};
use serde_json::json;
use std::path::Path;

const ADMIN: &str = "/api/v1/share/admin/shares";

pub(super) async fn verify(app: &axum::Router, cookie: &str, uploads: &Path) {
    let auth = Some(cookie);
    let text = json!({"content":"未授权"});
    for (method, path) in [
        (Method::POST, ADMIN),
        (Method::PATCH, "/api/v1/share/admin/shares/1"),
        (Method::DELETE, "/api/v1/share/admin/shares/1"),
    ] {
        let (status, body) = req_json(app, method, path, None, Some(text.clone())).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert_eq!(body["code"], 20000);
    }

    for invalid in [
        json!({"content": "  "}),
        json!({"content": "字".repeat(5001)}),
        json!({"content": "正文", "mood": "好".repeat(33)}),
        json!({"images": ["not-a-url"]}),
        json!({"images": vec!["/uploads/photo.webp"; 10]}),
        json!({"images": [false]}),
        json!({"content": null, "images": ["/uploads/photo.webp"]}),
    ] {
        let (status, body) = req_json(app, Method::POST, ADMIN, auth, Some(invalid)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(body["code"], 10001);
    }

    let name = format!("share-{}", rand::random::<u64>());
    let original = uploads.join(format!("{name}.webp"));
    let thumb = uploads.join(format!("{name}_thumb.webp"));
    let protected = uploads.join("proctor/keep.webp");
    tokio::fs::create_dir_all(protected.parent().unwrap())
        .await
        .unwrap();
    for path in [&original, &thumb, &protected] {
        tokio::fs::write(path, b"image").await.unwrap();
    }
    let url = format!("/uploads/{name}.webp");
    let (status, body) = req_json(
        app,
        Method::POST,
        ADMIN,
        auth,
        Some(json!({"mood": " 开心 ", "images": [&url]})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let first_id = &body["data"]["id"];
    let first_path = format!("{ADMIN}/{first_id}");
    let created = &body["data"]["created_at"];
    assert_eq!(body["data"]["mood"], "开心");
    assert_eq!(body["data"]["content"], "");

    for invalid in [json!({}), json!({"images": []}), json!({"images": null})] {
        let (status, body) = req_json(app, Method::PATCH, &first_path, auth, Some(invalid)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(body["code"], 10001);
    }
    let (status, updated) = req_json(
        app,
        Method::PATCH,
        &first_path,
        auth,
        Some(json!({"content":"  编辑后  ", "mood":null})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(updated["data"]["content"], "编辑后");
    assert_eq!(updated["data"]["created_at"], *created);
    assert!(updated["data"]["mood"].is_null());
    assert_eq!(updated["data"]["images"], json!([&url]));
    let (_, read) = req_json(
        app,
        Method::GET,
        &format!("/api/v1/share/shares/{first_id}"),
        None,
        None,
    )
    .await;
    assert_eq!(updated, read);

    // Both editor images and inline references must keep their thumbnails alive.
    let (status, second) = req_json(
        app,
        Method::POST,
        ADMIN,
        auth,
        Some(json!({"content": format!("![]({url}) ![](/uploads/proctor/keep.webp)")})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let (status, body) = req_json(app, Method::DELETE, &first_path, auth, None).await;
    assert_eq!(status, StatusCode::OK);
    assert!(body["data"].is_null());
    assert!(original.exists() && thumb.exists());
    let (status, body) = req_json(app, Method::DELETE, &first_path, auth, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["code"], 31001);
    let second_path = format!("{ADMIN}/{}", second["data"]["id"]);
    let (status, _) = req_json(app, Method::DELETE, &second_path, auth, None).await;
    assert_eq!(status, StatusCode::OK);
    assert!(!original.exists() && !thumb.exists());
    assert!(protected.exists());
}
