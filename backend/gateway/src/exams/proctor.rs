use super::*;
use crate::identity::Client;
use std::path::{Path as FsPath, PathBuf};
use submission::active;
use tokio::fs;
const ANOMALIES: [&str; 8] = [
    "tab_hidden",
    "window_blur",
    "screen_share_denied",
    "screen_share_stopped",
    "screen_share_unsupported",
    "fullscreen_exit",
    "paste_blocked",
    "duplicate_tab",
];
const LIMIT: i64 = 30;

async fn add_event(
    db: &mut Db,
    sid: i64,
    kind: &str,
    payload: &Value,
    occurred: Option<Time>,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO proctor_events(submission_id,event_type,payload,occurred_at,server_at)
         VALUES(?,?,?,?,UTC_TIMESTAMP())",
    )
    .bind(sid)
    .bind(kind)
    .bind(payload)
    .bind(occurred)
    .execute(db)
    .await?;
    Ok(())
}
pub(super) async fn client_info(
    State(s): State<App>,
    Path(token): Path<String>,
    client: Client,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> Result {
    let (mut tx, _, a) = active(&s, &token, required(&v, "submission_token", 2048)?, false).await?;
    let addr = client.ip;
    let region = {
        let ip = addr.clone();
        tokio::task::spawn_blocking(move || {
            let path =
                std::env::var("IP2REGION_XDB").unwrap_or_else(|_| "./data/ip2region_v4.xdb".into());
            qingci_accel::ip2region::resolve_region_from_file(&path, &ip)
        })
        .await
        .map_err(internal)?
    };
    let ua = h
        .get(header::USER_AGENT)
        .and_then(|x| x.to_str().ok())
        .or(text_field(&v, "user_agent", 512)?)
        .map(|ua| ua.chars().take(512).collect::<String>());
    let ratio = (!v["pixel_ratio"].is_null())
        .then(|| bounded(&v["pixel_ratio"], 9.99))
        .transpose()?;
    sqlx::query(
        "INSERT INTO exam_client_info (submission_id,ip,ip_region,user_agent,os_name,os_version,
         browser_name,browser_version,device_type,screen,pixel_ratio,language,timezone,
         fingerprint,created_at)
 VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,UTC_TIMESTAMP()) AS upd ON
         DUPLICATE KEY UPDATE ip=upd.ip,ip_region=upd.ip_region,user_agent=upd.user_agent,
         os_name=upd.os_name,os_version=upd.os_version,browser_name=upd.browser_name,
         browser_version=upd.browser_version,device_type=upd.device_type,screen=upd.screen,
         pixel_ratio=upd.pixel_ratio,language=upd.language,timezone=upd.timezone,
         fingerprint=upd.fingerprint,created_at=upd.created_at",
    )
    .bind(a.id)
    .bind(&addr)
    .bind(region)
    .bind(ua)
    .bind(text_field(&v, "os_name", 64)?)
    .bind(text_field(&v, "os_version", 64)?)
    .bind(text_field(&v, "browser_name", 64)?)
    .bind(text_field(&v, "browser_version", 64)?)
    .bind(text_field(&v, "device_type", 32)?)
    .bind(text_field(&v, "screen", 32)?)
    .bind(ratio)
    .bind(text_field(&v, "language", 32)?)
    .bind(text_field(&v, "timezone", 64)?)
    .bind(text_field(&v, "fingerprint", 128)?)
    .execute(&mut *tx)
    .await?;
    add_event(&mut tx,a.id,"client_info",&json!({"os":v["os_name"],"browser":v["browser_name"],"screen":v["screen"],"device_type":v["device_type"]}),None).await?;
    tx.commit().await?;
    Ok(ok(
        json!({"recorded":true,"submission_id":a.id,"ip":addr,"fingerprint":v["fingerprint"]}),
    ))
}
pub(super) async fn events(
    State(s): State<App>,
    Path(token): Path<String>,
    client: Client,
    Json(v): Json<Value>,
) -> Result {
    let rows = v["events"]
        .as_array()
        .filter(|x| (1..=50).contains(&x.len()))
        .ok_or_else(|| invalid("每次可上报 1–50 个事件"))?;
    let (mut tx, _, a) = active(&s, &token, required(&v, "submission_token", 2048)?, false).await?;
    for row in rows {
        let kind = required(row, "event_type", 32)?.to_ascii_lowercase();
        if !(ANOMALIES.contains(&kind.as_str())
            || matches!(kind.as_str(), "heartbeat" | "client_info" | "snapshot"))
        {
            return Err(invalid("未知的事件类型"));
        }
        let payload = &row["payload"];
        if !payload.is_null() && (!payload.is_object() || payload.to_string().len() > 4096) {
            return Err(invalid("事件载荷必须是 4096 字节以内的对象"));
        }
        add_event(&mut tx, a.id, &kind, payload, date(&row["occurred_at"])?).await?;
    }
    tx.commit().await?;
    Ok(ok(
        json!({"accepted":rows.len(),"server_at":iso(now()),"ip":client.ip}),
    ))
}

