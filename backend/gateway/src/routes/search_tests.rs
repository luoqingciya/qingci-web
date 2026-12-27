use super::*;
use axum::{
    extract::Path,
    http::{HeaderMap, Uri},
    response::{IntoResponse, Redirect},
    routing::{get, post},
    Router,
};
use sqlx::mysql::MySqlPoolOptions;
use tokio::net::TcpListener;

fn params(query: &str) -> Result<SearchQuery, ApiError> {
    let uri: Uri = format!("/api/v1/search?{query}").parse().unwrap();
    let Query(mut value) = Query::<SearchQuery>::try_from_uri(&uri)
        .map_err(|_| ApiError::param_invalid("bad query"))?;
    value.validate()?;
    Ok(value)
}

#[test]
fn query_guards_and_public_fields() {
    for input in [
        "",
        "q=",
        "q=%20",
        "q=x&type=unknown",
        "q=x&limit=0",
        "q=x&limit=51",
        "q=x&offset=-1",
        "q=x&offset=1001",
        "q=x&type=question",
    ] {
        assert!(params(input).is_err(), "{input}");
    }
    let parsed = params("q=%20rust%20&limit=50&offset=1000").unwrap();
    assert_eq!(parsed.q, "rust");
    let hit = public_hit(&json!({
        "id": "4", "stem": "Rust", "_formatted": {"stem": "<em>Rust</em>"},
        "knowledge_tags": ["A"], "options": ["x"], "answer": "x", "analysis": "secret",
    }));
    assert_eq!(hit["title"], "<em>Rust</em>");
    assert_eq!(hit["tags"], json!(["A"]));
    for key in ["analysis", "answer", "options", "_formatted"] {
        assert!(hit.get(key).is_none());
    }
}

async fn mock_engine() -> Meili {
    async fn lookup(
        Path(index): Path<String>,
        headers: HeaderMap,
        Json(input): Json<Value>,
    ) -> Json<Value> {
        assert_eq!(headers[header::AUTHORIZATION], "Bearer mock-key");
        assert_eq!(input["q"], "rust");
        assert_eq!(
            input["attributesToHighlight"],
            json!(["title", "summary", "stem", "content"])
        );
        let hits = match index.as_str() {
            "posts" => {
                assert_eq!(input["filter"], "status = 1");
                json!([{"id":"1", "title":"Rust"}, {"id":"2", "title":"draft"}, {"id":"3", "title":"scheduled"}])
            }
            "questions" => {
                assert_eq!(input["filter"], "exam_id = 7");
                json!([{"id":"10","exam_id":7,"stem":"Rust"}, {"id":"11","exam_id":8,"stem":"private"}])
            }
            "shares" => {
                assert!(input.get("filter").is_none());
                json!([{"id":"9","_formatted":{"content":"<em>Rust</em>"}}])
            }
            _ => panic!("unexpected index"),
        };
        Json(json!({"hits": hits, "estimatedTotalHits": hits.as_array().unwrap().len()}))
    }
    let app = Router::new()
        .route("/indexes/{index}/search", post(lookup))
        .route(
            "/health",
            get(|| async { Json(json!({"status": "available"})) }),
        )
        .route(
            "/stats",
            get(|| async { Json(json!({"indexes":{"posts":{"numberOfDocuments":3}}})) }),
        )
        .route(
            "/redirect",
            get(|| async { Redirect::temporary("/health") }),
        );
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    Meili::new(&base, "mock-key", 2, true).unwrap()
}

#[tokio::test]
async fn status_and_credential_redirect_policy() {
    let meili = mock_engine().await;
    assert_eq!(
        meili.stats().await.unwrap()["posts"]["numberOfDocuments"],
        3
    );
    assert!(response_json(meili.request(Method::GET, "/redirect"))
        .await
        .is_none());
}

