//! Local observations are not part of the data being checked or restored.
use super::*;
use chrono::DateTime;

#[derive(Serialize, Deserialize)]
pub(super) struct Check {
    pub backup_id: String,
    pub at: DateTime<Utc>,
    pub passed: bool,
    pub credentials_readable: Option<bool>,
}
#[derive(Serialize, Deserialize)]
pub(super) struct Restore {
    pub backup_id: String,
    pub at: DateTime<Utc>,
    pub success: bool,
    pub database: bool,
    pub uploads: bool,
    pub preserve_security: bool,
}
#[derive(Serialize, Deserialize, Default)]
pub(super) struct History {
    destination: String,
    pub checks: Vec<Check>,
    pub restores: Vec<Restore>,
}
impl History {
    pub async fn get(s: &AppState, c: &Config) -> Result<Self> {
        let raw: Option<String> = sqlx::query_scalar(
            "SELECT value_json FROM ops_kv_state WHERE `key`='backup_history:v1'",
        )
        .fetch_optional(&s.db)
        .await?;
        let mut history: Self = raw
            .as_deref()
            .and_then(|v| serde_json::from_str(v).ok())
            .unwrap_or_default();
        let destination =
            crate::auth::sha256_hex(&format!("{}\n{}\n{}", c.url, c.username, c.remote_dir));
        if history.destination != destination {
            history.checks.clear();
            history.destination = destination;
        }
        Ok(history)
    }
    pub fn failed(&self, id: &str) -> bool {
        self.checks.iter().any(|x| x.backup_id == id && !x.passed)
    }
    pub fn check(&mut self, id: &str, credentials_readable: Option<bool>) {
        self.checks.retain(|x| x.backup_id != id);
        self.checks.insert(
            0,
            Check {
                backup_id: id.to_owned(),
                at: Utc::now(),
                passed: credentials_readable.is_some(),
                credentials_readable,
            },
        );
        self.checks.truncate(200);
    }
    pub fn restored(&mut self, id: &str, opts: &Value, success: bool) {
        self.restores.insert(
            0,
            Restore {
                backup_id: id.to_owned(),
                at: Utc::now(),
                success,
                database: opts["restore_db"] != false,
                uploads: opts["restore_uploads"] != false,
                preserve_security: opts["preserve_security"] == true,
            },
        );
        self.restores.truncate(20);
    }
    // A database logging failure must never report an already-committed restore as failed.
    pub async fn save(&self, s: &AppState) {
        let raw = json!(self).to_string();
        if let Err(e) = sqlx::query(
            "INSERT INTO ops_kv_state (`key`,value_json,updated_at)
             VALUES ('backup_history:v1',?,UTC_TIMESTAMP())
             ON DUPLICATE KEY UPDATE value_json=?,updated_at=UTC_TIMESTAMP()",
        )
        .bind(&raw)
        .bind(&raw)
        .execute(&s.db)
        .await
        {
            tracing::warn!("无法保存备份校验及恢复记录 {e}");
        }
    }
}