fn url(id: i64) -> String {
    format!("{}/exam/proctor/snapshots/{id}/file", crate::API_V1)
}
fn missing() -> Error {
    err(33010, "抓拍记录不存在")
}
fn safe_path(root: &FsPath, relative: &str) -> Result<PathBuf> {
    let components = relative.split('/').collect::<Vec<_>>();
    let ["proctor", eid, sid, file] = components.as_slice() else {
        return Err(missing());
    };
    if eid.parse::<i64>().is_err()
        || sid.parse::<i64>().is_err()
        || !file.ends_with(".webp")
        || !file
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'.' || c == b'-' || c == b'_')
    {
        return Err(missing());
    }
    Ok(root.join(relative))
}
async fn existing(root: &FsPath, relative: &str) -> Result<PathBuf> {
    let root = fs::canonicalize(root).await.map_err(|_| missing())?;
    let path = safe_path(&root, relative)?;
    let resolved = fs::canonicalize(&path).await.map_err(|_| missing())?;
    if path != resolved {
        return Err(missing());
    }
    Ok(path)
}
pub(super) async fn snapshot(
    State(s): State<App>,
    Path(token): Path<String>,
    client: Client,
    mut form: Multipart,
) -> Result<(StatusCode, Json<Value>)> {
    let mut ticket = String::new();
    let mut reason = "interval".to_owned();
    let mut image = None;
    while let Some(field) = form
        .next_field()
        .await
        .map_err(|_| invalid("上传读取失败"))?
    {
        match field.name() {
            Some("submission_token") => {
                ticket = field.text().await.map_err(|_| invalid("凭证格式错误"))?
            }
            Some("reason") => reason = field.text().await.map_err(|_| invalid("上报原因错误"))?,
            Some("file") => {
                let name = field.file_name().unwrap_or_default().to_ascii_lowercase();
                if !matches!(
                    name.rsplit('.').next(),
                    Some("webp" | "png" | "jpeg" | "jpg")
                ) {
                    return Err(invalid("仅支持 JPG、PNG、WebP 格式"));
                }
                let data = field.bytes().await.map_err(|_| invalid("读取图片失败"))?;
                if data.len() > 200 * 1024 {
                    return Err(invalid("抓拍图片大小超过 200KB"));
                }
                image = Some(data);
            }
            _ => {}
        }
    }
    let data = image.ok_or_else(|| invalid("缺少图片"))?;
    if !matches!(reason.as_str(), "first" | "tab_hidden" | "interval") {
        reason = "interval".into()
    }
    let (mut tx, e, a) = active(&s, &token, &ticket, false).await?;
    let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM proctor_snapshots WHERE submission_id=?")
        .bind(a.id)
        .fetch_one(&mut *tx)
        .await?;
    if n >= LIMIT {
        return Err(err(33009, "抓拍数量已达上限"));
    }
    let (image, _, quality) = tokio::task::spawn_blocking(move || {
        qingci_accel::image_ops::process_static_image_core(
            &data,
            640,
            &[50, 40, 35],
            Some(30 * 1024),
            None,
            16_000_000,
        )
    })
    .await
    .map_err(internal)?
    .map_err(|_| invalid("无法解析抓拍图片"))?;
    let rel = format!(
        "proctor/{}/{}/{}.webp",
        e.id,
        a.id,
        hex::encode(rand::random::<[u8; 16]>())
    );
    fs::create_dir_all(&s.config.upload_dir)
        .await
        .map_err(internal)?;
    let root = fs::canonicalize(&s.config.upload_dir)
        .await
        .map_err(internal)?;
    let mut dir = root.clone();
    for part in ["proctor".to_owned(), e.id.to_string(), a.id.to_string()] {
        dir.push(part);
        if let Err(error) = fs::create_dir(&dir).await {
            if error.kind() != std::io::ErrorKind::AlreadyExists {
                return Err(internal(error));
            }
        }
        if fs::canonicalize(&dir).await.map_err(internal)? != dir {
            return Err(missing());
        }
    }
    let path = safe_path(&root, &rel)?;
    let size = image.len() as i32;
    let time = now();
    let mut file = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&path)
        .await
        .map_err(internal)?;
    let stored: Result<i64> = async {
        use tokio::io::AsyncWriteExt;
        file.write_all(&image).await.map_err(internal)?;
        file.flush().await.map_err(internal)?;
        let id = sqlx::query(
            "INSERT INTO proctor_snapshots(submission_id,file_path,file_size,captured_at,ip)
         VALUES(?,?,?,?,?)",
        )
        .bind(a.id)
        .bind(&rel)
        .bind(size)
        .bind(time)
        .bind(client.ip)
        .execute(&mut *tx)
        .await?
        .last_insert_id() as i64;
        let event = json!({"snapshot_id":id,"reason":reason,"size":size,"quality":quality});
        add_event(&mut tx, a.id, "snapshot", &event, None).await?;
        tx.commit().await?;
        Ok(id)
    }
    .await;
    if stored.is_err() {
        let _ = fs::remove_file(path).await;
    }
    let id = stored?;
    Ok((
        StatusCode::CREATED,
        ok(
            json!({"id":id,"url":url(id),"size":size,"captured_at":iso(time),"used":n+1,"limit":LIMIT}),
        ),
    ))
}

