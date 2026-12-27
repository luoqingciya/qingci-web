//! Exercises the real HTTP router and MySQL constraints. Only touches an explicit test DB.
use axum::{
    body::Body,
    http::{header, HeaderMap, Request},
    Router,
};
use http_body_util::BodyExt;
use qingci_gateway::{
    auth::sha256_hex,
    build_router,
    config::{normalize_database_url, GatewayConfig},
    crypto::random_code,
    modules::traffic::TrafficTracker,
    webssh::WebSshState,
    AppState,
};
use serde_json::{json, Value};
use sqlx::MySqlPool;
use std::sync::Arc;
use tower::ServiceExt;

struct Client<'a> {
    router: &'a Router,
    cookie: String,
}
impl Client<'_> {
    async fn request(
        &self,
        method: &str,
        path: &str,
        body: Vec<u8>,
        mime: &str,
        status: u16,
    ) -> (HeaderMap, Vec<u8>) {
        let req = Request::builder()
            .method(method)
            .uri(format!("/api/v1/exam{path}"))
            .header(header::COOKIE, &self.cookie)
            .header(header::CONTENT_TYPE, mime)
            .header("x-real-ip", "203.0.113.9")
            .body(Body::from(body))
            .unwrap();
        let (parts, body) = self.router.clone().oneshot(req).await.unwrap().into_parts();
        let data = body.collect().await.unwrap().to_bytes().to_vec();
        assert_eq!(
            parts.status,
            status,
            "{method} {path}: {}",
            String::from_utf8_lossy(&data)
        );
        (parts.headers, data)
    }
    async fn call(&self, method: &str, path: &str, body: Value, status: u16) -> Value {
        let (_, bytes) = self
            .request(
                method,
                path,
                body.to_string().into_bytes(),
                "application/json",
                status,
            )
            .await;
        let v: Value = serde_json::from_slice(&bytes).unwrap();
        if status >= 400 {
            return v;
        }
        assert_eq!(v["code"], 0);
        v["data"].clone()
    }
    async fn get(&self, path: &str) -> Value {
        self.call("GET", path, Value::Null, 200).await
    }
    async fn post(&self, path: &str, v: Value) -> Value {
        self.call("POST", path, v, 200).await
    }
    async fn upload(
        &self,
        path: &str,
        file: &str,
        bytes: &[u8],
        token: Option<&str>,
        status: u16,
    ) -> Value {
        let mut data = Vec::new();
        if let Some(token) = token {
            data.extend_from_slice(format!("--boundary\r\nContent-Disposition: form-data; name=\"submission_token\"\r\n\r\n{token}\r\n").as_bytes());
        }
        data.extend_from_slice(format!("--boundary\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{file}\"\r\n\r\n").as_bytes());
        data.extend_from_slice(bytes);
        data.extend_from_slice(b"\r\n--boundary--\r\n");
        let (_, raw) = self
            .request(
                "POST",
                path,
                data,
                "multipart/form-data; boundary=boundary",
                status,
            )
            .await;
        serde_json::from_slice::<Value>(&raw).unwrap()["data"].clone()
    }
    async fn attachment(&self, path: &str) -> Vec<u8> {
        let (h, bytes) = self
            .request("GET", path, vec![], "application/json", 200)
            .await;
        assert!(h.contains_key(header::CONTENT_DISPOSITION));
        bytes
    }
}

