use super::*;
use qingci_accel::{exporter, stats};
use std::collections::{BTreeMap, BTreeSet};

fn shared(rows: &[Value]) -> Value {
    type Groups = BTreeMap<(String, String), BTreeSet<String>>;
    let mut all = Groups::new();
    for r in rows {
        let ip = r["client"]["ip"].as_str().unwrap_or_default();
        let fp = r["client"]["fingerprint"].as_str().unwrap_or_default();
        let no = r["student_no"].as_str().unwrap_or_default();
        if no.is_empty() {
            continue;
        }
        for (a, b) in [(ip, ""), ("", fp), (ip, fp)] {
            if !(a.is_empty() && b.is_empty()) {
                all.entry((a.to_owned(), b.to_owned()))
                    .or_default()
                    .insert(no.into());
            }
        }
    }
    let mut flagged = BTreeSet::new();
    let (mut ips, mut prints, mut strong) = (vec![], vec![], vec![]);
    for ((ip, fp), set) in all {
        if set.len() < 2 {
            continue;
        }
        let mut v = json!({"count":set.len(),"student_nos":set});
        flagged.extend(set);
        if !ip.is_empty() {
            v["ip"] = json!(ip)
        }
        if !fp.is_empty() {
            v["fingerprint"] = json!(fp)
        }
        if ip.is_empty() {
            prints.push(v)
        } else if fp.is_empty() {
            ips.push(v)
        } else {
            strong.push(v)
        }
    }
    for items in [&mut ips, &mut prints, &mut strong] {
        items.sort_by_key(|v| std::cmp::Reverse(v["count"].as_u64()))
    }
    json!({"ip_groups":ips,"fingerprint_groups":prints,"strong_groups":strong,"flagged_student_nos":flagged})
}
fn version(client: &Value, field: &str) -> Option<String> {
    let v = [
        &client[format!("{field}_name")],
        &client[format!("{field}_version")],
    ]
    .into_iter()
    .filter_map(Value::as_str)
    .filter(|s| !s.is_empty())
    .collect::<Vec<_>>()
    .join(" ");
    (!v.is_empty()).then_some(v)
}
fn student_rows(rows: &[Value], rank: &Value, shared: &Value, max_score: f64) -> Value {
    let flagged = shared["flagged_student_nos"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect::<BTreeSet<_>>();
    let mut students = Vec::new();
    for r in rows.iter().filter(|r| r["status"] != 0) {
        let c = &r["client"];
        let p = &rank[r["submission_id"].to_string()];
        let mut row = json!({
            "max_score": max_score,
            "rank": p["rank"],
            "percentile": p["percentile"],
            "browser": version(c,"browser"),
            "os": version(c,"os"),
            "flagged": flagged.contains(r["student_no"].as_str().unwrap_or_default())
        });
        for k in [
            "submission_id",
            "student_no",
            "name",
            "status",
            "status_label",
            "total_score",
            "submitted_at",
            "tab_hidden_count",
            "window_blur_count",
            "anomaly_count",
            "snapshot_count",
            "snapshot_ids",
        ] {
            row[k] = r[k].clone()
        }
        for k in ["ip", "device_type", "fingerprint"] {
            row[k] = c[k].clone()
        }
        students.push(row)
    }
    students.sort_by(|a, b| {
        a["rank"]
            .as_u64()
            .cmp(&b["rank"].as_u64())
            .then_with(|| a["student_no"].as_str().cmp(&b["student_no"].as_str()))
    });
    json!(students)
}

async fn persist(db: &mut Db, eid: i64, p: &Value) -> Result<()> {
    let h = &p["summary"];
    sqlx::query(
        "INSERT INTO exam_stats(exam_id,participant_count,submitted_count,avg_score,median_score,
         std_score,max_score,min_score,pass_rate,score_distribution,computed_at) VALUES(?,?,?,?,?,
         ?,?,?,?,?,UTC_TIMESTAMP()) AS upd ON DUPLICATE KEY UPDATE
         participant_count=upd.participant_count,submitted_count=upd.submitted_count,
         avg_score=upd.avg_score,median_score=upd.median_score,std_score=upd.std_score,
         max_score=upd.max_score,min_score=upd.min_score,pass_rate=upd.pass_rate,
         score_distribution=upd.score_distribution,computed_at=upd.computed_at",
    )
    .bind(eid)
    .bind(h["participant_count"].as_i64())
    .bind(h["submitted_count"].as_i64())
    .bind(h["avg_score"].as_f64())
    .bind(h["median_score"].as_f64())
    .bind(h["std_score"].as_f64())
    .bind(h["highest_score"].as_f64())
    .bind(h["lowest_score"].as_f64())
    .bind(h["pass_rate"].as_f64())
    .bind(&h["score_distribution"])
    .execute(&mut *db)
    .await?;
    sqlx::query("DELETE FROM question_stats WHERE exam_id=?")
        .bind(eid)
        .execute(&mut *db)
        .await?;
    for group in p["questions"].as_array().ok_or_else(not_found)?.chunks(250) {
        let mut q = sqlx::QueryBuilder::<sqlx::MySql>::new(
            "INSERT INTO question_stats(exam_id,question_id,answered_count,correct_count,
         avg_score_rate,discrimination,computed_at) ",
        );
        q.push_values(group, |mut row, v| {
            row.push_bind(eid)
                .push_bind(v["question_id"].as_i64())
                .push_bind(v["answered_count"].as_i64())
                .push_bind(v["correct_count"].as_i64())
                .push_bind(v["avg_score_rate"].as_f64())
                .push_bind(v["discrimination"].as_f64())
                .push("UTC_TIMESTAMP()");
        });
        q.build().execute(&mut *db).await?;
    }
    Ok(())
}

