use super::req_json;
use axum::http::{Method, StatusCode};
use qingci_gateway::{routes::release_scheduled, AppState};
use serde_json::json;
use std::sync::Arc;

const POSTS: &str = "/api/v1/blog/admin/posts";
const TERMS: &str = "/api/v1/blog/admin/categories";

pub(super) async fn verify(app: &axum::Router, cookie: &str, state: &Arc<AppState>) {
    let auth = Some(cookie);
    let call = async |method, path: &str, payload| {
        let (status, body) = req_json(app, method, path, auth, payload).await;
        assert!(status.is_success(), "{path}: {status} {body}");
        body["data"].clone()
    };
    let post = async |path: &str, payload| call(Method::POST, path, Some(payload)).await;
    let get = async |path: &str| call(Method::GET, path, None).await;
    let delete = async |path: &str| call(Method::DELETE, path, None).await;
    let suffix = rand::random::<u32>();
    for reserved in ["search", "ARCHIVE"] {
        let (code, _) = req_json(
            app,
            Method::POST,
            POSTS,
            auth,
            Some(json!({"title":"地址冲突","slug":reserved})),
        )
        .await;
        assert_eq!(code, StatusCode::BAD_REQUEST);
        let auto = post(POSTS, json!({"title":reserved})).await;
        assert!(auto["slug"]
            .as_str()
            .unwrap()
            .starts_with(&format!("{}-post", reserved.to_lowercase())));
        assert_ne!(auto["slug"], reserved.to_lowercase());
        delete(&format!("{POSTS}/{}", auto["id"])).await;
    }
    let title = format!("ID{suffix:010} {}", "Go! ".repeat(15));
    let auto = post(POSTS, json!({"title": title})).await;
    let duplicate = post(POSTS, json!({"title": title})).await;
    assert_eq!(auto["slug"], format!("id{suffix:010}{}", "-go".repeat(12)));
    assert_eq!(
        duplicate["slug"],
        format!("id{suffix:010}{}-2", "-go".repeat(11))
    );
    let (code, body) = req_json(
        app,
        Method::POST,
        POSTS,
        auth,
        Some(json!({"title": "自定义网址冲突", "slug": auto["slug"]})),
    )
    .await;
    assert_eq!(code, StatusCode::CONFLICT);
    assert_eq!(body["code"], 30002);
    let path = format!("{POSTS}/{}", auto["id"]);
    let custom = format!("Keep_{suffix}-{}", "manual".repeat(12));
    let edited = call(Method::PATCH, &path, Some(json!({"slug": custom}))).await;
    assert_eq!(edited["slug"], custom);
    for patch in [
        json!({"title": "新标题"}),
        json!({"title": "再修改", "slug": " "}),
    ] {
        let saved = call(Method::PATCH, &path, Some(patch)).await;
        assert_eq!(saved["slug"], custom);
    }
    let history = "/api/v1/links/admin/history";
    let first = get(history).await;
    assert!(!first["items"]
        .as_array()
        .unwrap()
        .iter()
        .any(|item| item["old"] == auto["slug"]));
    post(&format!("{path}/publish"), json!({"status":1})).await;
    let mid = format!("middle-{suffix}");
    for next in [&mid, auto["slug"].as_str().unwrap()] {
        call(Method::PATCH, &path, Some(json!({"slug":next}))).await;
    }
    let rows = get(history).await;
    for old in [&custom, &mid] {
        assert!(rows["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["old"] == *old
                && item["slug"] == auto["slug"]
                && item["active"] == true));
        let (status, _) = req_json(
            app,
            Method::POST,
            POSTS,
            auth,
            Some(json!({"title":"冲突","slug":old})),
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT);
    }
    let from_alias = get(&format!("/api/v1/blog/posts/{custom}")).await;
    assert_eq!(from_alias["slug"], auto["slug"]);
    assert_eq!(from_alias["views"], 0);
    call(Method::PATCH, &path, Some(json!({"slug":custom}))).await;
    assert_eq!(
        get(&format!("/api/v1/blog/posts/{mid}")).await["slug"],
        custom
    );
    post(&format!("{path}/publish"), json!({"status":0})).await;
    let (status, _) = req_json(
        app,
        Method::GET,
        &format!("/api/v1/blog/posts/{mid}"),
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    delete(&path).await;
    assert!(!get(history).await["items"]
        .as_array()
        .unwrap()
        .iter()
        .any(|item| item["old"] == mid));
    delete(&format!("{POSTS}/{}", duplicate["id"])).await;

    let term = post(TERMS, json!({"name":format!("旅行手记{suffix}")})).await;
    let term_id = term["id"].as_i64().unwrap();
    assert!(term["slug"].as_str().unwrap().starts_with("lv-"));
    let legacy = format!("lü-xing-{suffix}");
    sqlx::query("UPDATE categories SET slug=? WHERE id=?")
        .bind(&legacy)
        .bind(term_id)
        .execute(&state.db)
        .await
        .unwrap();
    let path = format!("{TERMS}/{term_id}");
    let renamed = call(
        Method::PATCH,
        &path,
        Some(json!({"name":format!("旅行散记{suffix}")})),
    )
    .await;
    assert_eq!(renamed["slug"], legacy);
    delete(&path).await;

    let body_word = format!("BodyOnly{suffix}");
    let title = format!("旅行日记{suffix}");
    let draft = post(
        POSTS,
        json!({"title":title,"summary":"摘要","content":body_word}),
    )
    .await;
    let id = draft["id"].as_i64().unwrap();
    let path = format!("{POSTS}/{id}");
    assert!(draft["slug"].as_str().unwrap().starts_with("lv-"));
    let list = get(&format!("{POSTS}?keyword={body_word}")).await;
    assert_eq!(list["total"], 1);
    assert_eq!(list["items"][0]["id"], id);
    sqlx::query("UPDATE posts SET slug=? WHERE id=?")
        .bind(&legacy)
        .bind(id)
        .execute(&state.db)
        .await
        .unwrap();
    let edited = call(
        Method::PATCH,
        &path,
        Some(json!({"content":"修改稿","slug":legacy})),
    )
    .await;
    assert_eq!(edited["content"], "修改稿");
    assert_eq!(edited["slug"], legacy);

    let publish = format!("{path}/publish");
    let future = json!({"status":1,"published_at":"2099-01-01T00:00:00Z","auto_share":true});
    let shares = format!("/api/v1/share/shares?keyword={suffix}");
    post(&publish, future.clone()).await;
    release_scheduled(state).await.unwrap();
    assert_eq!(get(&shares).await["total"], 0);
    let cancelled = post(&publish, json!({"status":0})).await;
    assert!(cancelled["published_at"].is_null());
    let now = post(&publish, json!({"status":1,"auto_share":true})).await;
    assert!(now["published_at"].as_str().unwrap() < "2099");
    assert_eq!(get(&shares).await["total"], 1);
    post(&publish, json!({"status":0})).await;
    let again = post(&publish, json!({"status":1,"auto_share":true})).await;
    assert_eq!(again["published_at"], now["published_at"]);
    let result = get(&shares).await;
    assert_eq!(result["total"], 1);
    delete(&path).await;
    let share = format!("/api/v1/share/admin/shares/{}", result["items"][0]["id"]);
    let mood = format!("Mood{suffix}");
    call(Method::PATCH, &share, Some(json!({"mood":mood}))).await;
    let mood_query = format!("/api/v1/share/shares?keyword={mood}");
    assert_eq!(get(&mood_query).await["total"], 1);
    assert_eq!(get(&format!("{mood_query}&mood=other")).await["total"], 0);
    delete(&share).await;

    // Make the stored job due without sleeping, then race two consumers.
    let timed = post(POSTS, json!({"title": title})).await;
    let id = timed["id"].as_i64().unwrap();
    let path = format!("{POSTS}/{id}");
    post(&format!("{path}/publish"), future).await;
    sqlx::query("UPDATE posts SET published_at='2020-01-01' WHERE id=?")
        .bind(id)
        .execute(&state.db)
        .await
        .unwrap();
    sqlx::query("UPDATE ops_kv_state SET value_json=JSON_SET(value_json,'$.at','2020-01-01T00:00:00') WHERE `key`=?")
        .bind(format!("blog.publish:{id}")).execute(&state.db).await.unwrap();
    // A retried publish after the due time must not consume the pending share.
    post(&format!("{path}/publish"), json!({"status":1})).await;
    tokio::try_join!(release_scheduled(state), release_scheduled(state)).unwrap();
    let result = get(&shares).await;
    assert_eq!(result["total"], 1);
    delete(&format!(
        "/api/v1/share/admin/shares/{}",
        result["items"][0]["id"]
    ))
    .await;
    delete(&path).await;
}
