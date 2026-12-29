use super::*;
use qingci_accel::{exporter, grading, importers};
pub(super) const Q_SQL: &str =
    "SELECT q.id,q.exam_id,q.order_no,q.type kind,q.stem,q.options,q.answer,q.analysis,
         q.knowledge_tags,CAST(q.score AS DOUBLE) AS score FROM exam_questions q";
#[derive(FromRow, Debug)]
pub(super) struct Question {
    pub id: i64,
    pub exam_id: i64,
    pub order_no: i32,
    pub kind: i8,
    pub stem: String,
    pub options: Option<Value>,
    pub answer: Option<String>,
    pub analysis: Option<String>,
    pub knowledge_tags: Option<Value>,
    pub score: f64,
}
pub(super) fn label(kind: i8) -> &'static str {
    ["未知", "单选", "多选", "判断", "填空", "代码", "简答"]
        .get(kind as usize)
        .copied()
        .unwrap_or("未知")
}
impl Question {
    pub fn json(&self, answers: bool) -> Value {
        let mut v = json!({
            "id": self.id,
            "order_no": self.order_no,
            "type": self.kind,
            "type_label": label(self.kind),
            "stem": self.stem,
            "options": self.options.as_ref().and_then(Value::as_array).cloned().unwrap_or_default(),
            "score": self.score,
            "knowledge_tags": self.knowledge_tags.as_ref().and_then(Value::as_array).cloned().unwrap_or_default()
        });
        if answers {
            v["answer"] = json!(self.answer);
            v["analysis"] = json!(self.analysis)
        }
        v
    }
    pub fn judge(&self, answer: Option<&str>) -> grading::JudgeTuple {
        grading::judge_answer_core(
            self.kind as i32,
            self.answer.as_deref(),
            Some(&self.score.to_string()),
            answer,
        )
    }
}
pub(super) async fn all(db: &mut Db, eid: i64) -> Result<Vec<Question>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{Q_SQL} WHERE q.exam_id=? ORDER BY q.order_no,q.id"
    )))
    .bind(eid)
    .fetch_all(db)
    .await?)
}
pub(super) async fn single(db: &mut Db, eid: i64, qid: i64) -> Result<Question> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{Q_SQL} WHERE q.exam_id=? AND q.id=?"
    )))
    .bind(eid)
    .bind(qid)
    .fetch_optional(db)
    .await?
    .ok_or_else(not_found)
}
pub(super) fn sum(q: &[Question]) -> f64 {
    q.iter()
        .map(|row| (row.score * 100.).round() as i64)
        .sum::<i64>() as f64
        / 100.
}
fn validate(v: &Value, order: i32) -> std::result::Result<Question, String> {
    let kind = v["type"]
        .as_i64()
        .filter(|k| (1..=6).contains(k))
        .ok_or("题型不正确")? as i8;
    let stem = v["stem"]
        .as_str()
        .map(str::trim)
        .filter(|t| !t.is_empty() && t.len() <= 65535)
        .ok_or("题干不能为空或超过限制")?
        .to_owned();
    let options = v.get("options").map_or(Ok(Vec::new()), |x| {
        x.as_array()
            .filter(|items| items.len() <= 8)
            .cloned()
            .ok_or("最多 8 个选项")
    })?;
    let mut keys = Vec::new();
    for option in &options {
        keys.push(
            required(option, "key", 8)
                .map_err(|_| "选项格式错误")?
                .to_ascii_uppercase(),
        );
        required(option, "text", 2000).map_err(|_| "选项内容错误")?;
    }
    let field = |key| -> std::result::Result<Option<String>, String> {
        if v[key].is_null() {
            return Ok(None);
        }
        if v[key].is_number() {
            return Ok(Some(v[key].to_string()));
        }
        v[key]
            .as_str()
            .filter(|x| x.len() <= 65535)
            .map(|v| Some(v.to_owned()))
            .ok_or_else(|| "答案或解析格式错误".into())
    };
    let answer = field("answer")?;
    let t = answer.as_deref().unwrap_or_default().trim();
    if matches!(kind, 1 | 2) {
        if keys.len() < 2 {
            return Err("选择题至少需要 2 个选项".into());
        }
        let letters = t
            .chars()
            .filter(char::is_ascii_alphabetic)
            .collect::<Vec<_>>();
        if letters.is_empty() {
            return Err("选择题必须提供答案".into());
        }
        if letters
            .iter()
            .any(|c| !keys.contains(&c.to_ascii_uppercase().to_string()))
        {
            return Err("答案不在选项里".into());
        }
    } else if kind == 3
        && !matches!(
            grading::normalize_judge_answer_core(t).as_str(),
            "对" | "错"
        )
    {
        return Err("判断题答案应为 对/错（或 true/false、是/否）".into());
    }
    let tags = v.get("knowledge_tags").map_or(Ok(vec![]), |x| {
        x.as_array()
            .filter(|a| a.len() <= 20 && a.iter().all(Value::is_string))
            .cloned()
            .ok_or("知识点格式错误")
    })?;
    let order_no = if v["order_no"].is_null() {
        order
    } else {
        v["order_no"]
            .as_i64()
            .and_then(|n| n.try_into().ok())
            .ok_or("题号错误")?
    };
    let score = bounded(v.get("score").unwrap_or(&json!(0)), 999.99).map_err(|_| "分数超出限制")?;
    Ok(Question {
        id: 0,
        exam_id: 0,
        kind,
        stem,
        order_no,
        options: Some(json!(options)),
        answer,
        analysis: field("analysis")?,
        knowledge_tags: Some(json!(tags)),
        score,
    })
}
pub(super) async fn list(_: AuthUser, State(s): State<App>, Path(eid): Path<i64>) -> Result {
    let mut db = s.db.acquire().await?;
    exam(&mut db, eid, false).await?;
    Ok(ok(all(&mut db, eid)
        .await?
        .iter()
        .map(|q| q.json(true))
        .collect::<Vec<_>>()))
}
async fn insert(s: App, eid: i64, rows: &[Value], replace: bool, one: bool, file: bool) -> Result {
    if rows.is_empty() || rows.len() > 500 {
        return Err(if file {
            err(33008, "单次应导入 1–500 道题")
        } else {
            invalid("单次应导入 1–500 道题")
        });
    }
    let mut tx = s.db.begin().await?;
    let e = exam(&mut tx, eid, true).await?;
    if replace {
        ensure_no_attempts(&mut tx, eid).await?;
        sqlx::query("DELETE FROM exam_questions WHERE exam_id=?")
            .bind(eid)
            .execute(&mut *tx)
            .await?;
    }
    let base: i32 =
        sqlx::query_scalar("SELECT COALESCE(MAX(order_no),0) FROM exam_questions WHERE exam_id=?")
            .bind(eid)
            .fetch_one(&mut *tx)
            .await?;
    let total = if replace { 0 } else { e.question_count } + rows.len() as i64;
    let mut response = json!({"imported":rows.len(),"total":total});
    let mut questions = Vec::with_capacity(rows.len());
    for (i, v) in rows.iter().enumerate() {
        let order = base
            .checked_add(1 + i as i32)
            .ok_or_else(|| invalid("题号超限"))?;
        let q = validate(v, order).map_err(|m| {
            if file {
                let label = v["_row"]
                    .as_i64()
                    .map(|n| format!("第 {n} 行"))
                    .unwrap_or_else(|| format!("第 {} 项", i + 1));
                err(33008, format!("{label} 校验失败：{m}"))
            } else {
                invalid(m)
            }
        })?;
        questions.push(q);
    }
    for group in questions.chunks_mut(50) {
        let mut query = sqlx::QueryBuilder::<sqlx::MySql>::new(
            "INSERT INTO exam_questions
             (exam_id,order_no,type,stem,options,answer,
         analysis,knowledge_tags,score,created_at) ",
        );
        query.push_values(group.iter(), |mut row, q| {
            row.push_bind(eid)
                .push_bind(q.order_no)
                .push_bind(q.kind)
                .push_bind(&q.stem)
                .push_bind(&q.options)
                .push_bind(&q.answer)
                .push_bind(&q.analysis)
                .push_bind(&q.knowledge_tags)
                .push_bind(q.score)
                .push("UTC_TIMESTAMP()");
        });
        let r = query.build().execute(&mut *tx).await?;
        if one {
            let q = &mut group[0];
            q.id = r.last_insert_id() as i64;
            response = q.json(true)
        }
    }
    tx.commit().await?;
    crate::indexer::schedule_questions(s);
    Ok(ok(response))
}
pub(super) async fn add(
    _: AuthUser,
    State(s): State<App>,
    Path(eid): Path<i64>,
    Json(v): Json<Value>,
) -> Result {
    insert(s, eid, &[v], false, true, false).await
}
pub(super) async fn import(
    _: AuthUser,
    State(s): State<App>,
    Path(eid): Path<i64>,
    Json(v): Json<Value>,
) -> Result {
    insert(
        s,
        eid,
        v["questions"]
            .as_array()
            .ok_or_else(|| invalid("题目格式错误"))?,
        v["replace"].as_bool() == Some(true),
        false,
        false,
    )
    .await
}
pub(super) async fn edit(
    _: AuthUser,
    State(s): State<App>,
    Path((eid, qid)): Path<(i64, i64)>,
    Json(v): Json<Value>,
) -> Result {
    let mut tx = s.db.begin().await?;
    exam(&mut tx, eid, true).await?;
    let prev = single(&mut tx, eid, qid).await?;
    let mut q = validate(&v, prev.order_no).map_err(invalid)?;
    if prev.kind != q.kind
        || prev.score != q.score
        || prev.answer.as_deref().unwrap_or_default().trim()
            != q.answer.as_deref().unwrap_or_default().trim()
    {
        ensure_no_attempts(&mut tx, eid).await?
    }
    q.id = qid;
    sqlx::query(
        "UPDATE exam_questions SET order_no=?,type=?,stem=?,options=?,answer=?,analysis=?,
         knowledge_tags=?,score=? WHERE id=? AND exam_id=?",
    )
    .bind(q.order_no)
    .bind(q.kind)
    .bind(&q.stem)
    .bind(&q.options)
    .bind(&q.answer)
    .bind(&q.analysis)
    .bind(&q.knowledge_tags)
    .bind(q.score)
    .bind(qid)
    .bind(eid)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    crate::indexer::schedule_questions(s);
    Ok(ok(q.json(true)))
}
pub(super) async fn remove(
    _: AuthUser,
    State(s): State<App>,
    Path((eid, qid)): Path<(i64, i64)>,
) -> Result {
    let mut tx = s.db.begin().await?;
    exam(&mut tx, eid, true).await?;
    ensure_no_attempts(&mut tx, eid).await?;
    if sqlx::query("DELETE FROM exam_questions WHERE id=? AND exam_id=?")
        .bind(qid)
        .bind(eid)
        .execute(&mut *tx)
        .await?
        .rows_affected()
        == 0
    {
        return Err(not_found());
    }
    tx.commit().await?;
    crate::indexer::schedule_questions(s);
    Ok(ok(Value::Null))
}

