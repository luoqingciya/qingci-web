use super::req_json;
use axum::http::{Method, StatusCode};
use serde_json::json;
use std::path::Path;

const RULES: &str = "/api/v1/platform/redirects";

pub(super) async fn verify(
    app: &axum::Router,
    cookie: &str,
    cert_dir: &Path,
    build: &impl Fn(&str) -> axum::Router,
    pool: &sqlx::MySqlPool,
) {
    let auth = Some(cookie);
    let file = cert_dir.join(".redirects.tsv");
    let input = json!({"name":"Old Docs", "domain":"Old.test", "source_path":"/old", "target_url":"/文档?x=a&y=b#title", "status_code":301});
    let (st, _) = req_json(app, Method::POST, RULES, None, Some(input.clone())).await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);

    std::fs::create_dir_all(cert_dir).unwrap();
    std::fs::write(
        cert_dir.join(".runtime.env"),
        "SITE_DOMAIN=www.example.test:8080\n",
    )
    .unwrap();
    for patch in [
        json!({"domain":"admin.example.test","source_path":"/*","target_url":"https://other.test/"}),
        json!({"domain":"admin.example.test","source_path":"/CeRtS/"}),
        json!({"domain":"admin.localhost","source_path":"/"}),
        json!({"domain":"admin.localhost","source_path":"/login"}),
        json!({"domain":""}),
        json!({"domain":"a.-b.test"}),
        json!({"status_code":308}),
        json!({"source_path":"/a/../old"}),
        json!({"source_path":"/api/v1/auth"}),
        json!({"source_path":"/old?x=a"}),
        json!({"source_path":"/.well-known/test"}),
        json!({"source_path":"/old%2F"}),
        json!({"source_path":"/a|b"}),
        json!({"target_url":"//other.test/path"}),
        json!({"target_url":"http:///example.test"}),
        json!({"target_url":"https://u:p@other.test/path"}),
        json!({"target_url":"https://old.test/%6Fld?a=1"}),
        json!({"target_url":"/a/..//example.test"}),
        json!({"target_url":"javascript:alert()"}),
        json!({"source_path":"/*","target_url":"/foo"}),
    ] {
        let mut body = input.clone();
        body.as_object_mut()
            .unwrap()
            .extend(patch.as_object().unwrap().clone());
        let (st, data) = req_json(app, Method::POST, RULES, auth, Some(body)).await;
        assert_eq!(st, StatusCode::BAD_REQUEST, "{patch}: {data}");
    }

    // 两个并发请求只能启用一条相同来源规则。
    let post = || req_json(app, Method::POST, RULES, auth, Some(input.clone()));
    let (mut first, mut second) = tokio::join!(post(), post());
    if first.0 == StatusCode::CONFLICT {
        std::mem::swap(&mut first, &mut second);
    }
    assert_eq!(first.0, StatusCode::CREATED, "{}", first.1);
    assert_eq!(second.0, StatusCode::CONFLICT, "{}", second.1);
    let rule = &first.1["data"];
    assert_eq!(rule["reload_ok"], false);
    assert_eq!(rule["domain"], "old.test");
    let path = format!("{RULES}/{}", rule["id"]);
    let text = || std::fs::read_to_string(&file).unwrap();
    let original = "old.test|/old|/%E6%96%87%E6%A1%A3?x=a&y=b#title|301\n";
    assert_eq!(text(), original);

    // 重载失败回退旧 TSV 与数据库。
    let edit = Some(json!({"source_path":"/new","status_code":302}));
    let (st, data) = req_json(&build("false"), Method::PUT, &path, auth, edit.clone()).await;
    assert_eq!(st, StatusCode::SERVICE_UNAVAILABLE, "{data}");
    assert_eq!(text(), original);
    let (st, data) = req_json(app, Method::GET, RULES, auth, None).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(data["data"][0]["source_path"], "/old");

    // 规则路径不可写也不能提交数据库更新。
    let previous = cert_dir.join("previous");
    std::fs::rename(&file, &previous).unwrap();
    std::fs::create_dir(&file).unwrap();
    let (st, _) = req_json(app, Method::PUT, &path, auth, edit.clone()).await;
    assert_eq!(st, StatusCode::INTERNAL_SERVER_ERROR);
    std::fs::remove_dir(&file).unwrap();
    std::fs::rename(&previous, &file).unwrap();
    let (_, data) = req_json(app, Method::GET, RULES, auth, None).await;
    assert_eq!(data["data"][0]["source_path"], "/old");
    assert_eq!(text(), original);

    let (st, data) = req_json(&build("true"), Method::PUT, &path, auth, edit).await;
    assert_eq!(st, StatusCode::OK, "{data}");
    assert_eq!(data["data"]["reload_ok"], true);
    assert_eq!(data["data"]["status_code"], 302);
    assert_eq!(
        text(),
        original.replace("/old", "/new").replace("301", "302")
    );

    // 同域多路径和整域规则共存。/Doc 与 /doc 区分大小写。
    for path in ["/*", "/Doc", "/doc"] {
        let mut body = input.clone();
        body["source_path"] = json!(path);
        body["target_url"] = json!("https://new.test/start");
        let (st, data) = req_json(app, Method::POST, RULES, auth, Some(body)).await;
        assert_eq!(st, StatusCode::CREATED, "{data}");
    }
    let snapshot = text();
    assert_eq!(snapshot.lines().count(), 4);
    let mut reverse = json!({"name":"reverse","domain":"new.test","source_path":"/start","target_url":"https://old.test/unmatched"});
    let (st, data) = req_json(app, Method::POST, RULES, auth, Some(reverse.clone())).await;
    assert_eq!(st, StatusCode::CONFLICT, "{data}");
    assert_eq!(text(), snapshot);
    reverse["enabled"] = json!(false);
    let (st, data) = req_json(app, Method::POST, RULES, auth, Some(reverse)).await;
    assert_eq!(st, StatusCode::CREATED, "{data}");
    assert_eq!(text(), snapshot);
    let reverse_path = format!("{RULES}/{}", data["data"]["id"]);
    let (st, data) = req_json(
        app,
        Method::PUT,
        &reverse_path,
        auth,
        Some(json!({"enabled":true})),
    )
    .await;
    assert_eq!(st, StatusCode::CONFLICT, "{data}");
    assert_eq!(text(), snapshot);
    // 精确匹配优先于整域兜底。只有删除这个例外时才构成环。
    let (st, data) = req_json(
        app,
        Method::PUT,
        &path,
        auth,
        Some(json!({"target_url":"https://docs.test/"})),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{data}");
    let (st, data) = req_json(
        app,
        Method::PUT,
        &reverse_path,
        auth,
        Some(json!({"enabled":true,"target_url":"https://old.test/new"})),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{data}");
    let (st, data) = req_json(app, Method::DELETE, &path, auth, None).await;
    assert_eq!(st, StatusCode::CONFLICT, "{data}");
    let (st, _) = req_json(
        app,
        Method::PUT,
        &reverse_path,
        auth,
        Some(json!({"enabled":false})),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let (st, data) = req_json(app, Method::DELETE, &path, auth, None).await;
    assert_eq!(st, StatusCode::OK, "{data}");
    assert_eq!(data["data"]["reload_ok"], false);
    assert_eq!(text().lines().count(), 3);

    // 旧版允许多条空域名记录。逐个修复过程中保留有效的规则文件。
    let baseline = text();
    let mut old = Vec::new();
    for _ in 0..2 {
        let result = sqlx::query("INSERT INTO platform_redirects (name, domain, source_path, target_url, enabled, created_at, updated_at) VALUES ('legacy', '', '/old', '/new', 1, NOW(), NOW())")
            .execute(pool).await.unwrap();
        old.push(format!("{RULES}/{}", result.last_insert_id()));
    }
    let (st, data) = req_json(
        &build("true"),
        Method::PUT,
        &old[0],
        auth,
        Some(json!({"enabled":false})),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{data}");
    assert_eq!(data["data"]["reload_ok"], false);
    assert_eq!(text(), baseline);
    let (st, data) = req_json(&build("true"), Method::DELETE, &old[1], auth, None).await;
    assert_eq!(st, StatusCode::OK, "{data}");
    assert_eq!(data["data"]["reload_ok"], true);
    assert_eq!(text(), baseline);
}
