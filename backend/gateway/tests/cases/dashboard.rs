use super::{req_json, req_raw};
use axum::body::Body;
use axum::http::{header, Method, StatusCode};
use axum::Router;
use chrono::{Duration, NaiveDateTime, Timelike, Utc};
use serde_json::{json, Value};
use sqlx::{MySqlConnection, MySqlPool, QueryBuilder};

const ENDPOINT: &str = "/api/v1/ws/dashboard";

async fn seed_tasks(db: &mut MySqlConnection, key: &str, start: NaiveDateTime) {
    let end = start + Duration::days(1);
    let yesterday = start - Duration::seconds(1);
    let later = end - Duration::seconds(1);
    let mut q = QueryBuilder::new(
        "INSERT INTO todos (title,due_at,priority,status,created_at,updated_at) ",
    );
    q.push_values(
        [
            ("old", Some(yesterday), 0, 0),
            ("low", Some(start), 0, 0),
            ("first", Some(start), 3, 0),
            ("second", Some(start), 3, 0),
            ("later", Some(later), 2, 0),
            ("last", Some(later), 1, 0),
            ("tomorrow", Some(end), 3, 0),
            ("anytime", None, 0, 0),
            ("done", Some(yesterday), 3, 1),
            ("archived", Some(yesterday), 3, 2),
        ],
        |mut row, (name, due, priority, status)| {
            row.push_bind(format!("{key}-{name}"))
                .push_bind(due)
                .push_bind(priority)
                .push_bind(status)
                .push("UTC_TIMESTAMP()")
                .push("UTC_TIMESTAMP()");
        },
    );
    q.build().execute(&mut *db).await.unwrap();
    sqlx::query(
        "INSERT INTO notes (content,created_at,updated_at) VALUES (?,UTC_TIMESTAMP(),UTC_TIMESTAMP())",
    )
    .bind(key)
    .execute(db)
    .await
    .unwrap();
}

async fn seed_content(db: &mut MySqlConnection, key: &str) {
    let category = sqlx::query("INSERT INTO categories (name,slug) VALUES ('分类',?)")
        .bind(key)
        .execute(&mut *db)
        .await
        .unwrap()
        .last_insert_id();
    let mut post = 0;
    for i in 0..6 {
        let slug = format!("{key}-{i}");
        post = sqlx::query(
            "INSERT INTO posts (title,slug,content,category_id,status,created_at,updated_at)
             VALUES (?,?,'正文不出现在预览',?,0,UTC_TIMESTAMP(),'9998-12-31')",
        )
        .bind(&slug)
        .bind(&slug)
        .bind(category)
        .execute(&mut *db)
        .await
        .unwrap()
        .last_insert_id();
        sqlx::query("INSERT INTO shares (content,created_at) VALUES (?,'9998-12-31')")
            .bind(&slug)
            .execute(&mut *db)
            .await
            .unwrap();
    }
    for name in ["B", "A"] {
        let tag = sqlx::query("INSERT INTO tags (name,slug) VALUES (?,?)")
            .bind(name)
            .bind(format!("{key}-{name}"))
            .execute(&mut *db)
            .await
            .unwrap()
            .last_insert_id();
        sqlx::query("INSERT INTO post_tags (post_id,tag_id) VALUES (?,?)")
            .bind(post)
            .bind(tag)
            .execute(&mut *db)
            .await
            .unwrap();
    }
}

async fn seed_reviews(db: &mut MySqlConnection, key: &str) {
    for i in 0..7 {
        let token = format!("{key}-{i}");
        let exam = sqlx::query(
            "INSERT INTO exams (title,token,mode,status,archived,deleted_at,created_at)
             VALUES (?,?,1,1,0,IF(?,UTC_TIMESTAMP(),NULL),UTC_TIMESTAMP())",
        )
        .bind(&token)
        .bind(&token)
        .bind(i == 6)
        .execute(&mut *db)
        .await
        .unwrap()
        .last_insert_id();
        // 最早的考试有两份待批、最后一个在回收站；已完成的答卷不应计入。
        let statuses: &[i32] = if i == 0 { &[1, 1, 2] } else { &[1] };
        for (n, status) in statuses.iter().enumerate() {
            let participant = sqlx::query(
                "INSERT INTO exam_participants (exam_id,name,student_no,created_at)
                 VALUES (?,'考生',?,UTC_TIMESTAMP())",
            )
            .bind(exam)
            .bind(n.to_string())
            .execute(&mut *db)
            .await
            .unwrap()
            .last_insert_id();
            sqlx::query(
                "INSERT INTO exam_submissions (exam_id,participant_id,started_at,total_score,status)
                 VALUES (?,?,UTC_TIMESTAMP(),0,?)",
            )
            .bind(exam)
            .bind(participant)
            .bind(status)
            .execute(&mut *db)
            .await
            .unwrap();
        }
    }
}