struct Dataset {
    e: Exam,
    q: Vec<questions::Question>,
    rows: Vec<Value>,
    answers: BTreeMap<i64, Vec<submission::Answer>>,
    count: usize,
}
impl Dataset {
    async fn load(db: &mut Db, eid: i64, allow_deleted: bool) -> Result<Self> {
        let e: Exam = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "{EXAM_SQL} WHERE id=? AND (? OR deleted_at IS NULL)"
        )))
        .bind(eid)
        .bind(allow_deleted)
        .fetch_optional(&mut *db)
        .await?
        .ok_or_else(not_found)?;
        let q = questions::all(db, eid).await?;
        let mut overview = proctor::overview(db, &e, true).await?;
        let count = overview["summary"]["participant_count"]
            .as_u64()
            .unwrap_or_default() as usize;
        let rows = std::mem::take(overview["rows"].as_array_mut().ok_or_else(not_found)?);
        let mut answers = BTreeMap::<_, Vec<_>>::new();
        let data:Vec<submission::Answer>=sqlx::query_as(sqlx::AssertSqlSafe(format!("{} JOIN exam_submissions s ON a.submission_id=s.id WHERE s.exam_id=? ORDER BY a.submission_id,q.order_no,q.id",submission::ANS_SQL))).bind(eid).fetch_all(db).await?;
        for a in data {
            answers.entry(a.submission_id).or_default().push(a)
        }
        Ok(Self {
            e,
            q,
            rows,
            answers,
            count,
        })
    }
    fn serialize(&self) -> (String, String) {
        let q = self
            .q
            .iter()
            .map(|q| {
                let tags = q
                    .knowledge_tags
                    .as_ref()
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                json!({
                    "id": q.id,
                    "order_no": q.order_no,
                    "type": q.kind,
                    "score": q.score.to_string(),
                    "knowledge_tags": tags
                })
            })
            .collect::<Vec<_>>();
        let students = self
            .rows
            .iter()
            .filter(|r| r["status"] != 0)
            .map(|r| {
                let sid = r["submission_id"].as_i64().unwrap_or_default();
                let answers = self
                    .answers
                    .get(&sid)
                    .into_iter()
                    .flatten()
                    .map(|a| {
                        json!({
                            "question_id": a.question_id,
                            "score": a.score.to_string(),
                            "answered": a.answered(),
                            "time_spent_sec": a.time_spent_sec
                        })
                    })
                    .collect::<Vec<_>>();
                json!({
                    "submission_id": sid,
                    "participant_id": r["participant_id"],
                    "student_no": r["student_no"],
                    "name": r["name"],
                    "status": r["status"],
                    "total_score": r["total_score"].to_string(),
                    "submitted_at": r["submitted_at"],
                    "answers": answers
                })
            })
            .collect::<Vec<_>>();
        (
            Value::Array(q).to_string(),
            Value::Array(students).to_string(),
        )
    }
    fn student(self, sid: i64) -> Result<Value> {
        let r = self
            .rows
            .iter()
            .find(|r| r["submission_id"] == sid)
            .ok_or_else(not_found)?;
        if r["status"] == 0 {
            return Err(conflict("答卷尚未提交，暂无报告"));
        }
        let (q, students) = self.serialize();
        let mut out: Value = serde_json::from_str(
            &stats::build_student_report_core(&q, &students, sid).map_err(internal)?,
        )
        .map_err(internal)?;
        out["exam"] = json!({"id":self.e.id,"title":self.e.title,"mode":self.e.mode,"participant_count":self.count});
        out["proctor"] = json!({});
        for k in [
            "tab_hidden_count",
            "window_blur_count",
            "anomaly_count",
            "snapshot_count",
            "latest_snapshot",
        ] {
            out["proctor"][k] = r[k].clone()
        }
        let questions: HashMap<_, _> = self.q.iter().map(|q| (q.id, q)).collect();
        let answers: HashMap<_, _> = self
            .answers
            .get(&sid)
            .into_iter()
            .flatten()
            .map(|a| (a.question_id, a))
            .collect();
        for row in out["answers"].as_array_mut().into_iter().flatten() {
            let qid = row["question_id"].as_i64().ok_or_else(not_found)?;
            let q = questions.get(&qid).ok_or_else(not_found)?;
            let a = answers.get(&qid);
            row["type_label"] = json!(questions::label(q.kind));
            row["stem"] = json!(q.stem);
            row["reference_answer"] = json!(q.answer);
            row["user_answer"] = json!(a.and_then(|a| a.user_answer.as_ref()));
            row["reviewer_comment"] = json!(a.and_then(|a| a.reviewer_comment.as_ref()));
            row["needs_manual_review"] = json!(a.is_some_and(|a| a.needs_manual_review));
        }
        Ok(out)
    }
    fn statistics(self, full: bool) -> Result<Value> {
        let (q, students) = self.serialize();
        let mut out: Value = serde_json::from_str(
            &stats::build_exam_statistics_core(
                &q,
                &students,
                self.count,
                self.e.pass_score.map(|n| n.to_string()).as_deref(),
            )
            .map_err(internal)?,
        )
        .map_err(internal)?;
        let rank: Value =
            serde_json::from_str(&stats::rank_submissions_core(&students).map_err(internal)?)
                .map_err(internal)?;
        out["exam"] = json!({"id":self.e.id,"title":self.e.title,"mode":self.e.mode,"status":self.e.status,"pass_score":self.e.pass_score});
        out["shared_identities"] = shared(&self.rows);
        out["students"] = student_rows(
            &self.rows,
            &rank,
            &out["shared_identities"],
            questions::sum(&self.q),
        );
        if full {
            out["generated_at"] = json!(iso(now()));
            out["exam"]["token"] = json!(self.e.token);
            out["question_bank"] = json!(self.q.iter().map(|q| q.json(true)).collect::<Vec<_>>());
            let order: HashMap<_, _> = self.q.iter().map(|q| (q.id, q.order_no)).collect();
            out["submissions"] = json!(self
                .answers
                .iter()
                .map(|(id, answers)| {
                    let rows = answers
                        .iter()
                        .map(|a| {
                            json!({
                                "question_id": a.question_id,
                                "order_no": order.get(&a.question_id),
                                "user_answer": a.user_answer,
                                "score": a.score,
                                "auto_scored": a.auto_scored,
                                "needs_manual_review": a.needs_manual_review,
                                "reviewer_comment": a.reviewer_comment,
                                "time_spent_sec": a.time_spent_sec
                            })
                        })
                        .collect::<Vec<_>>();
                    json!({"submission_id":id,"answers":rows})
                })
                .collect::<Vec<_>>());
        }
        Ok(out)
    }
}