#[tokio::test]
async fn exam_lifecycle() {
    let _ = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::ERROR)
        .try_init();
    let Ok(url) = std::env::var("TEST_DATABASE_URL") else {
        return;
    };
    let url = normalize_database_url(&url);
    assert!(url
        .rsplit('/')
        .next()
        .unwrap()
        .split('?')
        .next()
        .unwrap()
        .contains("_test"));
    let db = MySqlPool::connect(&url).await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    let cfg = GatewayConfig {
        app_name: "test".into(),
        app_env: "development".into(),
        site_domain: "localhost".into(),
        site_url: "http://localhost".into(),
        expose_error_detail: false,
        database_url: url,
        secret_key: random_code(40),
        bind_addr: "127.0.0.1:0".parse().unwrap(),
        webssh_max_sessions: 2,
        webssh_idle_timeout_secs: 600,
        cors_origins: vec![],
        cert_dir: dir.path().join("cert"),
        sites_dir: dir.path().join("sites"),
        drops_dir: dir.path().join("drops"),
        upload_dir: dir.path().join("uploads"),
        session_expire_days: 7,
        session_max_age_days: 30,
        setup_requires_token: false,
        cert_reload_cmd: String::new(),
    };
    let webssh = Arc::new(WebSshState::new(
        &cfg.secret_key,
        cfg.cors_origins.clone(),
        2,
        600,
    ));
    let state = Arc::new(AppState {
        config: cfg,
        db: db.clone(),
        webssh,
        http_client: reqwest::Client::new(),
        traffic: Arc::new(TrafficTracker::new()),
    });
    let app = build_router(state.clone());
    let user = random_code(16);
    let result=sqlx::query("INSERT IGNORE INTO users(username,display_name,created_at) VALUES(?,'Exam test',UTC_TIMESTAMP())").bind(&user).execute(&db).await.unwrap();
    let uid: i64 = sqlx::query_scalar("SELECT id FROM users LIMIT 1")
        .fetch_one(&db)
        .await
        .unwrap();
    let session = random_code(48);
    let session_id=sqlx::query("INSERT INTO sessions(user_id,token_hash,created_at,expires_at) VALUES(?,?,UTC_TIMESTAMP(),UTC_TIMESTAMP()+INTERVAL 1 DAY)").bind(uid).bind(sha256_hex(&session)).execute(&db).await.unwrap().last_insert_id();
    let admin = Client {
        router: &app,
        cookie: format!("qingci_session={session}"),
    };
    let guest = Client {
        router: &app,
        cookie: String::new(),
    };
    guest.call("GET", "/exams", Value::Null, 401).await;
    guest
        .call("GET", "/questions/template.xlsx", Value::Null, 401)
        .await;
    let exam = admin
        .call(
            "POST",
            "/exams",
            json!({"title":"Rust 考试","status":1,"duration_min":50}),
            201,
        )
        .await;
    let id = exam["id"].as_i64().unwrap();
    let base = format!("/exams/{id}");
    let take = format!("/take/{}", exam["token"].as_str().unwrap());
    assert_eq!(admin.get(&base).await["id"], id);
    assert!(
        admin.get("/exams?group=default&page_size=10").await["total"]
            .as_u64()
            .unwrap()
            >= 1
    );
    let template = admin.attachment("/questions/template.xlsx").await;
    assert_eq!(
        admin
            .upload(
                &format!("{base}/import/questions/file"),
                "exam.xlsx",
                &template,
                None,
                200
            )
            .await["imported"],
        4
    );
    let qpath = format!("{base}/questions");
    let essay = admin
        .post(&qpath, json!({"type":6,"stem":"请说明理由","score":6}))
        .await;
    let public = guest.get(&format!("{take}/questions")).await;
    assert!(public[0].get("answer").is_none());
    assert!(public[0].get("analysis").is_none());
    let qid = public[0]["id"].as_i64().unwrap();
    let learner = random_code(20);
    let wb = format!("/wrongbook?learner_key={learner}");
    let check = guest
        .post(
            &format!("{take}/check"),
            json!({"question_id":qid,"user_answer":"B","learner_key":learner}),
        )
        .await;
    assert_eq!(check["wrongbook"]["wrong_count"], 1);
    let wrong = guest.get(&wb).await;
    assert_eq!(wrong["counts"]["upcoming"], 1);
    assert_eq!(
        guest
            .post(
                "/wrongbook/review",
                json!({"question_id":qid,"learner_key":learner,"user_answer":"A"})
            )
            .await["stage"],
        1
    );
    assert_eq!(
        guest
            .get(&format!("/wrongbook/{qid}/solution?learner_key={learner}"))
            .await["answer"],
        "A"
    );
    admin.call("PATCH", &base, json!({"mode":2}), 200).await;
    guest
        .call("GET", &format!("{take}/questions"), Value::Null, 409)
        .await;
    guest
        .call(
            "GET",
            &format!("/wrongbook/{qid}/solution?learner_key={learner}"),
            Value::Null,
            404,
        )
        .await;
    let roster = admin
        .upload(
            &format!("{base}/import/participants"),
            "p.csv",
            "姓名,学号\n张三,001\n张三,001\n李四,002\n".as_bytes(),
            None,
            200,
        )
        .await;
    assert_eq!(roster["imported"], 2);
    assert_eq!(roster["skipped"], 1);
    assert_eq!(admin.get(&format!("{base}/participants")).await["total"], 2);
    let identity = json!({"name":"张三","student_no":"001","consent":true});
    let start = format!("{take}/start");
    let (h, bytes) = guest
        .request(
            "POST",
            &start,
            identity.to_string().into_bytes(),
            "application/json",
            200,
        )
        .await;
    let first: Value = serde_json::from_slice(&bytes).unwrap();
    assert!(first["data"]["questions"][0].get("answer").is_none());
    let device = Client {
        router: &app,
        cookie: h[header::SET_COOKIE]
            .to_str()
            .unwrap()
            .split(';')
            .next()
            .unwrap()
            .into(),
    };
    guest.call("POST", &start, identity.clone(), 409).await;
    let sid = first["data"]["submission_id"].as_i64().unwrap();
    let spath = format!("/submissions/{sid}");
    let ticket = first["data"]["submission_token"].as_str().unwrap();
    let save = format!("{take}/save");
    let saved = json!({"submission_token":ticket,"question_id":qid,"revision":2,"user_answer":"A","time_spent_sec":7});
    device.post(&save, saved.clone()).await;
    let mut stale = saved.clone();
    stale["user_answer"] = json!("B");
    assert_eq!(device.call("POST", &save, stale, 409).await["code"], 33006);
    let resumed = device.post(&start, identity.clone()).await;
    assert_eq!(resumed["saved_revisions"][qid.to_string()], 2);
    assert_eq!(resumed["saved_times"][qid.to_string()], 7);
    admin
        .post(&format!("{spath}/reset-session"), json!({}))
        .await;
    device.call("POST", &save, saved, 409).await;
    let second = guest.post(&start, identity).await;
    let ticket = second["submission_token"].as_str().unwrap();
    guest.post(&save,json!({"question_id":essay["id"],"submission_token":ticket,"revision":1,"user_answer":"答案"})).await;
    guest
        .post(
            &format!("{take}/client-info"),
            json!({"submission_token":ticket,"fingerprint":"device-A","pixel_ratio":1.2}),
        )
        .await;
    guest.post(&format!("{take}/events"),json!({"submission_token":ticket,"events":[{"event_type":"heartbeat","payload":{"question_no":3}},{"event_type":"tab_hidden"}]})).await;
    let mut png = std::io::Cursor::new(Vec::new());
    image::DynamicImage::new_rgb8(2, 2)
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    let snapshot = guest
        .upload(
            &format!("{take}/snapshot"),
            "capture.png",
            png.get_ref(),
            Some(ticket),
            201,
        )
        .await;
    let capture = format!("/proctor/snapshots/{}/file", snapshot["id"]);
    assert_eq!(snapshot["url"], format!("/api/v1/exam{capture}"));
    guest.call("GET", &capture, Value::Null, 401).await;
    let (_, data) = admin
        .request("GET", &capture, vec![], "application/json", 200)
        .await;
    assert_eq!(&data[8..12], b"WEBP");
    let monitor = admin.get(&format!("{base}/monitor")).await;
    assert_eq!(monitor["rows"][0]["current_question_no"], 3);
    assert_eq!(monitor["summary"]["anomaly_total"], 1);
    let submit = format!("{take}/submit");
    let request = json!({"submission_token":ticket});
    let summary = guest.post(&submit, request.clone()).await;
    assert_eq!(summary["status"], 1);
    assert_eq!(summary["total_score"], 5.);
    guest.call("POST", &submit, request, 409).await;
    assert_eq!(
        admin.get(&format!("{base}/review")).await["items"][0]["pending_review_count"],
        1
    );
    let detail = admin.get(&spath).await;
    assert_eq!(detail["answers"][0]["reference_answer"], "A");
    let aid = detail["answers"].as_array().unwrap().last().unwrap()["id"]
        .as_i64()
        .unwrap();
    let final_score = admin
        .post(
            &format!("/answers/{aid}/score"),
            json!({"score":3,"comment":"有效"}),
        )
        .await;
    assert_eq!(final_score["status"], 2);
    assert_eq!(final_score["total_score"], 8.);
    let student = guest
        .get(&format!(
            "{take}/result?name=%E5%BC%A0%E4%B8%89&student_no=001"
        ))
        .await;
    assert!(student["answers"][0].get("reference_answer").is_none());
    assert!(student["answers"][0].get("user_answer").is_none());
    let stats = admin.get(&format!("{base}/stats")).await;
    assert_eq!(stats["summary"]["submitted_count"], 1);
    assert_eq!(stats["students"][0]["tab_hidden_count"], 1);
    let report = admin.get(&format!("{base}/report/{sid}")).await;
    assert_eq!(report["answers"][0]["user_answer"], "A");
    let pdf = admin.attachment(&format!("{base}/report/{sid}/pdf")).await;
    assert!(pdf.starts_with(b"%PDF-"));
    let csv = admin.attachment(&format!("{base}/export/csv")).await;
    assert!(csv.starts_with(&[239, 187, 191]));
    let workbook = admin.attachment(&format!("{base}/export/xlsx")).await;
    assert!(workbook.starts_with(b"PK"));
    let all = admin.attachment(&format!("{base}/export/json")).await;
    assert_eq!(
        serde_json::from_slice::<Value>(&all).unwrap()["question_bank"][0]["id"],
        qid
    );

    // Two tabs trying to start at once must not acquire independent sessions.
    let other_start = || async {
        let req = Request::post(format!("/api/v1/exam{start}"))
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                json!({"name":"李四","student_no":"002","consent":true}).to_string(),
            ))
            .unwrap();
        let res = app.clone().oneshot(req).await.unwrap();
        let status = res.status().as_u16();
        let data = res.into_body().collect().await.unwrap().to_bytes();
        (status, serde_json::from_slice::<Value>(&data).unwrap())
    };
    let (mut left, mut right) = tokio::join!(other_start(), other_start());
    if right.0 == 200 {
        std::mem::swap(&mut left, &mut right);
    }
    assert_eq!((left.0, right.0), (200, 409));
    let other_sid = left.1["data"]["submission_id"].as_i64().unwrap();
    let other_ticket = left.1["data"]["submission_token"].as_str().unwrap();
    let expired =
        json!({"submission_token":other_ticket,"question_id":qid,"revision":1,"user_answer":"A"});
    let mut changed = expired.clone();
    changed["submission_token"] = json!(format!("{other_ticket}ed"));
    guest.call("POST", &save, changed, 404).await;
    let settle = format!("{base}/settle-expired");
    assert_eq!(admin.post(&settle, json!({})).await["settled"], 0);
    sqlx::query(
        "UPDATE exam_submissions SET started_at=UTC_TIMESTAMP()-INTERVAL 1 HOUR WHERE id=?",
    )
    .bind(other_sid)
    .execute(&db)
    .await
    .unwrap();
    // Late saves must never affect the submitted score.
    assert_eq!(guest.call("POST", &save, expired, 409).await["code"], 33004);
    let late = admin.get(&format!("/submissions/{other_sid}")).await;
    assert_eq!(late["total_score"], 0.);
    assert_eq!(late["status"], 2);
    assert_eq!(late["answers"].as_array().unwrap().len(), 5);
    assert_eq!(admin.post(&settle, json!({})).await["settled"], 0);
    admin.call("DELETE", &base, Value::Null, 409).await;
    admin.call("PATCH", &base, json!({"status":2}), 200).await;
    admin.call("DELETE", &base, Value::Null, 200).await;
    admin
        .call("GET", &format!("{base}/stats"), Value::Null, 404)
        .await;
    assert!(admin
        .attachment(&format!("{base}/export/xlsx"))
        .await
        .starts_with(b"PK"));
    let preview = admin.get(&format!("{base}/purge-preview")).await;
    assert_eq!(preview["snapshot_files"], 1);
    assert_eq!(
        admin
            .post(&format!("{base}/purge"), json!({"title":"Rust 考试"}))
            .await["removed_files"],
        1
    );
    sqlx::query("DELETE FROM sessions WHERE id=?")
        .bind(session_id)
        .execute(&db)
        .await
        .unwrap();
    if result.rows_affected() == 1 {
        sqlx::query("DELETE FROM users WHERE username=?")
            .bind(user)
            .execute(&db)
            .await
            .unwrap();
    }
}