pub(super) async fn verify(app: &Router, cookie: &str, pool: &MySqlPool) {
    let (status, body) = req_json(app, Method::GET, ENDPOINT, None, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["code"], 20000);
    for offset in ["-841", "841", "not-a-number"] {
        let (status, body) = req_json(
            app,
            Method::GET,
            &format!("{ENDPOINT}?tz_offset_minutes={offset}"),
            Some(cookie),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(body["code"], 10001);
    }
    // 取客户端白天，避开 UTC 和本地零点前后的不稳定断言。
    let now = Utc::now().naive_utc();
    let offset = if now.hour() < 12 { -480 } else { 480 };
    let start = now.date().and_hms_opt(0, 0, 0).unwrap() + Duration::minutes(offset);
    let path = format!("{ENDPOINT}?tz_offset_minutes={offset}");
    let key = format!("dash-{:016x}", rand::random::<u64>());
    let mut tx = pool.begin().await.unwrap();
    seed_tasks(&mut tx, &key, start).await;
    seed_content(&mut tx, &key).await;
    seed_reviews(&mut tx, &key).await;
    tx.commit().await.unwrap();

    let (status, headers, bytes) =
        req_raw(app, Method::GET, &path, Some(cookie), None, Body::empty()).await;
    // 断言前清理，仅删除本次插入的记录，答卷、考生与文章标签关联随外键级联删除。
    let mut tx = pool.begin().await.unwrap();
    for (table, field) in [
        ("todos", "title"),
        ("notes", "content"),
        ("shares", "content"),
        ("posts", "slug"),
        ("tags", "slug"),
        ("categories", "slug"),
        ("exams", "token"),
    ] {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "DELETE FROM {table} WHERE {field} LIKE ?"
        )))
        .bind(format!("{key}%"))
        .execute(&mut *tx)
        .await
        .unwrap();
    }
    tx.commit().await.unwrap();

    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers[header::CACHE_CONTROL], "private, no-store");
    let body: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(body["code"], 0);
    let data = &body["data"];
    assert!(data["generated_at"].as_str().unwrap().ends_with('Z'));
    assert_eq!(data["notes_count"], 1);
    assert_eq!(data["drafts_count"], 6);
    assert_eq!(
        data["todos"],
        json!({"pending":8,"due_today":5,"overdue":4})
    );
    let tasks = data["due_tasks"].as_array().unwrap();
    assert_eq!(tasks.len(), 5);
    for (task, name) in tasks.iter().zip(["old", "first", "second", "low", "later"]) {
        assert_eq!(task["title"], format!("{key}-{name}"));
        assert_eq!(task["overdue"], name != "later");
    }
    let posts = data["recent_posts"].as_array().unwrap();
    assert_eq!(posts.len(), 5);
    assert_eq!(posts[0]["title"], format!("{key}-5"));
    assert_eq!(posts[0]["category"]["slug"], key);
    assert_eq!(posts[0]["tags"][0]["name"], "A");
    assert_eq!(posts[0]["tags"][1]["name"], "B");
    assert_eq!(posts[0]["status"], 0);
    assert!(posts[0].get("content").is_none());
    assert_eq!(posts[4]["title"], format!("{key}-1"));
    let shares = data["recent_shares"].as_array().unwrap();
    assert_eq!(shares.len(), 5);
    assert_eq!(shares[0]["content"], format!("{key}-5"));
    assert_eq!(shares[0]["images"], json!([]));
    assert_eq!(data["pending_reviews"], 7);
    let groups = data["review_groups"].as_array().unwrap();
    assert_eq!(groups.len(), 5);
    assert_eq!(groups[0]["title"], format!("{key}-0"));
    assert_eq!(groups[0]["count"], 2);
    assert!(groups[0].get("total").is_none());
    assert_eq!(groups[1]["title"], format!("{key}-5"));

    // 删除后下一次请求应直接反映空状态，不能沿用上次的统计结果。
    let (status, empty) = req_json(app, Method::GET, ENDPOINT, Some(cookie), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(empty["data"]["pending_reviews"], 0);
    assert_eq!(empty["data"]["review_groups"], json!([]));
    assert_eq!(empty["data"]["due_tasks"], json!([]));
    assert_eq!(
        empty["data"]["todos"],
        json!({"pending":0,"due_today":0,"overdue":0})
    );
}