#[derive(Deserialize)]
pub(super) struct Replace {
    #[serde(default)]
    replace: bool,
}
async fn parse(mut form: Multipart, people: bool) -> Result<Vec<Value>> {
    while let Some(field) = form
        .next_field()
        .await
        .map_err(|_| invalid("上传文件格式错误"))?
    {
        if field.name() != Some("file") {
            continue;
        }
        let name = field.file_name().unwrap_or_default().to_ascii_lowercase();
        let data = field
            .bytes()
            .await
            .map_err(|_| invalid("上传文件读取失败"))?;
        if data.len() > 10 * 1024 * 1024 {
            return Err(invalid("文件超过 10 MiB"));
        }
        return tokio::task::spawn_blocking(move || {
            const MAX: u64 = 64 * 1024 * 1024;
            let raw = match (people, name.rsplit('.').next()) {
                (true, Some("csv")) => importers::parse_participants_from_csv_core(&data, 5000),
                (true, Some("xlsx")) => {
                    importers::parse_participants_from_xlsx_core(&data, MAX, 5000)
                }
                (false, Some("json")) => importers::parse_questions_from_json_core(&data, 500),
                (false, Some("xlsx")) => importers::parse_questions_from_xlsx_core(&data, MAX, 500),
                _ => {
                    return Err(err(
                        33008,
                        "不支持该文件格式，请使用 .xlsx、题目 .json 或名单 .csv",
                    ))
                }
            }
            .map_err(|m| {
                let v = serde_json::from_str::<Value>(&m).unwrap_or_default();
                err(33008, v["message"].as_str().unwrap_or(&m)).with_detail(v["detail"].clone())
            })?;
            serde_json::from_str(&raw).map_err(internal)
        })
        .await
        .map_err(internal)?;
    }
    Err(invalid("请选择文件"))
}
pub(super) async fn import_file(
    _: AuthUser,
    State(s): State<App>,
    Path(eid): Path<i64>,
    Query(r): Query<Replace>,
    body: Multipart,
) -> Result {
    insert(s, eid, &parse(body, false).await?, r.replace, false, true).await
}

