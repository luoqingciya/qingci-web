use super::*;

pub(super) fn entries(raw: &str) -> Vec<Value> {
    serde_json::from_str::<Value>(raw)
        .ok()
        .and_then(|mut v| v["items"].as_array_mut().map(std::mem::take))
        .unwrap_or_default()
}

/// Only store action summaries, never the command output, remote URLs, or secrets.
pub(super) async fn record_job(
    s: &AppState,
    name: &str,
    trigger: &str,
    success: bool,
    detail: &str,
) {
    async fn persist(s: &AppState, name: &str, entry: Value) -> Result<(), ApiError> {
        let key = format!("job_history:{name}");
        let mut tx = s.db.begin().await?;
        sqlx::query("INSERT IGNORE INTO ops_kv_state (`key`,value_json,updated_at) VALUES (?, '{}', UTC_TIMESTAMP())")
            .bind(&key).execute(&mut *tx).await?;
        let raw: String =
            sqlx::query_scalar("SELECT value_json FROM ops_kv_state WHERE `key`=? FOR UPDATE")
                .bind(&key)
                .fetch_one(&mut *tx)
                .await?;
        let mut items = entries(&raw);
        items.insert(0, entry);
        items.truncate(20);
        set_kv(&mut tx, &key, &json!({"items":items})).await?;
        tx.commit().await?;
        Ok(())
    }
    let entry = json!({"at":Utc::now(), "trigger":trigger, "success":success, "detail":detail.chars().take(180).collect::<String>()});
    if let Err(error) = persist(s, name, entry).await {
        tracing::warn!(name, ?error, "无法写入任务历史")
    }
}
