use super::*;
use crate::{
    auth::{extract_cookie, sha256_hex},
    crypto::{derive_key_32, random_code},
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD as B64, Engine};
use hmac::{Hmac, Mac};
use sha2::Sha256;

pub(super) const SUB_SQL: &str =
    "SELECT s.id,s.exam_id,s.participant_id,s.started_at,s.submitted_at,CAST(s.total_score
         AS DOUBLE) AS total_score,s.status,s.session_nonce,p.name,p.student_no FROM
         exam_submissions s JOIN exam_participants p ON p.id=s.participant_id";
#[derive(FromRow)]
pub(super) struct Submission {
    pub id: i64,
    pub exam_id: i64,
    pub participant_id: i64,
    pub started_at: Time,
    pub submitted_at: Option<Time>,
    pub total_score: f64,
    pub status: i8,
    session_nonce: Option<String>,
    pub name: String,
    pub student_no: String,
}
pub(super) fn status_label(status: i8) -> &'static str {
    match status {
        0 => "进行中",
        1 => "待评判",
        2 => "已完成",
        _ => "未知",
    }
}
impl Submission {
    fn summary(&self) -> Value {
        json!({
            "submission_id": self.id,
            "status": self.status,
            "status_label": status_label(self.status),
            "total_score": self.total_score,
            "started_at": iso(self.started_at),
            "submitted_at": maybe_iso(self.submitted_at)
        })
    }
    fn deadline(&self, e: &Exam) -> Option<Time> {
        let duration = e
            .duration_min
            .map(|m| self.started_at + Duration::minutes(i64::from(m)));
        duration.into_iter().chain(e.end_at).min()
    }
    fn expired(&self, e: &Exam) -> bool {
        e.status != 1 || self.deadline(e).is_some_and(|d| now() >= d)
    }
    fn pending(&self) -> Result<()> {
        if self.status != 0 {
            Err(err(33004, "答卷已提交，不可重复提交"))
        } else {
            Ok(())
        }
    }
}
pub(super) const ANS_SQL: &str =
    "SELECT a.id,a.submission_id,a.question_id,a.revision,a.user_answer,a.time_spent_sec,
         CAST(a.score AS DOUBLE) AS score,a.auto_scored,a.needs_manual_review,a.reviewer_comment
         FROM exam_answers a JOIN exam_questions q ON q.id=a.question_id";
