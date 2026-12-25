use qingci_gateway::{
    exams, identity, indexer, operations, response::ApiError, schema, workspace_extra, AppState,
};
use serde_json::json;
use std::io::BufRead;
pub async fn run(s: &AppState, args: &[String]) -> Result<(), ApiError> {
    let flags = &args[1..];
    let has = |v: &str| flags.iter().any(|k| k == v);
    let value = |key: &str| {
        flags
            .windows(2)
            .find(|w| w[0] == key)
            .map(|w| w[1].as_str())
    };
    if let Some(name) = value("--username") {
        let user: Option<String> = sqlx::query_scalar("SELECT username FROM users LIMIT 1")
            .fetch_optional(&s.db)
            .await?;
        if user.as_deref() != Some(name) {
            return Err(ApiError::not_found("账号不存在"));
        }
    }
    let output = match args[0].as_str() {
        "check-db" => {
            let ready: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM information_schema.TABLES WHERE TABLE_SCHEMA=DATABASE() AND TABLE_NAME='alembic_version')").fetch_one(&s.db).await?;
            let version: Option<String> = if ready {
                sqlx::query_scalar("SELECT version_num FROM alembic_version")
                    .fetch_optional(&s.db)
                    .await?
            } else {
                None
            };
            json!({"schema":version})
        }
        "dump" => {
            let url = reqwest::Url::parse(&s.config.database_url)
                .map_err(|_| ApiError::param_invalid("数据库连接地址无效"))?;
            let decode = |v: &str| {
                percent_encoding::percent_decode_str(v)
                    .decode_utf8_lossy()
                    .into_owned()
            };
            let database = decode(url.path().trim_start_matches('/'));
            if database.is_empty() || database.starts_with('-') {
                return Err(ApiError::param_invalid("无效数据库名"));
            }
            let status = std::process::Command::new("mysqldump")
                .env("MYSQL_PWD", decode(url.password().unwrap_or_default()))
                .arg("--protocol=TCP")
                .arg(format!("--host={}", url.host_str().unwrap_or("localhost")))
                .arg(format!("--port={}", url.port().unwrap_or(3306)))
                .arg(format!("--user={}", decode(url.username())))
                .args([
                    "--single-transaction",
                    "--quick",
                    "--no-tablespaces",
                    "--hex-blob",
                    "--routines",
                    "--triggers",
                    "--events",
                ])
                .arg(database)
                .status()
                .map_err(|_| ApiError::internal("mysqldump 不可用"))?;
            if !status.success() {
                return Err(ApiError::internal("mysqldump 导出失败"));
            }
            return Ok(());
        }
        "migrate" => {
            schema::migrate(&s.db).await?;
            json!({"schema":schema::VERSION})
        }
        "bootstrap-tls" => {
            operations::bootstrap_tls(s, flags.first().is_some_and(|n| n == "2")).await?;
            json!({"tls":"ok"})
        }
        "status" => sqlx::query_scalar::<_, sqlx::types::Json<serde_json::Value>>(
            "SELECT JSON_OBJECT(
             'username',username, 'display_name',display_name,
             'locked_until',locked_until, 'failed_login_count',failed_login_count,
             'totp',(SELECT COUNT(*) FROM totp_secrets),
             'passkeys',(SELECT COUNT(*) FROM passkey_credentials)
         ) FROM users LIMIT 1",
        )
        .fetch_optional(&s.db)
        .await?
        .map(|x| x.0)
        .unwrap_or(json!({"initialized":false})),
        "reset-password" => {
            let mut password = String::new();
            if has("--stdin") || has("--password-stdin") {
                std::io::stdin()
                    .lock()
                    .read_line(&mut password)
                    .map_err(|_| ApiError::param_invalid("无法读取新密码"))?;
            } else {
                password = rpassword::prompt_password("输入新密码：").map_err(|_| {
                    ApiError::param_invalid("无法读取终端，请使用 --password-stdin")
                })?;
                if rpassword::prompt_password("确认新密码：").ok().as_ref() != Some(&password)
                {
                    return Err(ApiError::param_invalid("两次输入不一致"));
                }
            }
            let revoked =
                identity::reset_password(s, password.trim_end_matches(['\n', '\r']).into()).await?;
            json!({"revoked_sessions":revoked})
        }
        "unlock" => {
            let r = sqlx::query("UPDATE users SET failed_login_count=0,locked_until=NULL")
                .execute(&s.db)
                .await?;
            json!({"unlocked":r.rows_affected()})
        }
        "purge-sessions" => {
            let mut tx = s.db.begin().await?;
            let sessions=sqlx::query("DELETE FROM sessions WHERE expires_at<=UTC_TIMESTAMP() OR created_at<=TIMESTAMPADD(DAY,?,UTC_TIMESTAMP())").bind(-s.config.session_max_age_days).execute(&mut *tx).await?.rows_affected();
            let pending = sqlx::query(
                "DELETE FROM pending_2fa_tokens WHERE expires_at<=UTC_TIMESTAMP() OR used=1",
            )
            .execute(&mut *tx)
            .await?
            .rows_affected();
            let challenges = sqlx::query(
                "DELETE FROM passkey_challenges WHERE expires_at<=UTC_TIMESTAMP() OR used=1",
            )
            .execute(&mut *tx)
            .await?
            .rows_affected();
            tx.commit().await?;
            json!({"sessions":sessions,"pending":pending,"challenges":challenges})
        }
        "purge-snapshots" => {
            exams::purge_snapshots(
                s,
                value("--days")
                    .unwrap_or("30")
                    .parse()
                    .ok()
                    .filter(|x| *x > 0)
                    .ok_or_else(|| ApiError::param_invalid("保留天数必须为正数"))?,
            )
            .await?
        }
        "purge-orphans" => {
            workspace_extra::purge_orphans(s, !has("--delete") && !has("--apply")).await?
        }
        "maintain" => workspace_extra::maintain(s, !has("--apply")).await?,
        "notify-todo-due" => {
            workspace_extra::remind_at_offset(
                s,
                value("--tz-offset-minutes")
                    .unwrap_or("-480")
                    .parse()
                    .map_err(|_| ApiError::param_invalid("时区偏移无效"))?,
            )
            .await?
        }
        "rebuild-search" => indexer::rebuild_db(s, has("--if-missing")).await?,
        _ => return Err(ApiError::param_invalid("未知管理命令")),
    };
    println!("{output}");
    Ok(())
}