pub(super) async fn snapshots(_: AuthUser, State(s): State<App>, Path(sid): Path<i64>) -> Result {
    let found: Option<i64> = sqlx::query_scalar("SELECT id FROM exam_submissions WHERE id=?")
        .bind(sid)
        .fetch_optional(&s.db)
        .await?;
    found.ok_or_else(not_found)?;
    let rows = sqlx::query_as::<_, (i64, Option<i32>, Option<String>, Time)>(
        "SELECT id,file_size,ip,captured_at FROM proctor_snapshots WHERE submission_id=? ORDER
         BY captured_at DESC,id DESC LIMIT 30",
    )
    .bind(sid)
    .fetch_all(&s.db)
    .await?;
    let items=rows.into_iter().map(|(id,size,ip,time)|json!({"id":id,"url":url(id),"size":size,"ip":ip,"captured_at":iso(time)})).collect::<Vec<_>>();
    Ok(ok(json!({"submission_id":sid,"items":items})))
}
pub(super) async fn file(
    _: AuthUser,
    State(s): State<App>,
    Path(id): Path<i64>,
) -> Result<Response> {
    let f: String = sqlx::query_scalar("SELECT file_path FROM proctor_snapshots WHERE id=?")
        .bind(id)
        .fetch_optional(&s.db)
        .await?
        .ok_or_else(missing)?;
    let path = existing(&s.config.upload_dir, &f).await?;
    let bytes = fs::read(path).await.map_err(|_| missing())?;
    Ok((
        [
            (header::CONTENT_TYPE, "image/webp"),
            (header::CACHE_CONTROL, "private, no-store"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        bytes,
    )
        .into_response())
}

pub async fn purge_snapshots(s: &AppState, days: u32) -> std::result::Result<Value, ApiError> {
    let threshold = now()
        .checked_sub_signed(
            Duration::try_days(i64::from(days)).ok_or_else(|| invalid("保留期无效"))?,
        )
        .ok_or_else(|| invalid("保留期过大"))?;
    let (mut cursor, mut removed, mut files, mut freed, mut skipped) = (0i64, 0u64, 0, 0u64, 0);
    loop {
        let rows:Vec<(i64,String)>=sqlx::query_as("SELECT id,file_path FROM proctor_snapshots WHERE id>? AND captured_at<? ORDER BY id LIMIT 500").bind(cursor).bind(threshold).fetch_all(&s.db).await?;
        if rows.is_empty() {
            break;
        }
        for (id, f) in rows {
            cursor = id;
            let Ok(path) = safe_path(&s.config.upload_dir, &f) else {
                skipped += 1;
                continue;
            };
            match fs::symlink_metadata(&path).await {
                Ok(meta) => {
                    if !meta.is_file()
                        || existing(&s.config.upload_dir, &f).await.is_err()
                        || fs::remove_file(&path).await.is_err()
                    {
                        skipped += 1;
                        continue;
                    }
                    freed += meta.len();
                    files += 1;
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(_) => {
                    skipped += 1;
                    continue;
                }
            }
            removed += sqlx::query("DELETE FROM proctor_snapshots WHERE id=? AND file_path=?")
                .bind(id)
                .bind(&f)
                .execute(&s.db)
                .await?
                .rows_affected();
        }
    }
    Ok(json!({"snapshots":removed,"files":files,"bytes":freed,"skipped":skipped}))
}

#[derive(Default)]
struct Signals {
    anomaly: i64,
    hidden: i64,
    blur: i64,
    last: Option<Time>,
    heartbeat: Option<Time>,
    current: Option<i64>,
    screen: Option<&'static str>,
    ids: Vec<i64>,
    latest: Value,
    client: Value,
    answered: i64,
}
pub(super) async fn overview(db: &mut Db, e: &Exam, include_ids: bool) -> Result<Value> {
    let submissions: Vec<submission::Submission> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{} WHERE s.exam_id=? ORDER BY s.id",
        submission::SUB_SQL
    )))
    .bind(e.id)
    .fetch_all(&mut *db)
    .await?;
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM exam_participants WHERE exam_id=?")
        .bind(e.id)
        .fetch_one(&mut *db)
        .await?;
    let mut signals = HashMap::<i64, Signals>::new();
    for (sid, kind, n, time) in sqlx::query_as::<_, (i64, String, i64, Time)>(
        "SELECT p.submission_id,p.event_type,COUNT(*),MAX(p.server_at) FROM proctor_events p
         JOIN exam_submissions s ON p.submission_id=s.id WHERE s.exam_id=? GROUP BY
         p.submission_id,p.event_type",
    )
    .bind(e.id)
    .fetch_all(&mut *db)
    .await?
    {
        let sig = signals.entry(sid).or_default();
        sig.last = std::cmp::max(sig.last, Some(time));
        if ANOMALIES.contains(&kind.as_str()) {
            sig.anomaly += n
        }
        match kind.as_str() {
            "heartbeat" => sig.heartbeat = Some(time),
            "tab_hidden" => sig.hidden = n,
            "window_blur" => sig.blur = n,
            "screen_share_stopped" => sig.screen = Some("stopped"),
            "screen_share_denied" if sig.screen != Some("stopped") => sig.screen = Some("denied"),
            "screen_share_unsupported" if sig.screen.is_none() => sig.screen = Some("unsupported"),
            _ => {}
        }
    }
    for (sid, payload) in sqlx::query_as::<_, (i64, Option<Value>)>(
        "SELECT p.submission_id,p.payload FROM proctor_events p JOIN exam_submissions s ON
         p.submission_id=s.id WHERE s.exam_id=? AND p.id=(SELECT MAX(h.id) FROM proctor_events h
         WHERE h.submission_id=s.id AND h.event_type='heartbeat')",
    )
    .bind(e.id)
    .fetch_all(&mut *db)
    .await?
    {
        signals.entry(sid).or_default().current = payload.and_then(|x| x["question_no"].as_i64());
    }
    for (sid, n) in sqlx::query_as::<_, (i64, i64)>(
        "SELECT a.submission_id,COUNT(*) FROM exam_answers a JOIN exam_submissions s ON
         s.id=a.submission_id WHERE s.exam_id=? AND LENGTH(TRIM(a.user_answer))>0 GROUP BY
         a.submission_id",
    )
    .bind(e.id)
    .fetch_all(&mut *db)
    .await?
    {
        signals.entry(sid).or_default().answered = n;
    }
    for (sid, id, time) in sqlx::query_as::<_, (i64, i64, Time)>(
        "SELECT p.submission_id,p.id,p.captured_at FROM proctor_snapshots p JOIN
         exam_submissions s ON s.id=p.submission_id WHERE s.exam_id=? ORDER BY p.captured_at,p.id",
    )
    .bind(e.id)
    .fetch_all(&mut *db)
    .await?
    {
        let sig = signals.entry(sid).or_default();
        sig.ids.push(id);
        sig.latest = json!({"id":id,"url":url(id),"captured_at":iso(time)});
        sig.screen.get_or_insert("granted");
    }
    for row in sqlx::query(
        "SELECT c.*,CAST(c.pixel_ratio AS DOUBLE) ratio FROM exam_client_info c JOIN
         exam_submissions s ON s.id=c.submission_id WHERE s.exam_id=?",
    )
    .bind(e.id)
    .fetch_all(&mut *db)
    .await?
    {
        let mut client = json!({"pixel_ratio":row.try_get::<Option<f64>,_>("ratio")?,"collected_at":iso(row.try_get("created_at")?)});
        for k in [
            "ip",
            "ip_region",
            "user_agent",
            "os_name",
            "os_version",
            "browser_name",
            "browser_version",
            "device_type",
            "screen",
            "language",
            "timezone",
            "fingerprint",
        ] {
            client[k] = json!(row.try_get::<Option<String>, _>(k)?)
        }
        signals
            .entry(row.try_get("submission_id")?)
            .or_default()
            .client = client;
    }
    let time = now();
    let mut rows = Vec::new();
    let (mut current, mut online, mut anomaly, mut snapshots) = (0, 0, 0, 0);
    for a in submissions {
        let p = signals.remove(&a.id).unwrap_or_default();
        let live = a.status == 0
            && p.heartbeat
                .is_some_and(|h| h >= time - Duration::seconds(45));
        current += i32::from(a.status == 0);
        online += i32::from(live);
        anomaly += p.anomaly;
        snapshots += p.ids.len();
        let mut row = json!({
            "submission_id": a.id,
            "participant_id": a.participant_id,
            "name": a.name,
            "student_no": a.student_no,
            "status": a.status,
            "status_label": submission::status_label(a.status),
            "started_at": iso(a.started_at),
            "submitted_at": maybe_iso(a.submitted_at),
            "total_score": a.total_score,
            "question_count": e.question_count,
            "answered_count": p.answered,
            "current_question_no": p.current,
            "online": live,
            "last_heartbeat_at": maybe_iso(p.heartbeat),
            "last_event_at": maybe_iso(p.last),
            "tab_hidden_count": p.hidden,
            "window_blur_count": p.blur,
            "anomaly_count": p.anomaly,
            "snapshot_count": p.ids.len(),
            "latest_snapshot": p.latest,
            "screen_share_state": p.screen,
            "client": p.client
        });
        if include_ids {
            row["snapshot_ids"] = json!(p.ids)
        }
        rows.push(row);
    }
    rows.sort_by(|a, b| {
        b["anomaly_count"]
            .as_i64()
            .cmp(&a["anomaly_count"].as_i64())
            .then_with(|| a["student_no"].as_str().cmp(&b["student_no"].as_str()))
    });
    Ok(json!({
        "exam": {"id":e.id,
        "title": e.title,
        "mode": e.mode,
        "status": e.status,
        "duration_min": e.duration_min,
        "start_at": maybe_iso(e.start_at),
        "end_at": maybe_iso(e.end_at)},
        "summary": {"participant_count":count,
        "submission_count": rows.len(),
        "in_progress_count": current,
        "submitted_count": rows.len()-current as usize,
        "online_count": online,
        "offline_count": current-online,
        "anomaly_total": anomaly,
        "snapshot_total": snapshots},
        "rows": rows,
        "server_at": iso(time)
    }))
}
pub(super) async fn monitor(_: AuthUser, State(s): State<App>, Path(eid): Path<i64>) -> Result {
    let mut db = s.db.acquire().await?;
    let e = exam(&mut db, eid, false).await?;
    Ok(ok(overview(&mut db, &e, false).await?))
}