#[tokio::test]
async fn mysql_visibility_pagination_fallback_and_exam_isolation() {
    let Ok(url) = env::var("TEST_DATABASE_URL") else {
        return;
    };
    // Temporary tables shadow the application's tables only for this connection.
    let pool = MySqlPoolOptions::new()
        .max_connections(1)
        .connect(&crate::config::normalize_database_url(&url))
        .await
        .unwrap();
    for statement in [
        "CREATE TEMPORARY TABLE posts (id BIGINT, title TEXT, slug TEXT, summary TEXT, content LONGTEXT, status TINYINT, created_at DATETIME DEFAULT CURRENT_TIMESTAMP, published_at DATETIME)",
        "INSERT INTO posts (id,title,slug,summary,content,status,published_at) VALUES
         (1,'Rust','hello','<a> Rust &','body',1,'2022-01-01'),
         (2,'Rust draft','draft',NULL,'body',0,'2022-01-01'),
         (3,'Rust future','future',NULL,'body',1,'2099-01-01'),
         (4,'Old Rust','old',NULL,'Rust older',1,'2021-01-01')",
        "CREATE TEMPORARY TABLE exams (id BIGINT, title TEXT, token TEXT, mode TINYINT, status TINYINT, start_at DATETIME, end_at DATETIME, deleted_at DATETIME)",
        "INSERT INTO exams VALUES
          (7,'练习','open',1,1,NULL,NULL,NULL), (8,'考试','formal',2,1,NULL,NULL,NULL),
          (9,'未发布','draft',1,0,NULL,NULL,NULL), (10,'已删除','deleted',1,1,NULL,NULL,NOW()),
          (11,'未开始','future',1,1,'2099-01-01',NULL,NULL), (12,'已过期','expired',1,1,NULL,'2020-01-01',NULL)",
        "CREATE TEMPORARY TABLE exam_questions (id BIGINT, exam_id BIGINT)",
        "INSERT INTO exam_questions VALUES (10,7),(11,8)",
        "CREATE TEMPORARY TABLE shares (id BIGINT)",
        "INSERT INTO shares VALUES (9)",
    ] {
        sqlx::query(statement).execute(&pool).await.unwrap();
    }

    for (token, status) in [
        ("formal", 409),
        ("draft", 403),
        ("future", 403),
        ("expired", 404),
        ("deleted", 404),
        ("missing", 404),
    ] {
        let q = params(&format!("q=rust&exam_token={token}")).unwrap();
        assert_eq!(
            run(&pool, &q, None)
                .await
                .unwrap_err()
                .into_response()
                .status(),
            status
        );
    }
    let q = params("q=rust&exam_token=open").unwrap();
    let mut meili = mock_engine().await;
    let Json(res) = run(&pool, &q, Some(&meili)).await.unwrap();
    let data = &res["data"];
    assert_eq!(data["degraded"], false);
    assert_eq!(data["total"], 3);
    assert_eq!(data["groups"][0]["items"][0]["id"], "1");
    assert_eq!(data["groups"][1]["items"][0]["exam_id"], 7);
    assert_eq!(data["groups"][2]["items"][0]["snippet"], "<em>Rust</em>");
    meili.index_shares = false;
    let Json(res) = run(&pool, &q, Some(&meili)).await.unwrap();
    assert_eq!(res["data"]["total"], 2);
    meili.base.push_str("/unavailable");
    let Json(res) = run(&pool, &q, Some(&meili)).await.unwrap();
    assert_eq!(res["data"]["degraded"], true);
    assert_eq!(
        res["data"]["groups"][0]["items"][0]["snippet"],
        "&lt;a&gt; <em>Rust</em> &amp;"
    );
    let q = params("q=rust&limit=1&offset=1").unwrap();
    let Json(res) = run(&pool, &q, None).await.unwrap();
    assert_eq!(res["data"]["total"], 2);
    assert_eq!(res["data"]["groups"][0]["items"][0]["id"], 4);
    for query in [
        "q=%25",
        "q=_",
        "q=rust&type=share",
        "q=rust&type=question&exam_token=open",
    ] {
        let Json(res) = run(&pool, &params(query).unwrap(), None).await.unwrap();
        assert_eq!(res["data"]["total"], 0);
        assert_eq!(res["data"]["groups"], json!([]));
    }
}
