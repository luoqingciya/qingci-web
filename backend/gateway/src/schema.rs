//! Baseline corresponds to the final legacy schema. Never recreate existing data.
const LEGACY: &str = "b92688773307";
pub const VERSION: &str = "qc_20261228_01";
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
                    if rev.as_deref() == Some(LEGACY)
                        && matches!(table, "post_comments" | "page_visits")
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
