//! Baseline corresponds to the final legacy schema. Never recreate existing data.
const LEGACY: &str = "b92688773307";
pub const VERSION: &str = "qc_20261228_01";

// Cover the daily reminder's bounded status/date range and both branches of
// expired-session cleanup. These are backwards-compatible secondary indexes.
async fn ensure_maintenance_indexes(
    conn: &mut sqlx::MySqlConnection,
) -> Result<(), crate::response::ApiError> {
    let indexes: Vec<(String,String)> = sqlx::query_as(
        "SELECT CAST(TABLE_NAME AS CHAR CHARACTER SET utf8mb4),CAST(INDEX_NAME AS CHAR CHARACTER SET utf8mb4)
         FROM information_schema.STATISTICS WHERE TABLE_SCHEMA=DATABASE()
         AND TABLE_NAME IN ('todos','sessions') AND SEQ_IN_INDEX=1"
    ).fetch_all(&mut *conn).await?;
    let has = |table: &str, name: &str| indexes.iter().any(|(t, i)| t == table && i == name);
    if !has("todos", "ix_todos_status_due") {
        let change = if has("todos", "ix_todos_status") {
            "ALTER TABLE todos ADD INDEX ix_todos_status_due(status,due_at), DROP INDEX ix_todos_status"
        } else {
            "ALTER TABLE todos ADD INDEX ix_todos_status_due(status,due_at)"
        };
        sqlx::query(change).execute(&mut *conn).await?;
    }
    if !has("sessions", "ix_sessions_created_at") {
        sqlx::query("ALTER TABLE sessions ADD INDEX ix_sessions_created_at(created_at)")
            .execute(&mut *conn)
            .await?;
    }
    Ok(())
}

pub async fn migrate(pool: &sqlx::MySqlPool) -> Result<(), crate::response::ApiError> {
    let mut conn = pool.acquire().await?.detach();
    let locked: i64 =
        sqlx::query_scalar("SELECT GET_LOCK(CONCAT('qingci-migrate:',LEFT(DATABASE(),40)),60)")
            .fetch_one(&mut conn)
            .await?;
    if locked != 1 {
        return Err(crate::response::ApiError::conflict("数据库迁移正在进行"));
    }
    let tables: Vec<String> = sqlx::query_scalar("SELECT CAST(TABLE_NAME AS CHAR CHARACTER SET utf8mb4) FROM information_schema.TABLES WHERE TABLE_SCHEMA=DATABASE()")
        .fetch_all(&mut conn)
        .await?;
    if tables.iter().any(|t| t == "alembic_version") {
        let rev: Option<String> = sqlx::query_scalar("SELECT version_num FROM alembic_version")
            .fetch_optional(&mut conn)
            .await?;
        if matches!(rev.as_deref(), Some(VERSION | LEGACY)) {
            for statement in include_str!("schema.sql")
                .split(";\n")
                .map(str::trim)
                .filter(|s| s.starts_with("CREATE TABLE "))
            {
                let table = statement.split('`').nth(1).unwrap();
                if !tables.iter().any(|t| t == table) {
                    // Independent side tables keep the previous gateway compatible on rollback.
                    if matches!(
                        table,
                        "post_aliases"
                            | "link_stats"
                            | "ai_providers"
                            | "ai_routes"
                            | "ai_keys"
                            | "ai_usage"
                    ) || (rev.as_deref() == Some(LEGACY)
                        && matches!(table, "post_comments" | "page_visits"))
                    {
                        sqlx::query(statement).execute(&mut conn).await?;
                        continue;
                    }
                    return Err(crate::response::ApiError::conflict(format!(
                        "数据库缺少表 {table}，请检查备份后恢复"
                    )));
                }
            }
            if rev.as_deref() == Some(LEGACY) {
                sqlx::query("UPDATE alembic_version SET version_num=? WHERE version_num=?")
                    .bind(VERSION)
                    .bind(LEGACY)
                    .execute(&mut conn)
                    .await?;
            }
            ensure_maintenance_indexes(&mut conn).await?;
            return Ok(());
        }
        if rev.is_some() {
            return Err(crate::response::ApiError::conflict(
                "请先通过 v1.3.9 升级旧数据库",
            ));
        }
    } else if !tables.is_empty() {
        return Err(crate::response::ApiError::conflict(
            "请使用独立空库或已升级的站点数据库",
        ));
    }
    sqlx::query("SET FOREIGN_KEY_CHECKS=0")
        .execute(&mut conn)
        .await?;
    for statement in include_str!("schema.sql").split(";\n") {
        let statement = statement.trim();
        if statement.is_empty() {
            continue;
        }
        if statement.starts_with("CREATE TABLE ") {
            let table = statement.split('`').nth(1).unwrap();
            if tables.iter().any(|t| t == table) {
                continue;
            }
        } else if statement.starts_with("INSERT INTO `site_config`")
            && sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM site_config")
                .fetch_one(&mut conn)
                .await?
                != 0
        {
            continue;
        }
        sqlx::query(statement).execute(&mut conn).await?;
    }
    Ok(())
}