#[derive(FromRow)]
pub(super) struct Answer {
    pub id: i64,
    pub submission_id: i64,
    pub question_id: i64,
    pub revision: i64,
    pub user_answer: Option<String>,
    pub time_spent_sec: Option<i32>,
    pub score: f64,
    pub auto_scored: bool,
    pub needs_manual_review: bool,
    pub reviewer_comment: Option<String>,
}
impl Answer {
    pub fn answered(&self) -> bool {
        self.user_answer
            .as_deref()
            .is_some_and(|t| !t.trim().is_empty())
    }
}
async fn answers(db: &mut Db, sid: i64) -> Result<Vec<Answer>> {
    // A concurrent save may have committed while we waited on the submission lock.
    // Use a current read, including under MySQL's default REPEATABLE READ.
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{ANS_SQL} WHERE a.submission_id=? ORDER BY q.order_no,q.id FOR SHARE OF a"
    )))
    .bind(sid)
    .fetch_all(db)
    .await?)
}
async fn locked(db: &mut Db, sid: i64) -> Result<Submission> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{SUB_SQL} WHERE s.id=? FOR UPDATE OF s"
    )))
    .bind(sid)
    .fetch_optional(db)
    .await?
    .ok_or_else(not_found)
}
fn signature(secret: &str, body: &[u8]) -> Hmac<Sha256> {
    // Existing tokens use the UTF-8 hex representation of the derived key.
    let mut h =
        Hmac::new_from_slice(hex::encode(derive_key_32(secret, "exam-submission")).as_bytes())
            .expect("HMAC key");
    h.update(body);
    h
}
fn issue(s: &App, e: &Exam, a: &Submission) -> String {
    let ttl = e.duration_min.map_or(720, |m| i64::from(m) + 120) * 60;
    let body=json!({"scope":"exam","sid":a.id,"eid":e.id,"nonce":a.session_nonce.as_deref().unwrap_or(""),"exp":Utc::now().timestamp()+ttl}).to_string();
    let signed = signature(&s.config.secret_key, body.as_bytes())
        .finalize()
        .into_bytes();
    format!("{}.{}", B64.encode(body), B64.encode(signed))
}
fn verify(secret: &str, ticket: &str, eid: i64) -> Result<(i64, String)> {
    let (payload, sig) = ticket
        .split_once('.')
        .filter(|_| ticket.len() < 2048)
        .ok_or_else(not_found)?;
    let raw = B64.decode(payload).map_err(|_| not_found())?;
    signature(secret, &raw)
        .verify_slice(&B64.decode(sig).map_err(|_| not_found())?)
        .map_err(|_| not_found())?;
    let v: Value = serde_json::from_slice(&raw).map_err(|_| not_found())?;
    if v["scope"] != "exam"
        || v["eid"] != eid
        || v["exp"].as_i64().is_none_or(|t| t < Utc::now().timestamp())
    {
        return Err(not_found());
    }
    Ok((
        v["sid"].as_i64().ok_or_else(not_found)?,
        v["nonce"].as_str().unwrap_or_default().to_owned(),
    ))
}
pub(super) type Tx = sqlx::Transaction<'static, sqlx::MySql>;
pub(super) async fn active(
    s: &App,
    token: &str,
    ticket: &str,
    submit: bool,
) -> Result<(Tx, Exam, Submission)> {
    let mut tx = s.db.begin().await?;
    let e = by_token(&mut tx, token).await?;
    let (sid, nonce) = verify(&s.config.secret_key, ticket, e.id)?;
    let a = locked(&mut tx, sid).await?;
    if a.exam_id != e.id {
        return Err(not_found());
    }
    if a.session_nonce.as_deref().unwrap_or_default() != nonce {
        return Err(conflict("当前答题会话已重置或失效，请重新进入考试"));
    }
    a.pending()?;
    if !submit && a.expired(&e) {
        finalize(&mut tx, &e, &a).await?;
        tx.commit().await?;
        return Err(err(33004, "考试已结束，系统已自动提交"));
    }
    Ok((tx, e, a))
}

