//! Run against a schema-initialized TEST_DATABASE_URL ending in _test.
//! Each connection shadows all business tables with session-local empty copies.
mod common;

use axum::{
    body::{Body, Bytes},
    extract::State,
    http::{header, Method, Request, StatusCode, Uri},
    response::{IntoResponse, Response},
    Router,
};
use http_body_util::BodyExt;
use qingci_gateway::{auth::sha256_hex, build_router, config::GatewayConfig, AppState};
use serde_json::{json, Value};
use sqlx::mysql::MySqlPoolOptions;
use std::{
    collections::HashMap,
    fs,
    sync::{Arc, Mutex},
    time::Duration,
};
use tower::ServiceExt;

type Store = Arc<Mutex<HashMap<String, Bytes>>>;
async fn dav(State(store): State<Store>, method: Method, uri: Uri, body: Bytes) -> Response {
    let mut data = store.lock().unwrap();
    let name = uri.path().strip_prefix("/backup/").unwrap();
    match method.as_str() {
        "MKCOL" => StatusCode::METHOD_NOT_ALLOWED.into_response(),
        "PROPFIND" => {
            let mut xml = String::from("<d:multistatus xmlns:d=\"DAV:\">");
            for (k, v) in data.iter() {
                xml+=&format!("<d:response><d:href>/backup/{k}</d:href><d:propstat><d:prop><d:getcontentlength>{}</d:getcontentlength></d:prop></d:propstat></d:response>",v.len());
            }
            xml += "</d:multistatus>";
            (StatusCode::MULTI_STATUS, xml).into_response()
        }
        "PUT" => {
            data.insert(name.into(), body);
            StatusCode::CREATED.into_response()
        }
        "GET" => data
            .get(name)
            .cloned()
            .map(IntoResponse::into_response)
            .unwrap_or_else(|| StatusCode::NOT_FOUND.into_response()),
        "DELETE" => {
            data.remove(name);
            StatusCode::NO_CONTENT.into_response()
        }
        _ => StatusCode::BAD_REQUEST.into_response(),
    }
}
async fn call(app: &Router, method: &str, url: &str, body: Value, status: u16) -> Value {
    let req = Request::builder()
        .method(method)
        .uri(format!("/api/v1/backup/{url}"))
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::COOKIE, "qingci_session=backup-test")
        .body(Body::from(body.to_string()))
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    let actual = res.status();
    let data: Value =
        serde_json::from_slice(&res.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert_eq!(actual, status, "{method} {url}: {}", data["message"]);
    data["data"].clone()
}

