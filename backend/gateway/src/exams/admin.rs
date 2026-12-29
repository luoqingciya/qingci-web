use super::*;
use crate::crypto::random_code;
use std::path::PathBuf;

#[derive(Deserialize)]
pub(super) struct List {
    group: Option<String>,
    #[serde(flatten)]
    page: RawPageQuery,
}
pub(super) async fn list(_: AuthUser, State(s): State<App>, Query(raw): Query<List>) -> Result {
    let p = params(&raw.page)?;
    let cond = match raw.group.as_deref() {
        Some("trash") => "deleted_at IS NOT NULL",
        Some("archived") => "deleted_at IS NULL AND archived=1",
        _ => "deleted_at IS NULL AND archived=0",
    };
    let sort = match p.sort_by.as_deref() {
        Some("id") => "id",
        Some("title") => "title",
        _ => "created_at",
    };
    let dir = if p.order_desc { "DESC" } else { "ASC" };
    let filter = format!("WHERE {cond} AND title LIKE ?");
    let pattern = format!("%{}%", p.keyword.as_deref().unwrap_or_default());
    let total = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT COUNT(*) FROM exams {filter}"
    )))
    .bind(&pattern)
    .fetch_one(&s.db)
    .await?;
    let rows: Vec<Exam> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{EXAM_SQL} {filter} ORDER BY {sort} {dir},id {dir} LIMIT ? OFFSET ?"
    )))
    .bind(pattern)
    .bind(p.limit())
    .bind(p.offset())
    .fetch_all(&s.db)
    .await?;
    Ok(page_response(
        rows.iter().map(Exam::payload).collect(),
        total,
        &p,
    ))
}
fn mapped(e: sqlx::Error) -> Error {
    if e.as_database_error()
        .is_some_and(|e| e.is_unique_violation())
    {
        err(33005, "考试 token 已被占用")
    } else {
        e.into()
    }
}
struct Form<'a> {
    title: &'a str,
    mode: i64,
    status: i64,
    duration: Option<i64>,
    start: Option<Time>,
    end: Option<Time>,
    pass: Option<f64>,
}
fn validate(v: &Value) -> Result<Form<'_>> {
    let number = |field: &str, min, max, default| -> Result<i64> {
        v.get(field).map_or(Ok(default), |x| {
            x.as_i64()
                .filter(|n| (min..=max).contains(n))
                .ok_or_else(|| invalid(format!("{field} 超出范围")))
        })
    };
    Ok(Form {
        title: required(v, "title", 255)?,
        mode: number("mode", 1, 2, 1)?,
        status: number("status", 0, 2, 0)?,
        duration: (!v["duration_min"].is_null())
            .then(|| number("duration_min", 1, 1440, 1))
            .transpose()?,
        start: date(&v["start_at"])?,
        end: date(&v["end_at"])?,
        pass: (!v["pass_score"].is_null())
            .then(|| bounded(&v["pass_score"], 9999.99))
            .transpose()?,
    })
}
pub(super) async fn create(
    _: AuthUser,
    State(s): State<App>,
    Json(v): Json<Value>,
) -> Result<(StatusCode, Json<Value>)> {
    let form = validate(&v)?;
    let token = text_field(&v, "token", 32)?
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(String::from)
        .unwrap_or_else(|| random_code(20));
    if !(8..=32).contains(&token.len())
        || !token
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
    {
        return Err(invalid(
            "token 只能包含字母、数字、下划线与连字符，长度 8–32",
        ));
    }
    let mut db = s.db.acquire().await?;
    let id = sqlx::query(
        "INSERT INTO exams (title,token,mode,duration_min,start_at,end_at,status,pass_score,
         archived,created_at) VALUES(?,?,?,?,?,?,?,?,0,UTC_TIMESTAMP())",
    )
    .bind(form.title)
    .bind(token)
    .bind(form.mode)
    .bind(form.duration)
    .bind(form.start)
    .bind(form.end)
    .bind(form.status)
    .bind(form.pass)
    .execute(&mut *db)
    .await
    .map_err(mapped)?
    .last_insert_id() as i64;
    Ok((
        StatusCode::CREATED,
        ok(exam(&mut db, id, false).await?.payload()),
    ))
}
pub(super) async fn show(_: AuthUser, State(s): State<App>, Path(eid): Path<i64>) -> Result {
    let mut db = s.db.acquire().await?;
    Ok(ok(exam(&mut db, eid, false).await?.payload()))
}
pub(super) async fn edit(
    _: AuthUser,
    State(s): State<App>,
    Path(eid): Path<i64>,
    Json(v): Json<Value>,
) -> Result {
    let mut tx = s.db.begin().await?;
    let mut old = exam(&mut tx, eid, true).await?.payload();
    old.as_object_mut()
        .ok_or_else(|| internal("invalid exam payload"))?
        .extend(v.as_object().ok_or_else(|| invalid("需要对象"))?.clone());
    let f = validate(&old)?;
    sqlx::query(
        "UPDATE exams SET title=?,mode=?,duration_min=?,start_at=?,end_at=?,status=?,pass_score=?
         WHERE id=?",
    )
    .bind(f.title)
    .bind(f.mode)
    .bind(f.duration)
    .bind(f.start)
    .bind(f.end)
    .bind(f.status)
    .bind(f.pass)
    .bind(eid)
    .execute(&mut *tx)
    .await?;
    let e = exam(&mut tx, eid, false).await?;
    tx.commit().await?;
    crate::indexer::schedule_questions(s);
    Ok(ok(e.payload()))
}
pub(super) async fn archive(
    _: AuthUser,
    State(s): State<App>,
    Path(eid): Path<i64>,
    Json(v): Json<Value>,
) -> Result {
    let archive = v["archived"].as_bool().unwrap_or(true);
    let mut tx = s.db.begin().await?;
    if exam(&mut tx, eid, true).await?.status == 1 && archive {
        return Err(conflict("进行中的考试不能归档，请先结束"));
    }
    sqlx::query("UPDATE exams SET archived=?,archived_at=? WHERE id=?")
        .bind(archive)
        .bind(archive.then(now))
        .bind(eid)
        .execute(&mut *tx)
        .await?;
    let e = exam(&mut tx, eid, false).await?;
    tx.commit().await?;
    Ok(ok(e.payload()))
}
pub(super) async fn regenerate(_: AuthUser, State(s): State<App>, Path(eid): Path<i64>) -> Result {
    let t = random_code(20);
    if sqlx::query("UPDATE exams SET token=? WHERE id=? AND deleted_at IS NULL")
        .bind(&t)
        .bind(eid)
        .execute(&s.db)
        .await
        .map_err(mapped)?
        .rows_affected()
        == 0
    {
        return Err(not_found());
    }
    Ok(ok(json!({"token":t})))
}
pub(super) async fn restore(_: AuthUser, State(s): State<App>, Path(eid): Path<i64>) -> Result {
    let mut tx = s.db.begin().await?;
    if sqlx::query("UPDATE exams SET deleted_at=NULL WHERE id=? AND deleted_at IS NOT NULL")
        .bind(eid)
        .execute(&mut *tx)
        .await?
        .rows_affected()
        == 0
    {
        return Err(not_found());
    }
    let e = exam(&mut tx, eid, false).await?;
    tx.commit().await?;
    crate::indexer::schedule_questions(s);
    Ok(ok(e.payload()))
}
#[derive(Deserialize)]
pub(super) struct Confirm {
    #[serde(default)]
    confirm: bool,
}
pub(super) async fn trash(
    _: AuthUser,
    State(s): State<App>,
    Path(eid): Path<i64>,
    Query(raw): Query<Confirm>,
) -> Result {
    let mut tx = s.db.begin().await?;
    if exam(&mut tx, eid, true).await?.status == 1 {
        return Err(conflict("进行中的考试不能删除，请先结束"));
    }
    let pending: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM exam_submissions WHERE exam_id=? AND status=1")
            .bind(eid)
            .fetch_one(&mut *tx)
            .await?;
    if pending > 0 && !raw.confirm {
        return Err(err(
            33007,
            format!("有 {pending} 份答卷待评判，删除后需从回收站还原才能继续评判"),
        )
        .with_detail(json!({"pending_reviews":pending})));
    }
    sqlx::query("UPDATE exams SET deleted_at=UTC_TIMESTAMP() WHERE id=?")
        .bind(eid)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    crate::indexer::schedule_questions(s);
    Ok(ok(json!({"deleted":true,"pending_reviews":pending})))
}
fn files(root: PathBuf, eid: i64, delete: bool) -> Result<usize> {
    let path = root.join("proctor").join(eid.to_string());
    if !path.try_exists().map_err(internal)? {
        return Ok(0);
    }
    let allowed = root
        .canonicalize()
        .map_err(internal)?
        .join("proctor")
        .join(eid.to_string());
    if path.canonicalize().map_err(internal)? != allowed {
        return Err(invalid("抓拍目录无效"));
    }
    fn count(dir: &std::path::Path) -> std::io::Result<usize> {
        let mut n = 0;
        for item in dir.read_dir()? {
            let f = item?;
            let kind = f.file_type()?;
            if kind.is_dir() {
                n += count(&f.path())?
            } else if kind.is_file() {
                n += 1
            }
        }
        Ok(n)
    }
    let n = count(&allowed).map_err(internal)?;
    if delete {
        std::fs::remove_dir_all(allowed).map_err(internal)?
    }
    Ok(n)
}
async fn preview_data(s: &App, db: &mut Db, eid: i64) -> Result<Value> {
    let e: Exam = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{EXAM_SQL} WHERE id=? FOR UPDATE"
    )))
    .bind(eid)
    .fetch_optional(&mut *db)
    .await?
    .ok_or_else(not_found)?;
    if e.deleted_at.is_none() {
        return Err(conflict("请先移入回收站，再执行彻底删除"));
    }
    if e.status == 1 {
        return Err(conflict("请先结束考试"));
    }
    let mut payload = json!({"title":e.title,"questions":e.question_count});
    for (key, from) in [
        ("participants", "exam_participants"),
        ("submissions", "exam_submissions"),
        (
            "answers",
            "exam_answers a JOIN exam_submissions s ON a.submission_id=s.id",
        ),
        (
            "proctor_events",
            "proctor_events p JOIN exam_submissions s ON p.submission_id=s.id",
        ),
        (
            "proctor_snapshots",
            "proctor_snapshots p JOIN exam_submissions s ON p.submission_id=s.id",
        ),
    ] {
        payload[key] = json!(
            sqlx::query_scalar::<_, i64>(sqlx::AssertSqlSafe(format!(
                "SELECT COUNT(*) FROM {from} WHERE exam_id=?"
            )))
            .bind(eid)
            .fetch_one(&mut *db)
            .await?
        );
    }
    let root = s.config.upload_dir.clone();
    payload["snapshot_files"] = json!(tokio::task::spawn_blocking(move || files(root, eid, false))
        .await
        .map_err(internal)??);
    Ok(payload)
}
pub(super) async fn preview(_: AuthUser, State(s): State<App>, Path(eid): Path<i64>) -> Result {
    let mut tx = s.db.begin().await?;
    Ok(ok(preview_data(&s, &mut tx, eid).await?))
}
pub(super) async fn purge(
    _: AuthUser,
    State(s): State<App>,
    Path(eid): Path<i64>,
    Json(v): Json<Value>,
) -> Result {
    let mut tx = s.db.begin().await?;
    let mut info = preview_data(&s, &mut tx, eid).await?;
    if required(&v, "title", 255)? != info["title"] {
        return Err(invalid("输入的考试标题不一致，已取消彻底删除"));
    }
    sqlx::query("DELETE FROM exams WHERE id=?")
        .bind(eid)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    let root = s.config.upload_dir.clone();
    crate::indexer::schedule_questions(s);
    info["removed_files"] = json!(tokio::task::spawn_blocking(move || files(root, eid, true))
        .await
        .map_err(internal)??);
    info["purged"] = json!(true);
    Ok(ok(info))
}