pub(super) async fn roster(
    _: AuthUser,
    State(s): State<App>,
    Path(eid): Path<i64>,
    Query(r): Query<Replace>,
    body: Multipart,
) -> Result {
    let rows = parse(body, true).await?;
    if rows.is_empty() {
        return Err(err(33008, "没有考生"));
    }
    let mut tx = s.db.begin().await?;
    exam(&mut tx, eid, true).await?;
    if r.replace {
        ensure_no_attempts(&mut tx, eid).await?;
        sqlx::query("DELETE FROM exam_participants WHERE exam_id=?")
            .bind(eid)
            .execute(&mut *tx)
            .await?;
    }
    let count = "SELECT COUNT(*) FROM exam_participants WHERE exam_id=?";
    let before: i64 = sqlx::query_scalar(count)
        .bind(eid)
        .fetch_one(&mut *tx)
        .await?;
    for group in rows.chunks(250) {
        let mut b = sqlx::QueryBuilder::<sqlx::MySql>::new(
            "INSERT INTO exam_participants (exam_id,name,student_no,created_at) ",
        );
        b.push_values(group, |mut r, v| {
            r.push_bind(eid)
                .push_bind(v["name"].as_str())
                .push_bind(v["student_no"].as_str())
                .push("UTC_TIMESTAMP()");
        });
        b.push(" ON DUPLICATE KEY UPDATE student_no=student_no")
            .build()
            .execute(&mut *tx)
            .await?;
    }
    let total: i64 = sqlx::query_scalar(count)
        .bind(eid)
        .fetch_one(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(ok(
        json!({"imported":total-before,"skipped":rows.len() as i64-total+before,"total":total}),
    ))
}
pub(super) async fn participants(
    _: AuthUser,
    State(s): State<App>,
    Path(eid): Path<i64>,
    Query(raw): Query<RawPageQuery>,
) -> Result {
    let p = params(&raw)?;
    let kw = format!("%{}%", p.keyword.as_deref().unwrap_or_default());
    let mut db = s.db.acquire().await?;
    exam(&mut db, eid, false).await?;
    let filter="FROM exam_participants p LEFT JOIN exam_submissions s ON s.exam_id=p.exam_id AND s.participant_id=p.id WHERE p.exam_id=? AND (p.name LIKE ? OR p.student_no LIKE ?)";
    let total = sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT COUNT(*) {filter}")))
        .bind(eid)
        .bind(&kw)
        .bind(&kw)
        .fetch_one(&mut *db)
        .await?;
    let items =
        sqlx::query_as::<_, (i64, String, String, Option<i8>)>(sqlx::AssertSqlSafe(format!(
        "SELECT p.id,p.name,p.student_no,s.status {filter} ORDER BY p.student_no LIMIT ? OFFSET ?"
    )))
        .bind(eid)
        .bind(&kw)
        .bind(&kw)
        .bind(p.limit())
        .bind(p.offset())
        .fetch_all(&mut *db)
        .await?;
    Ok(page_response(items.into_iter().map(|(id,name,no,status)|json!({"id":id,"name":name,"student_no":no,"has_submission":status.is_some(),"submission_status":status})).collect(),total,&p))
}
pub(super) async fn remove_participant(
    _: AuthUser,
    State(s): State<App>,
    Path((eid, pid)): Path<(i64, i64)>,
) -> Result {
    let mut tx = s.db.begin().await?;
    exam(&mut tx, eid, true).await?;
    if sqlx::query_scalar::<_, i64>(
        "SELECT id FROM exam_submissions WHERE exam_id=? AND participant_id=?",
    )
    .bind(eid)
    .bind(pid)
    .fetch_optional(&mut *tx)
    .await?
    .is_some()
    {
        return Err(conflict("该考生已有答卷记录，不能删除名单"));
    }
    if sqlx::query("DELETE FROM exam_participants WHERE id=? AND exam_id=?")
        .bind(pid)
        .bind(eid)
        .execute(&mut *tx)
        .await?
        .rows_affected()
        == 0
    {
        return Err(err(33002, "考生不在名单"));
    }
    tx.commit().await?;
    Ok(ok(Value::Null))
}

pub(super) const XLSX: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";
pub(super) fn download(mime: &str, name: &str, bytes: Vec<u8>) -> Response {
    let encoded = percent_encoding::utf8_percent_encode(name, percent_encoding::NON_ALPHANUMERIC);
    let disp = if name.is_ascii()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || ".-_".contains(c))
    {
        format!("attachment; filename=\"{name}\"")
    } else {
        format!("attachment; filename*=UTF-8''{encoded}")
    };
    (
        [
            (header::CONTENT_TYPE, mime),
            (header::CONTENT_DISPOSITION, &disp),
            (header::CACHE_CONTROL, "private, no-store"),
        ],
        bytes,
    )
        .into_response()
}
pub(super) async fn json_template(_: AuthUser) -> Response {
    download(
        "application/json",
        "questions-template.json",
        json!({
            "questions": [{"type":1,
            "stem": "Rust 的包管理工具是？",
            "options": [{"key":"A",
            "text": "Cargo"},{"key":"B",
            "text": "npm"}],
            "answer": "A",
            "analysis": "使用 Cargo 管理依赖。",
            "knowledge_tags": ["Rust"],
            "score": 5}]
        })
        .to_string()
        .into_bytes(),
    )
}
pub(super) async fn xlsx_template(_: AuthUser) -> Result<Response> {
    let rows = json!([
        [
            "type",
            "stem",
            "option_a",
            "option_b",
            "option_c",
            "option_d",
            "answer",
            "analysis",
            "knowledge_tags",
            "score"
        ],
        [
            "单选",
            "Rust 的包管理工具是？",
            "Cargo",
            "npm",
            "",
            "",
            "A",
            "使用 Cargo 管理依赖。",
            "Rust",
            5
        ],
        [
            "多选",
            "以下哪些属于 HTTP 方法？",
            "GET",
            "POST",
            "PUSH",
            "DELETE",
            "A,B,D",
            "PUSH 不是 HTTP 方法。",
            "网络",
            5
        ],
        [
            "判断",
            "HTTP 是无状态协议。",
            "",
            "",
            "",
            "",
            "对",
            "HTTP 本身不保存状态。",
            "网络",
            3
        ],
        [
            "填空",
            "Rust 定义函数的关键字。",
            "",
            "",
            "",
            "",
            "fn",
            "",
            "Rust",
            2
        ]
    ]);
    Ok(download(
        XLSX,
        "questions-template.xlsx",
        exporter::export_simple_xlsx_core("questions", &rows.to_string()).map_err(internal)?,
    ))
}
pub(super) async fn participant_template(_: AuthUser) -> Result<Response> {
    Ok(download(
        XLSX,
        "participants-template.xlsx",
        exporter::export_simple_xlsx_core(
            "participants",
            &json!([["姓名", "学号"], ["张三", "20260001"], ["李四", "20260002"]]).to_string(),
        )
        .map_err(internal)?,
    ))
}