async fn aggregate(s: &App, eid: i64, export: bool, full: bool) -> Result<Value> {
    let mut tx = s.db.begin().await?;
    let data = Dataset::load(&mut tx, eid, export).await?;
    let out = tokio::task::spawn_blocking(move || data.statistics(full))
        .await
        .map_err(internal)??;
    persist(&mut tx, eid, &out).await?;
    tx.commit().await?;
    Ok(out)
}
async fn one(s: &App, eid: i64, sid: i64) -> Result<Value> {
    let mut tx = s.db.begin().await?;
    let data = Dataset::load(&mut tx, eid, false).await?;
    tx.commit().await?;
    tokio::task::spawn_blocking(move || data.student(sid))
        .await
        .map_err(internal)?
}
pub(super) async fn statistics(_: AuthUser, State(s): State<App>, Path(eid): Path<i64>) -> Result {
    Ok(ok(aggregate(&s, eid, false, false).await?))
}
pub(super) async fn student(
    _: AuthUser,
    State(s): State<App>,
    Path((eid, sid)): Path<(i64, i64)>,
) -> Result {
    Ok(ok(one(&s, eid, sid).await?))
}
fn safe_name(v: &Value) -> String {
    let name = v
        .as_str()
        .unwrap_or("")
        .chars()
        .filter(|c| c.is_alphanumeric() || "-_".contains(*c))
        .take(60)
        .collect::<String>();
    if name.is_empty() {
        "exam".to_owned()
    } else {
        name
    }
}
pub(super) async fn export(
    _: AuthUser,
    State(s): State<App>,
    Path((eid, format)): Path<(i64, String)>,
) -> Result<Response> {
    if !matches!(format.as_str(), "json" | "csv" | "xlsx") {
        return Err(not_found());
    }
    let payload = aggregate(&s, eid, true, format == "json").await?;
    let title = safe_name(&payload["exam"]["title"]);
    tokio::task::spawn_blocking(move || {
        let (mime, name, bytes) = match format.as_str() {
            "xlsx" => (
                questions::XLSX,
                "成绩统计",
                exporter::export_exam_xlsx_core(&payload.to_string(), &s.config.site_url)
                    .map_err(internal)?,
            ),
            "csv" => (
                "text/csv; charset=utf-8",
                "总成绩",
                exporter::export_exam_csv_core(&payload.to_string()).map_err(internal)?,
            ),
            _ => (
                "application/json; charset=utf-8",
                "原始数据",
                serde_json::to_vec_pretty(&payload).map_err(internal)?,
            ),
        };
        Ok(questions::download(
            mime,
            &format!("{title}-{name}.{format}"),
            bytes,
        ))
    })
    .await
    .map_err(internal)?
}
pub(super) async fn student_pdf(
    _: AuthUser,
    State(s): State<App>,
    Path((eid, sid)): Path<(i64, i64)>,
) -> Result<Response> {
    let payload = one(&s, eid, sid).await?;
    let name = format!(
        "{}-{}-成绩报告.pdf",
        safe_name(&payload["name"]),
        safe_name(&payload["student_no"])
    );
    let bytes = tokio::task::spawn_blocking(move || pdf::render(payload, &s.config.site_url))
        .await
        .map_err(internal)?;
    Ok(questions::download("application/pdf", &name, bytes))
}
