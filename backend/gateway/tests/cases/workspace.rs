use super::{req_json, req_raw};
use axum::body::Body;
use axum::http::{header, Method, StatusCode};
use axum::Router;
use chrono::{Duration, NaiveTime, Timelike, Utc};
use serde_json::{json, Value};
use sqlx::MySqlPool;

const TODOS: &str = "/api/v1/ws/todos";
const NOTES: &str = "/api/v1/ws/notes";

async fn success(
    app: &Router,
    cookie: &str,
    method: Method,
    path: &str,
    body: Option<Value>,
) -> Value {
    let expected = if method == Method::POST {
        StatusCode::CREATED
    } else {
        StatusCode::OK
    };
    let (status, mut value) = req_json(app, method, path, Some(cookie), body).await;
    assert_eq!(status, expected, "{path}: {value}");
    assert_eq!(value["code"], 0, "{path}: {value}");
    value["data"].take()
}

pub(super) async fn verify(app: &Router, cookie: &str, pool: &MySqlPool) {
    for (method, path) in [
        (Method::GET, TODOS),
        (Method::POST, TODOS),
        (Method::GET, "/api/v1/ws/todos/1"),
        (Method::PATCH, "/api/v1/ws/todos/1"),
        (Method::PATCH, "/api/v1/ws/todos/1/status"),
        (Method::DELETE, "/api/v1/ws/todos/1"),
        (Method::GET, NOTES),
        (Method::POST, NOTES),
        (Method::GET, "/api/v1/ws/notes/1"),
        (Method::PATCH, "/api/v1/ws/notes/1"),
        (Method::DELETE, "/api/v1/ws/notes/1"),
    ] {
        let (status, body) = req_json(app, method, path, None, None).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{path}");
        assert_eq!(body["code"], 20000);
    }

    for path in [
        "/api/v1/ws/todos?status=3",
        "/api/v1/ws/todos?tz_offset_minutes=-841",
        "/api/v1/ws/todos?page=0",
        "/api/v1/ws/notes?order=unknown",
        "/api/v1/ws/notes?page_size=0",
        "/api/v1/ws/notes?page=9223372036854775807",
        "/api/v1/ws/notes/bad-id",
    ] {
        let (status, body) = req_json(app, Method::GET, path, Some(cookie), None).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{path}");
        assert_eq!(body["code"], 10001);
    }
    for (path, data) in [
        (TODOS, json!({"title":"x", "priority":4})),
        (TODOS, json!({"title":"x", "due_at":"bad"})),
        (TODOS, json!({"title":"字".repeat(256)})),
        (NOTES, json!({"content":"字".repeat(20001)})),
        (NOTES, json!({"content":"x", "tags":vec!["x";21]})),
    ] {
        let (status, body) = req_json(app, Method::POST, path, Some(cookie), Some(data)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(body["code"], 10001);
    }
    let key = format!("check{}", rand::random::<u64>());
    let todo = success(app, cookie, Method::POST, TODOS, Some(json!({
        "title": "  测试待办  ", "description": key, "due_at": "2020-01-01T06:00:00+08:00", "priority": 3,
    }))).await;
    let todo_path = format!("{TODOS}/{}", todo["id"]);
    let status_path = format!("{todo_path}/status");
    assert_eq!(todo["title"], "测试待办");
    assert_eq!(todo["due_at"], "2019-12-31T22:00:00Z");
    assert_eq!(todo["status"], 0);
    assert_eq!(todo["overdue"], true);
    let overdue = format!("{TODOS}?due=overdue&keyword={key}");
    let page = success(app, cookie, Method::GET, &overdue, None).await;
    assert_eq!(page["total"], 1);
    assert_eq!(page["items"][0]["id"], todo["id"]);

    let edited = success(
        app,
        cookie,
        Method::PATCH,
        &todo_path,
        Some(json!({"title":"修改"})),
    )
    .await;
    assert_eq!(edited["priority"], 3);
    assert_eq!(edited["description"], key);
    for status in [1, 2, 0] {
        let updated = success(
            app,
            cookie,
            Method::PATCH,
            &status_path,
            Some(json!({"status":status})),
        )
        .await;
        assert_eq!(updated["status"], status);
        assert_eq!(updated["overdue"], status == 0);
        let page = success(app, cookie, Method::GET, &overdue, None).await;
        assert_eq!(page["total"], i32::from(status == 0));
        let matches = success(
            app,
            cookie,
            Method::GET,
            &format!("{overdue}&status={status}"),
            None,
        )
        .await;
        assert_eq!(matches["total"], 1);
    }
    // 避开当地零点测试，显式指定浏览器时差，验证今日区间包含起点、排除终点。
    let now = Utc::now().naive_utc();
    let minutes = if now.hour() <= 11 { -360 } else { 360 };
    let offset = Duration::minutes(minutes);
    let start = (now - offset).date().and_time(NaiveTime::MIN) + offset;
    let today =
        format!("{TODOS}?keyword={key}&due=today&tz_offset_minutes={minutes}&page_size=101");
    for (date, total) in [(start, 1), (start + Duration::days(1), 0)] {
        success(
            app,
            cookie,
            Method::PATCH,
            &todo_path,
            Some(json!({"due_at":date})),
        )
        .await;
        let page = success(app, cookie, Method::GET, &today, None).await;
        assert_eq!(page["total"], total);
        assert_eq!(page["page_size"], 100);
    }
    success(
        app,
        cookie,
        Method::PATCH,
        &todo_path,
        Some(json!({"description":null,"due_at":null})),
    )
    .await;
    let current = success(app, cookie, Method::GET, &todo_path, None).await;
    assert_eq!(current["title"], "修改");
    assert_eq!(current["priority"], 3);
    assert!(current["due_at"].is_null() && current["description"].is_null());

    let note = success(
        app,
        cookie,
        Method::POST,
        NOTES,
        Some(json!({
            "content":format!("{key} #Rust，#编程#Rust。")
        })),
    )
    .await;
    let note_path = format!("{NOTES}/{}", note["id"]);
    assert_eq!(note["tags"], json!(["Rust", "编程"]));
    let (_, headers, _) = req_raw(
        app,
        Method::GET,
        &note_path,
        Some(cookie),
        None,
        Body::empty(),
    )
    .await;
    assert_eq!(headers[header::CACHE_CONTROL], "private, no-store");
    let another = success(
        app,
        cookie,
        Method::POST,
        NOTES,
        Some(json!({"content": format!("{key} #Rustacean")})),
    )
    .await;
    let second_path = format!("{NOTES}/{}", another["id"]);
    let filtered = success(
        app,
        cookie,
        Method::GET,
        &format!("{NOTES}?tag=Rust&keyword={key}"),
        None,
    )
    .await;
    assert_eq!(filtered["total"], 1);
    assert_eq!(filtered["items"][0]["id"], note["id"]);
    let next = success(
        app,
        cookie,
        Method::GET,
        &format!("{NOTES}?keyword={key}&sort_by=id&order=asc&page=2&page_size=1"),
        None,
    )
    .await;
    assert_eq!(next["total"], 2);
    assert_eq!(next["items"][0]["id"], another["id"]);
    for (patch, expected) in [
        (json!({"tags":[" 首选 ",""]}), json!(["首选"])),
        (json!({"content":"只改正文 #新正文"}), json!(["新正文"])),
        (json!({"tags":[]}), json!([])),
        (json!({"tags":null}), json!(["新正文"])),
    ] {
        let updated = success(app, cookie, Method::PATCH, &note_path, Some(patch)).await;
        assert_eq!(updated["tags"], expected);
    }

    for (path, body) in [
        (&todo_path, json!({})),
        (&todo_path, json!({"status":1})),
        (&todo_path, json!({"title":null})),
        (&status_path, json!({"status":3})),
        (&note_path, json!({})),
        (&note_path, json!({"content":null})),
    ] {
        let (status, body) = req_json(app, Method::PATCH, path, Some(cookie), Some(body)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(body["code"], 10001);
    }
    for (path, code) in [
        (&note_path, 32002),
        (&second_path, 32002),
        (&todo_path, 32001),
    ] {
        assert!(success(app, cookie, Method::DELETE, path, None)
            .await
            .is_null());
        for method in [Method::GET, Method::DELETE] {
            let (status, body) = req_json(app, method, path, Some(cookie), None).await;
            assert_eq!(status, StatusCode::NOT_FOUND);
            assert_eq!(body["code"], code);
        }
    }
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM todos WHERE id=?")
        .bind(todo["id"].as_i64().unwrap())
        .fetch_one(pool)
        .await
        .unwrap();
    assert_eq!(count, 0);
}
