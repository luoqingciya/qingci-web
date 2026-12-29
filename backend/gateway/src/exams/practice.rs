use super::questions::{Question, Q_SQL};
use super::*;

pub(super) async fn info(State(s): State<App>, Path(token): Path<String>) -> Result {
    let mut db = s.db.acquire().await?;
    let e = by_token(&mut db, &token).await?;
    e.opened(true)?;
    let total: f64 = sqlx::query_scalar(
        "SELECT CAST(COALESCE(SUM(score),0) AS DOUBLE) FROM exam_questions WHERE exam_id=?",
    )
    .bind(e.id)
    .fetch_one(&mut *db)
    .await?;
    Ok(ok(json!({
        "title": e.title,
        "token": e.token,
        "mode": e.mode,
        "mode_label": if e.mode==1{"刷题"}else{"考试"},
        "status": e.status,
        "duration_min": e.duration_min,
        "question_count": e.question_count,
        "total_score": total,
        "ended": e.ended()
    })))
}
async fn practice(db: &mut Db, token: &str) -> Result<Exam> {
    let e = by_token(db, token).await?;
    e.opened(false)?;
    if e.mode != 1 {
        return Err(conflict("仅刷题模式支持该操作"));
    }
    Ok(e)
}
pub(super) async fn questions(State(s): State<App>, Path(token): Path<String>) -> Result {
    let mut db = s.db.begin().await?;
    let eid = practice(&mut db, &token).await?.id;
    Ok(ok(questions::all(&mut db, eid)
        .await?
        .iter()
        .map(|q| q.json(false))
        .collect::<Vec<_>>()))
}
fn key(v: &str) -> Result<&str> {
    let v = v.trim();
    if !(8..=64).contains(&v.len()) || !v.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-') {
        return Err(invalid("learner_key 格式不正确"));
    }
    Ok(v)
}
pub(super) async fn check(
    State(s): State<App>,
    Path(token): Path<String>,
    Json(v): Json<Value>,
) -> Result {
    let mut tx = s.db.begin().await?;
    let e = practice(&mut tx, &token).await?;
    let q = questions::single(&mut tx, e.id, id(&v, "question_id")?).await?;
    let (auto, correct, score, review) = q.judge(text_field(&v, "user_answer", 20000)?);
    let mut out = json!({
        "question_id": q.id,
        "type": q.kind,
        "auto_scored": auto,
        "correct": correct,
        "score": score.parse::<f64>().map_err(internal)?,
        "needs_manual_review": review,
        "answer": q.answer,
        "analysis": q.analysis
    });
    if let Some(k) = text_field(&v, "learner_key", 64)?
        .map(str::trim)
        .filter(|k| !k.is_empty())
    {
        let k = key(k)?;
        if auto {
            out["wrongbook"] = record(&mut tx, q.id, k, correct.unwrap_or(false)).await?;
        }
    }
    tx.commit().await?;
    Ok(ok(out))
}
const DAYS: [i64; 5] = [1, 2, 4, 7, 15];
async fn record(db: &mut Db, qid: i64, k: &str, correct: bool) -> Result<Value> {
    let time = now();
    let (stage, count, next) = if correct {
        let prior = sqlx::query_as::<_, (i32, i32)>(
            "SELECT stage,wrong_count FROM wrong_questions
             WHERE question_id=? AND learner_key=? FOR UPDATE",
        )
        .bind(qid)
        .bind(k)
        .fetch_optional(&mut *db)
        .await?;
        let Some((previous, count)) = prior else {
            return Ok(json!({
                "recorded": false, "stage": null, "wrong_count": 0,
                "next_review_at": null, "mastered": false
            }));
        };
        let stage = previous.saturating_add(1);
        let next = DAYS
            .get(stage as usize)
            .map(|days| time + Duration::days(*days));
        sqlx::query(
            "UPDATE wrong_questions SET stage=?,last_correct_at=?,next_review_at=?,updated_at=?
         WHERE question_id=? AND learner_key=?",
        )
        .bind(stage)
        .bind(time)
        .bind(next)
        .bind(time)
        .bind(qid)
        .bind(k)
        .execute(&mut *db)
        .await?;
        (stage, count, next)
    } else {
        let next = time + Duration::days(DAYS[0]);
        sqlx::query(
            "INSERT INTO wrong_questions(question_id,learner_key,wrong_count,stage,next_review_at,
         last_wrong_at,created_at,updated_at) VALUES(?,?,1,0,?,?,?,?) ON DUPLICATE KEY UPDATE
         wrong_count=wrong_count+1,stage=0,next_review_at=?,last_wrong_at=?,updated_at=?",
        )
        .bind(qid)
        .bind(k)
        .bind(next)
        .bind(time)
        .bind(time)
        .bind(time)
        .bind(next)
        .bind(time)
        .bind(time)
        .execute(&mut *db)
        .await?;
        let count = sqlx::query_scalar(
            "SELECT wrong_count FROM wrong_questions WHERE question_id=? AND learner_key=?",
        )
        .bind(qid)
        .bind(k)
        .fetch_one(&mut *db)
        .await?;
        (0, count, Some(next))
    };
    Ok(
        json!({"recorded":true,"stage":stage,"wrong_count":count,"next_review_at":maybe_iso(next),"mastered":next.is_none()}),
    )
}
#[derive(Deserialize)]
pub(super) struct Key {
    learner_key: String,
}
pub(super) async fn wrongbook(State(s): State<App>, Query(raw): Query<Key>) -> Result {
    let rows = sqlx::query(
        "SELECT q.id,q.exam_id,q.order_no,q.type kind,q.stem,q.options,NULL answer,NULL analysis,
         NULL knowledge_tags,CAST(q.score AS DOUBLE) score,w.stage,w.wrong_count,w.next_review_at,
         w.last_wrong_at,e.title FROM wrong_questions w JOIN exam_questions q ON
         w.question_id=q.id JOIN exams e ON q.exam_id=e.id WHERE w.learner_key=? AND e.deleted_at
         IS NULL AND e.mode=1 ORDER BY w.next_review_at,w.id",
    )
    .bind(key(&raw.learner_key)?)
    .fetch_all(&s.db)
    .await?;
    let (mut due, mut upcoming, mut mastered) = (Vec::new(), Vec::new(), Vec::new());
    let time = now();
    for row in rows {
        let q = Question::from_row(&row)?;
        let next = row.try_get::<Option<Time>, _>("next_review_at")?;
        let item = json!({
            "question_id": q.id,
            "exam_id": q.exam_id,
            "exam_title": row.try_get::<String,_>("title")?,
            "type": q.kind,
            "type_label": questions::label(q.kind),
            "stem": q.stem,
            "options": q.json(false)["options"],
            "score": q.score,
            "wrong_count": row.try_get::<i32,_>("wrong_count")?,
            "stage": row.try_get::<i32,_>("stage")?,
            "next_review_at": maybe_iso(next),
            "last_wrong_at": iso(row.try_get("last_wrong_at")?)
        });
        match next {
            None => mastered.push(item),
            Some(t) if t <= time => due.push(item),
            Some(_) => upcoming.push(item),
        }
    }
    Ok(ok(json!({
        "counts": {"due":due.len(),
        "upcoming": upcoming.len(),
        "mastered": mastered.len()},
        "due": due,
        "upcoming": upcoming,
        "mastered": mastered
    })))
}
async fn owned(db: &mut Db, qid: i64, k: &str, lock: bool) -> Result<Question> {
    let lock = if lock { "FOR UPDATE" } else { "" };
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{Q_SQL} JOIN exams e ON e.id=q.exam_id JOIN wrong_questions w ON q.id=w.question_id
         WHERE q.id=? AND w.learner_key=? AND e.mode=1 AND e.deleted_at IS NULL {lock}"
    )))
    .bind(qid)
    .bind(k)
    .fetch_optional(db)
    .await?
    .ok_or_else(not_found)
}
pub(super) async fn review(State(s): State<App>, Json(v): Json<Value>) -> Result {
    let k = key(required(&v, "learner_key", 64)?)?;
    let mut tx = s.db.begin().await?;
    let q = owned(&mut tx, id(&v, "question_id")?, k, true).await?;
    let (_, correct, _, manual) = q.judge(text_field(&v, "user_answer", 20000)?);
    let passed = if q.kind <= 3 {
        correct.unwrap_or(false)
    } else {
        v["passed"]
            .as_bool()
            .ok_or_else(|| invalid("请对照解析后标记是否答对"))?
    };
    let mut out = record(&mut tx, q.id, k, passed).await?;
    tx.commit().await?;
    out["question_id"] = json!(q.id);
    out["correct"] = json!(passed);
    out["needs_manual_review"] = json!(manual);
    out["answer"] = json!(q.answer);
    out["analysis"] = json!(q.analysis);
    Ok(ok(out))
}
pub(super) async fn solution(
    State(s): State<App>,
    Path(qid): Path<i64>,
    Query(raw): Query<Key>,
) -> Result {
    let mut db = s.db.acquire().await?;
    let q = owned(&mut db, qid, key(&raw.learner_key)?, false).await?;
    Ok(ok(
        json!({"question_id":qid,"type":q.kind,"answer":q.answer,"analysis":q.analysis}),
    ))
}
pub(super) async fn remove(
    State(s): State<App>,
    Path(qid): Path<i64>,
    Query(raw): Query<Key>,
) -> Result {
    if sqlx::query("DELETE FROM wrong_questions WHERE question_id=? AND learner_key=?")
        .bind(qid)
        .bind(key(&raw.learner_key)?)
        .execute(&s.db)
        .await?
        .rows_affected()
        == 0
    {
        return Err(not_found());
    }
    Ok(ok(Value::Null))
}