pub(super) async fn start(
    State(s): State<App>,
    Path(token): Path<String>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> Result<Response> {
    let mut tx = s.db.begin().await?;
    let e = by_token(&mut tx, &token).await?;
    e.opened(false)?;
    if e.mode != 2 {
        return Err(conflict("该链接是刷题模式，无需名单校验"));
    }
    if v["consent"] != true {
        return Err(invalid("请先同意知情同意书"));
    }
    let name = required(&v, "name", 64)?;
    let no = required(&v, "student_no", 64)?;
    // Lock one participant first so concurrent tabs cannot both bind a device.
    let pid = sqlx::query_as::<_, (i64, String)>(
        "SELECT id,name FROM exam_participants WHERE exam_id=? AND student_no=? FOR UPDATE",
    )
    .bind(e.id)
    .bind(no)
    .fetch_optional(&mut *tx)
    .await?
    .filter(|(_, n)| n == name)
    .ok_or_else(|| err(33002, "考生不在名单"))?
    .0;
    let existing: Option<i64> = sqlx::query_scalar(
        "SELECT id FROM exam_submissions WHERE exam_id=? AND participant_id=? FOR UPDATE",
    )
    .bind(e.id)
    .bind(pid)
    .fetch_optional(&mut *tx)
    .await?;
    let sid = match existing {
        Some(id) => id,
        None => sqlx::query(
            "INSERT INTO exam_submissions(exam_id,participant_id,started_at,total_score,status)
         VALUES(?,?,UTC_TIMESTAMP(),0,0)",
        )
        .bind(e.id)
        .bind(pid)
        .execute(&mut *tx)
        .await?
        .last_insert_id() as i64,
    };
    let mut a = locked(&mut tx, sid).await?;
    a.pending()?;
    let cookie_name = format!("qingci_exam_{}", e.id);
    let mut cookie = None;
    if let Some(nonce) = &a.session_nonce {
        if !extract_cookie(&headers, &cookie_name).is_some_and(|n| sha256_hex(&n) == *nonce) {
            return Err(conflict(
                "该考生的答卷已在其他设备进行中，请联系监考老师重置会话",
            ));
        }
    } else {
        let raw = random_code(40);
        a.session_nonce = Some(sha256_hex(&raw));
        sqlx::query("UPDATE exam_submissions SET session_nonce=? WHERE id=?")
            .bind(&a.session_nonce)
            .bind(sid)
            .execute(&mut *tx)
            .await?;
        cookie = Some(format!(
            "{cookie_name}={raw}; Path=/; Max-Age=604800; HttpOnly; SameSite=Lax{}",
            if s.config.is_production() {
                "; Secure"
            } else {
                ""
            }
        ));
    }
    if a.expired(&e) {
        finalize(&mut tx, &e, &a).await?;
        tx.commit().await?;
        return Err(err(33004, "已超时，系统已自动提交"));
    }
    let q = questions::all(&mut tx, e.id).await?;
    let mut saved = json!({});
    let mut revisions = json!({});
    let mut times = json!({});
    for r in answers(&mut tx, sid).await? {
        let key = r.question_id.to_string();
        saved[&key] = json!(r.user_answer);
        revisions[&key] = json!(r.revision);
        if r.time_spent_sec.is_some_and(|n| n > 0) {
            times[&key] = json!(r.time_spent_sec)
        }
    }
    tx.commit().await?;
    let payload = json!({
        "submission_token": issue(&s,&e,&a),
        "submission_id": sid,
        "started_at": iso(a.started_at),
        "deadline": maybe_iso(a.deadline(&e)),
        "server_now": iso(now()),
        "duration_min": e.duration_min,
        "name": a.name,
        "student_no": a.student_no,
        "questions": q.iter().map(|q|q.json(false)).collect::<Vec<_>>(),
        "saved_answers": saved,
        "saved_revisions": revisions,
        "saved_times": times
    });
    let mut response = crate::response::private_response(payload);
    if let Some(cookie) = cookie {
        response
            .headers_mut()
            .insert(header::SET_COOKIE, cookie.parse().map_err(internal)?);
    }
    Ok(response)
}
pub(super) async fn reset(_: AuthUser, State(s): State<App>, Path(sid): Path<i64>) -> Result {
    let mut tx = s.db.begin().await?;
    if locked(&mut tx, sid).await?.status != 0 {
        return Err(conflict("仅进行中的答卷可重置设备会话"));
    }
    sqlx::query("UPDATE exam_submissions SET session_nonce=NULL WHERE id=?")
        .bind(sid)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(ok(Value::Null))
}

pub(super) async fn save(
    State(s): State<App>,
    Path(token): Path<String>,
    Json(v): Json<Value>,
) -> Result {
    let ticket = required(&v, "submission_token", 2048)?;
    let qid = id(&v, "question_id")?;
    let value = text_field(&v, "user_answer", 20000)?;
    let rev = if v["revision"].is_null() {
        0
    } else {
        id(&v, "revision")?
    };
    if rev > 9_007_199_254_740_991 {
        return Err(invalid("答案版本超出范围"));
    }
    let spent = if v["time_spent_sec"].is_null() {
        None
    } else {
        Some(
            v["time_spent_sec"]
                .as_i64()
                .filter(|t| (0..=86400).contains(t))
                .ok_or_else(|| invalid("答题用时超出范围"))?,
        )
    };
    let (mut tx, e, a) = active(&s, &token, ticket, false).await?;
    if sqlx::query_scalar::<_, i64>("SELECT id FROM exam_questions WHERE id=? AND exam_id=?")
        .bind(qid)
        .bind(e.id)
        .fetch_optional(&mut *tx)
        .await?
        .is_none()
    {
        return Err(not_found());
    }
    let prev=sqlx::query_as::<_,(i64,Option<String>)>("SELECT revision,user_answer FROM exam_answers WHERE submission_id=? AND question_id=? FOR UPDATE").bind(a.id).bind(qid).fetch_optional(&mut *tx).await?;
    if let Some((old, answer)) = prev {
        if old > 0 && (rev < old || rev == old && value.is_some() && value != answer.as_deref()) {
            return Err(conflict("答案版本冲突，请重新进入考试核对答案"));
        }
    }
    sqlx::query(
        "INSERT INTO exam_answers(submission_id,question_id,revision,user_answer,time_spent_sec,
         score,auto_scored,needs_manual_review) VALUES(?,?,?,?,?,0,0,0) ON DUPLICATE KEY UPDATE
         revision=?,user_answer=COALESCE(?,user_answer),time_spent_sec=COALESCE(GREATEST(?,
         COALESCE(time_spent_sec,0)),time_spent_sec)",
    )
    .bind(a.id)
    .bind(qid)
    .bind(rev)
    .bind(value)
    .bind(spent)
    .bind(rev)
    .bind(value)
    .bind(spent)
    .execute(&mut *tx)
    .await?;
    let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM exam_answers WHERE submission_id=?")
        .bind(a.id)
        .fetch_one(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(ok(
        json!({"saved":true,"revision":rev,"answered":n,"deadline":maybe_iso(a.deadline(&e))}),
    ))
}

/// Callers hold the submission lock before reading answers. Score arithmetic is in cents.
async fn finalize(db: &mut Db, e: &Exam, a: &Submission) -> Result<Submission> {
    a.pending()?;
    let existing: HashMap<i64, Answer> = answers(db, a.id)
        .await?
        .into_iter()
        .map(|r| (r.question_id, r))
        .collect();
    let mut status = 2i8;
    let mut cents = 0i64;
    let mut marks = Vec::new();
    for q in questions::all(db, e.id).await? {
        let value = existing.get(&q.id).and_then(|r| r.user_answer.as_deref());
        let (auto, _, earned, manual) = q.judge(value);
        if manual {
            status = 1
        }
        let score = earned.parse::<f64>().map_err(internal)?;
        cents += (score * 100.).round() as i64;
        marks.push((q.id, score, auto, manual));
    }
    if cents > 999999 {
        return Err(conflict("成绩超过总分上限"));
    }
    // Insert unanswered questions and grade existing answers in bounded batches.
    for group in marks.chunks(250) {
        let mut query = sqlx::QueryBuilder::<sqlx::MySql>::new(
            "INSERT INTO exam_answers
             (submission_id,question_id,revision,score,
         auto_scored,needs_manual_review) ",
        );
        query.push_values(group, |mut row, &(qid, score, auto, manual)| {
            row.push_bind(a.id)
                .push_bind(qid)
                .push("0")
                .push_bind(score)
                .push_bind(auto)
                .push_bind(manual);
        });
        query
            .push(
                " AS upd ON DUPLICATE KEY UPDATE score=upd.score,auto_scored=upd.auto_scored,
              needs_manual_review=upd.needs_manual_review",
            )
            .build()
            .execute(&mut *db)
            .await?;
    }
    let affected = sqlx::query(
        "UPDATE exam_submissions SET submitted_at=UTC_TIMESTAMP(),status=?,total_score=?
         WHERE id=? AND status=0",
    )
    .bind(status)
    .bind(cents as f64 / 100.)
    .bind(a.id)
    .execute(&mut *db)
    .await?
    .rows_affected();
    if affected != 1 {
        return Err(err(33004, "答卷已提交"));
    }
    locked(db, a.id).await
}
pub(super) async fn submit(
    State(s): State<App>,
    Path(token): Path<String>,
    Json(v): Json<Value>,
) -> Result {
    let (mut tx, e, a) = active(&s, &token, required(&v, "submission_token", 2048)?, true).await?;
    let a = finalize(&mut tx, &e, &a).await?;
    tx.commit().await?;
    let mut out = a.summary();
    out["name"] = json!(a.name);
    out["student_no"] = json!(a.student_no);
    out["exam_id"] = json!(e.id);
    if std::env::var("NOTIFY_EXAM_SUBMIT").is_ok_and(|v| matches!(v.as_str(), "true" | "1" | "yes"))
    {
        let body = format!(
            "考试：{}\n考生：{} ({})\n得分：{}\n提交时间：{}",
            e.title,
            a.name,
            a.student_no,
            a.total_score,
            maybe_iso(a.submitted_at).unwrap_or_default()
        );
        tokio::spawn(async move {
            crate::operations::send_email("考试交卷通知", &body).await;
        });
    }
    Ok(ok(out))
}

async fn detailed(db: &mut Db, a: &Submission, admin: bool) -> Result<Value> {
    let questions = questions::all(db, a.exam_id).await?;
    let mut out = a.summary();
    out["name"] = json!(a.name);
    out["student_no"] = json!(a.student_no);
    if admin {
        out["exam_id"] = json!(a.exam_id)
    } else {
        out["max_score"] = json!(questions::sum(&questions))
    }
    let map: HashMap<_, _> = questions.into_iter().map(|q| (q.id, q)).collect();
    let mut items = Vec::new();
    for r in answers(db, a.id).await? {
        let q = map.get(&r.question_id).ok_or_else(not_found)?;
        let mut row = json!({
            "question_id": r.question_id,
            "order_no": q.order_no,
            "type": q.kind,
            "type_label": questions::label(q.kind),
            "stem": q.stem,
            "max_question_score": q.score,
            "score": r.score,
            "needs_manual_review": r.needs_manual_review,
            "reviewer_comment": r.reviewer_comment
        });
        if admin {
            row["id"] = json!(r.id);
            row["reference_answer"] = json!(q.answer);
            row["user_answer"] = json!(r.user_answer);
            row["auto_scored"] = json!(r.auto_scored);
            row["time_spent_sec"] = json!(r.time_spent_sec);
        } else {
            row["answered"] = json!(r.answered())
        }
        items.push(row);
    }
    out["answers"] = json!(items);
    Ok(out)
}
#[derive(Deserialize)]
pub(super) struct Identity {
    name: String,
    student_no: String,
}
pub(super) async fn result(
    State(s): State<App>,
    Path(token): Path<String>,
    Query(who): Query<Identity>,
) -> Result<Response> {
    let mut tx = s.db.begin().await?;
    let e = by_token(&mut tx, &token).await?;
    if e.status == 0 {
        return Err(not_found());
    }
    let mut a: Submission = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{SUB_SQL} WHERE s.exam_id=? AND p.student_no=? FOR UPDATE OF s"
    )))
    .bind(e.id)
    .bind(who.student_no.trim())
    .fetch_optional(&mut *tx)
    .await?
    .filter(|a: &Submission| a.name == who.name.trim())
    .ok_or_else(|| err(33002, "未找到匹配的考生或暂无可查询成绩"))?;
    if a.status == 0 {
        if !a.expired(&e) {
            return Err(conflict("答卷尚未提交，暂无成绩"));
        }
        a = finalize(&mut tx, &e, &a).await?;
    }
    let mut out = detailed(&mut tx, &a, false).await?;
    out["title"] = json!(e.title);
    tx.commit().await?;
    Ok(crate::response::private_response(out))
}
pub(super) async fn detail(_: AuthUser, State(s): State<App>, Path(sid): Path<i64>) -> Result {
    let mut tx = s.db.begin().await?;
    let a = locked(&mut tx, sid).await?;
    Ok(ok(detailed(&mut tx, &a, true).await?))
}
pub(super) async fn score(
    _: AuthUser,
    State(s): State<App>,
    Path(aid): Path<i64>,
    Json(v): Json<Value>,
) -> Result {
    let comment = text_field(&v, "comment", 2000)?;
    let value = bounded(&v["score"], 999.99)?;
    let mut tx = s.db.begin().await?;
    let (sid, max): (i64, f64) = sqlx::query_as(
        "SELECT a.submission_id,CAST(q.score AS DOUBLE) FROM exam_answers a JOIN exam_questions
         q ON q.id=a.question_id WHERE a.id=?",
    )
    .bind(aid)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(not_found)?;
    let a = locked(&mut tx, sid).await?;
    if a.status == 0 {
        return Err(conflict("答卷尚未提交，不能评分"));
    }
    if value > max {
        return Err(invalid(format!("分数不能超过该题满分 {max}")));
    }
    sqlx::query("UPDATE exam_answers SET score=?,reviewer_comment=?,needs_manual_review=0,auto_scored=0 WHERE id=?").bind(value).bind(comment).bind(aid).execute(&mut *tx).await?;
    sqlx::query(
        "UPDATE exam_submissions SET total_score=(SELECT SUM(score) FROM exam_answers WHERE
         submission_id=?),status=IF(EXISTS(SELECT 1 FROM exam_answers WHERE submission_id=? AND
         needs_manual_review=1),1,2) WHERE id=?",
    )
    .bind(sid)
    .bind(sid)
    .bind(sid)
    .execute(&mut *tx)
    .await?;
    let a = locked(&mut tx, sid).await?;
    tx.commit().await?;
    Ok(ok(a.summary()))
}
async fn page(s: App, eid: i64, raw: RawPageQuery, pending_only: bool) -> Result {
    let p = params(&raw)?;
    let mut db = s.db.acquire().await?;
    exam(&mut db, eid, false).await?;
    let pattern = format!("%{}%", p.keyword.as_deref().unwrap_or_default());
    let filter =
        "WHERE s.exam_id=? AND (?=0 OR s.status=1) AND (p.name LIKE ? OR p.student_no LIKE ?)";
    let total=sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT COUNT(*) FROM exam_submissions s JOIN exam_participants p ON p.id=s.participant_id {filter}"))).bind(eid).bind(pending_only).bind(&pattern).bind(&pattern).fetch_one(&mut *db).await?;
    let max_score = questions::sum(&questions::all(&mut db, eid).await?);
    let sql = SUB_SQL.replacen(
        "SELECT ",
        "SELECT (SELECT COUNT(*) FROM exam_answers a WHERE a.submission_id=s.id AND
         needs_manual_review=1) pending, ",
        1,
    );
    let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
        "{sql} {filter} ORDER BY s.id LIMIT ? OFFSET ?"
    )))
    .bind(eid)
    .bind(pending_only)
    .bind(&pattern)
    .bind(&pattern)
    .bind(p.limit())
    .bind(p.offset())
    .fetch_all(&mut *db)
    .await?;
    let mut items = Vec::new();
    for r in rows {
        let a = Submission::from_row(&r)?;
        let mut item = a.summary();
        item["pending_review_count"] = json!(r.try_get::<i64, _>("pending")?);
        item["max_score"] = json!(max_score);
        item["participant_id"] = json!(a.participant_id);
        item["name"] = json!(a.name);
        item["student_no"] = json!(a.student_no);
        items.push(item)
    }
    Ok(page_response(items, total, &p))
}
pub(super) async fn list(
    _: AuthUser,
    State(s): State<App>,
    Path(eid): Path<i64>,
    Query(raw): Query<RawPageQuery>,
) -> Result {
    page(s, eid, raw, false).await
}
pub(super) async fn pending(
    _: AuthUser,
    State(s): State<App>,
    Path(eid): Path<i64>,
    Query(raw): Query<RawPageQuery>,
) -> Result {
    page(s, eid, raw, true).await
}
pub(super) async fn settle(_: AuthUser, State(s): State<App>, Path(eid): Path<i64>) -> Result {
    let mut db = s.db.acquire().await?;
    exam(&mut db, eid, false).await?;
    drop(db);
    let ids: Vec<i64> = sqlx::query_scalar(
        "SELECT id FROM exam_submissions WHERE exam_id=? AND status=0 ORDER BY id",
    )
    .bind(eid)
    .fetch_all(&s.db)
    .await?;
    let (mut settled, mut skipped) = (0, 0);
    for sid in ids {
        let mut tx = s.db.begin().await?;
        let e = exam(&mut tx, eid, true).await?;
        let a = locked(&mut tx, sid).await?;
        if a.status != 0 || !a.expired(&e) {
            continue;
        }
        if finalize(&mut tx, &e, &a).await.is_ok() {
            tx.commit().await?;
            settled += 1
        } else {
            tx.rollback().await?;
            skipped += 1
        }
    }
    Ok(ok(json!({"settled":settled,"skipped":skipped})))
}