#[tokio::test]
async fn backup_roundtrip_one_connection() {
    let Some(url) = common::database_url() else {
        return;
    };
    let root = tempfile::tempdir().unwrap();
    std::env::set_var("DATABASE_URL", &url);
    std::env::set_var("MEILI_ENABLED", "false");
    std::env::set_var("NO_PROXY", "127.0.0.1");
    std::env::set_var("no_proxy", "127.0.0.1");
    std::env::set_var("SECRET_KEY", "backup-test-integration-only");
    std::env::set_var("FERNET_KEY", fernet::Fernet::generate_key());
    let mut config = GatewayConfig::from_env();
    config.cert_dir = root.path().join("certs");
    config.cert_reload_cmd.clear();
    let uploads = root.path().join("uploads");
    config.upload_dir = uploads.clone();
    fs::create_dir(&uploads).unwrap();

    let db = MySqlPoolOptions::new()
        .max_connections(1)
        .acquire_timeout(Duration::from_secs(3))
        .idle_timeout(None)
        .max_lifetime(None)
        .after_connect(|conn, _| {
            Box::pin(async move {
                let name: String = sqlx::query_scalar("SELECT DATABASE()")
                    .fetch_one(&mut *conn)
                    .await?;
                assert!(name.ends_with("_test"));
                for statement in include_str!("../src/schema.sql").split(";\n") {
                    let Some(create) = statement.trim().strip_prefix("CREATE TABLE `") else {
                        continue;
                    };
                    let table = create.split('`').next().unwrap();
                    sqlx::query(sqlx::AssertSqlSafe(format!(
                        "CREATE TEMPORARY TABLE backup_shadow LIKE `{table}`"
                    )))
                    .execute(&mut *conn)
                    .await?;
                    sqlx::query(sqlx::AssertSqlSafe(format!(
                        "ALTER TABLE backup_shadow RENAME TO `{table}`"
                    )))
                    .execute(&mut *conn)
                    .await?;
                }
                Ok(())
            })
        })
        .connect(&url)
        .await
        .unwrap();
    sqlx::query("INSERT INTO users(id,username,display_name,created_at) VALUES(1,'backup','before',UTC_TIMESTAMP())").execute(&db).await.unwrap();
    sqlx::query("INSERT INTO sessions(user_id,token_hash,expires_at,created_at) VALUES(1,?,UTC_TIMESTAMP()+INTERVAL 1 DAY,UTC_TIMESTAMP())").bind(sha256_hex("backup-test")).execute(&db).await.unwrap();
    sqlx::query("INSERT INTO totp_secrets(user_id,secret_encrypted,confirmed,created_at) VALUES(1,?,1,UTC_TIMESTAMP())").bind(qingci_gateway::secrets::encrypt("test").unwrap().into_bytes()).execute(&db).await.unwrap();
    // Legacy Passkey rows contain three binary types, including a 16-byte TINYBLOB.
    let aaguid = [0xffu8, 0, 0x80, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13];
    sqlx::query(
        "INSERT INTO passkey_credentials(user_id,credential_id,public_key,sign_count,name,
         aaguid,backup_eligible,backup_state,is_discoverable,created_at)
         VALUES(1,X'00FE',X'F080',0,'test',?,0,0,1,UTC_TIMESTAMP())",
    )
    .bind(aaguid.as_slice())
    .execute(&db)
    .await
    .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let target = format!("http://{}", listener.local_addr().unwrap());
    let store = Store::default();
    let remote = Router::new().fallback(dav).with_state(store.clone());
    let server = tokio::spawn(async move { axum::serve(listener, remote).await.unwrap() });
    let app = build_router(Arc::new(AppState::new(config, db.clone())));
    call(
        &app,
        "PUT",
        "config",
        json!({"url":target,"remote_dir":"/backup","enabled":false}),
        200,
    )
    .await;
    let path = uploads.join("one.txt");
    let extra = uploads.join("extra.txt");
    let ai_secret = qingci_gateway::secrets::encrypt("test-provider-key").unwrap();
    sqlx::query("INSERT INTO ai_providers(id,name,provider_type,base_url,api_key_encrypted,timeout_sec,enabled,notes) VALUES(1,'original','openai_compat','https://example.invalid/v1',?,30,1,'')")
        .bind(&ai_secret).execute(&db).await.unwrap();
    sqlx::query("INSERT INTO ai_routes(alias,provider_id,upstream_model,system_prompt,is_default,enabled) VALUES('demo',1,'model','rules',1,1)")
        .execute(&db).await.unwrap();
    sqlx::query("INSERT INTO ai_keys(name,digest,prefix,route_ids,rate_limit_rpm,enabled,created_at) VALUES('test','digest','prefix','[1]',12,1,UTC_TIMESTAMP())")
        .execute(&db).await.unwrap();
    fs::write(&path, b"first").unwrap();
    let first = call(&app, "POST", "run", json!({"mode":"full"}), 200).await;
    let parent = format!("records/{}", first["record"]["backup_id"].as_str().unwrap());
    // Verification and scheduled job records are local observations, not
    // business changes that should cause another upload.
    let check = call(&app, "POST", &format!("{parent}/verify"), json!({}), 200).await;
    assert_eq!(check["files"], 1);
    assert_eq!(check["credentials_readable"], true);

    let idle = call(&app, "POST", "run", json!({"mode":"incremental"}), 200).await;
    assert_eq!(idle["skipped"], true);
    assert_eq!(idle["record"]["backup_id"], first["record"]["backup_id"]);
    assert_eq!(store.lock().unwrap().len(), 1);
    fs::write(&path, b"second").unwrap();
    sqlx::query("INSERT INTO notes(content,tags,created_at,updated_at) VALUES('恢复',JSON_ARRAY('tag'),UTC_TIMESTAMP(),UTC_TIMESTAMP())").execute(&db).await.unwrap();
    sqlx::query(
        "INSERT INTO posts(id,title,slug,content,status,created_at,updated_at)
                 VALUES(1,'文章','demo','正文',1,UTC_TIMESTAMP(),UTC_TIMESTAMP())",
    )
    .execute(&db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO post_comments(post_id,nickname,email_encrypted,body,fingerprint,created_at)
                 VALUES(1,'访客','ciphertext','等待审核','digest',UTC_TIMESTAMP())",
    )
    .execute(&db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO page_visits(day,page,visitor) VALUES(CURDATE(),'home',RANDOM_BYTES(16))",
    )
    .execute(&db)
    .await
    .unwrap();
    let second = call(&app, "POST", "run", json!({"mode":"incremental"}), 200).await;
    assert_eq!(second["record"]["mode"], "incremental");
    assert_eq!(second["skipped"], false);
    let node = format!(
        "records/{}",
        second["record"]["backup_id"].as_str().unwrap()
    );
    let history: String =
        sqlx::query_scalar("SELECT value_json FROM ops_kv_state WHERE `key`='job_history:webdav'")
            .fetch_one(&db)
            .await
            .unwrap();
    let saved: Value = serde_json::from_str(&history).unwrap();
    assert_eq!(saved["items"].as_array().unwrap().len(), 3);
    assert_eq!(saved["items"][0]["trigger"], "manual");
    assert_eq!(saved["items"][1]["detail"], "未检测到变更，沿用现有归档");
    let restore = format!("{node}/restore");
    let verify = format!("{node}/verify");
    let checked = call(&app, "POST", &verify, json!({}), 200).await;
    assert_eq!(checked["chain_length"], 2);
    let preview = call(&app, "GET", &format!("{node}/preview"), Value::Null, 200).await;
    assert_eq!(preview["chain"].as_array().unwrap().len(), 2);
    sqlx::query("DELETE FROM post_comments")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("DELETE FROM page_visits")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("DELETE FROM notes").execute(&db).await.unwrap();
    sqlx::query("DELETE FROM passkey_credentials")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("UPDATE users SET display_name='current'")
        .execute(&db)
        .await
        .unwrap();
    fs::write(&path, b"current").unwrap();
    fs::write(&extra, b"extra").unwrap();

    let filename = first["record"]["filename"].as_str().unwrap();
    let saved = store.lock().unwrap().remove(filename).unwrap();
    // A valid manifest and matching archive size alone cannot detect a
    // corrupt gzip trailer. Require the read-only check to catch it.
    let mut damaged = saved.to_vec();
    *damaged.last_mut().unwrap() ^= 1;
    store
        .lock()
        .unwrap()
        .insert(filename.to_owned(), damaged.into());
    call(&app, "POST", &verify, json!({}), 400).await;
    store.lock().unwrap().remove(filename);
    call(&app, "POST", &verify, json!({}), 400).await;
    let status = call(&app, "GET", "status", Value::Null, 200).await;
    assert_eq!(status["integrity_checks"][0]["passed"], false);
    call(&app, "POST", &restore, json!({}), 400).await;
    let wrong_manifest = store.lock().unwrap().values().next().unwrap().clone();
    store
        .lock()
        .unwrap()
        .insert(filename.to_owned(), wrong_manifest);
    call(&app, "POST", &restore, json!({}), 400).await;
    store.lock().unwrap().insert(filename.to_owned(), saved);
    call(&app, "POST", &restore, json!({"restore_db":"false"}), 400).await;
    call(
        &app,
        "POST",
        &restore,
        json!({"restore_db":false,"restore_uploads":false}),
        400,
    )
    .await;
    let old_key = std::env::var("FERNET_KEY").unwrap();
    sqlx::query("UPDATE ai_providers SET name='local'")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("DELETE FROM ai_routes")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("DELETE FROM ai_keys")
        .execute(&db)
        .await
        .unwrap();
    std::env::set_var("FERNET_KEY", fernet::Fernet::generate_key());
    let check = call(&app, "POST", &verify, json!({}), 200).await;
    assert_eq!(check["credentials_readable"], false);
    call(
        &app,
        "POST",
        &restore,
        json!({"preserve_security":false}),
        400,
    )
    .await;
    assert_eq!(fs::read(&path).unwrap(), b"current");
    assert!(extra.exists());
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM notes")
            .fetch_one(&db)
            .await
            .unwrap(),
        0
    );

    let result = call(
        &app,
        "POST",
        &restore,
        json!({"preserve_security":true}),
        200,
    )
    .await;
    assert_eq!(result["removed_files"], 1);
    assert_eq!(
        sqlx::query_scalar::<_, String>("SELECT name FROM ai_providers")
            .fetch_one(&db)
            .await
            .unwrap(),
        "local"
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM ai_keys")
            .fetch_one(&db)
            .await
            .unwrap(),
        0
    );
    assert_eq!(
        sqlx::query_scalar::<_, String>(
            "SELECT email_encrypted FROM post_comments WHERE status=0 AND post_id=1"
        )
        .fetch_one(&db)
        .await
        .unwrap(),
        "ciphertext"
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM page_visits")
            .fetch_one(&db)
            .await
            .unwrap(),
        0
    );
    assert_eq!(fs::read(&path).unwrap(), b"second");
    assert!(!extra.exists());
    assert_eq!(
        sqlx::query_scalar::<_, String>("SELECT content FROM notes")
            .fetch_one(&db)
            .await
            .unwrap(),
        "恢复"
    );
    assert_eq!(
        sqlx::query_scalar::<_, String>("SELECT display_name FROM users")
            .fetch_one(&db)
            .await
            .unwrap(),
        "current"
    );
    std::env::set_var("FERNET_KEY", old_key);
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM passkey_credentials")
            .fetch_one(&db)
            .await
            .unwrap(),
        0
    );
    call(
        &app,
        "POST",
        &restore,
        json!({"restore_uploads":false}),
        200,
    )
    .await;
    let status = call(&app, "GET", "status", Value::Null, 200).await;
    assert_eq!(status["restore_history"][0]["success"], true);
    let restored:(String,String,String)=sqlx::query_as("SELECT p.api_key_encrypted,r.alias,k.route_ids FROM ai_routes r JOIN ai_providers p ON r.provider_id=p.id CROSS JOIN ai_keys k")
        .fetch_one(&db).await.unwrap();
    assert_eq!(restored, (ai_secret, "demo".to_string(), "[1]".to_string()));
    assert_eq!(status["restore_history"][1]["preserve_security"], true);
    assert_eq!(status["restore_history"][2]["success"], false);
    assert_eq!(status["integrity_checks"][0]["passed"], true);
    assert_eq!(
        sqlx::query_scalar::<_, String>(
            "SELECT value_json FROM ops_kv_state WHERE `key`='job_history:webdav'"
        )
        .fetch_one(&db)
        .await
        .unwrap(),
        history
    );
    assert_eq!(
        sqlx::query_scalar::<_, String>("SELECT display_name FROM users")
            .fetch_one(&db)
            .await
            .unwrap(),
        "before"
    );
    assert_eq!(
        sqlx::query_as::<_, (Vec<u8>, Vec<u8>, Vec<u8>)>(
            "SELECT credential_id, public_key, aaguid FROM passkey_credentials"
        )
        .fetch_one(&db)
        .await
        .unwrap(),
        (vec![0, 0xfe], vec![0xf0, 0x80], aaguid.to_vec())
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT CAST(@@FOREIGN_KEY_CHECKS AS SIGNED)")
            .fetch_one(&db)
            .await
            .unwrap(),
        1
    );
    call(&app, "DELETE", &parent, Value::Null, 409).await;
    call(
        &app,
        "DELETE",
        &format!("{parent}?cascade=true&delete_remote=false"),
        Value::Null,
        200,
    )
    .await;
    let synced = call(&app, "POST", "sync", json!({}), 200).await;
    assert_eq!(synced["imported"], 2);
    call(
        &app,
        "DELETE",
        &format!("{parent}?cascade=true"),
        Value::Null,
        200,
    )
    .await;
    assert!(store.lock().unwrap().is_empty());
    // A vanished baseline cannot be reused, even when nothing changed.
    let baseline = call(&app, "POST", "run", json!({"mode":"full"}), 200).await;
    store.lock().unwrap().clear();
    let fallback = call(&app, "POST", "run", json!({"mode":"incremental"}), 200).await;
    assert_eq!(fallback["fallback_to_full"], true);
    assert_ne!(
        fallback["record"]["backup_id"],
        baseline["record"]["backup_id"]
    );
    // A deletion-only backup is a real recovery point and has no dirty tables.
    sqlx::query("UPDATE webdav_configs SET retention_count=1 WHERE id=1")
        .execute(&db)
        .await
        .unwrap();
    fs::remove_file(&path).unwrap();
    let deleted = call(&app, "POST", "run", json!({"mode":"incremental"}), 200).await;
    assert_eq!(deleted["record"]["mode"], "incremental");
    assert_eq!(deleted["record"]["db_tables_changed"], 0);
    assert_eq!(deleted["record"]["files_deleted"], 1);
    assert_eq!(store.lock().unwrap().len(), 2, "keep the active baseline");
    let leaf = deleted["record"]["backup_id"].as_str().unwrap();
    let check = call(
        &app,
        "POST",
        &format!("records/{leaf}/verify"),
        json!({}),
        200,
    )
    .await;
    assert_eq!(check["files"], 0);
    let next = call(&app, "POST", "run", json!({"mode":"full"}), 200).await;
    assert_eq!(next["pruned_count"], 2);
    assert_eq!(store.lock().unwrap().len(), 1);
    server.abort();
}
