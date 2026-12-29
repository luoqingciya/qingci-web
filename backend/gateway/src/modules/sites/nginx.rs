use super::paths::{is_safe_index_file, is_valid_domain, is_valid_slug};
use crate::{modules::gateway_rules::trigger_nginx_reload, AppState};
use tokio::sync::Mutex;

// Serialize the read, replacement and reload so a slower writer cannot install an older snapshot.
static RELOAD: Mutex<()> = Mutex::const_new(());

pub(super) async fn sync_sites_tsv_and_reload(state: &AppState) -> String {
    let _guard = RELOAD.lock().await;
    #[derive(sqlx::FromRow)]
    struct SiteTsvRow {
        slug: String,
        domain: Option<String>,
        mount_mode: String,
        spa_fallback: bool,
        autoindex: bool,
        require_auth: bool,
        index_file: String,
        cache_assets: bool,
    }
    let rows = match sqlx::query_as::<_, SiteTsvRow>(
        "SELECT slug, domain, mount_mode, spa_fallback, autoindex, require_auth, index_file, cache_assets \
         FROM platform_static_sites WHERE enabled = 1 ORDER BY id ASC",
    )
    .fetch_all(&state.db)
    .await {
        Ok(rows) => rows,
        Err(e) => {
            tracing::error!("读取静态站点配置失败: {e}");
            return "读取站点配置失败，保留上一次的域名映射".into()
        }
    };

    let mut content = String::new();
    for SiteTsvRow {
        slug,
        domain: domain_opt,
        mount_mode,
        spa_fallback: spa,
        autoindex,
        require_auth: req_auth,
        index_file: idx_file,
        cache_assets,
    } in rows
    {
        let Some(domain) = domain_opt
            .map(|d| d.trim().to_ascii_lowercase())
            .filter(|d| !d.is_empty())
        else {
            continue;
        };
        if mount_mode == "subpath" {
            continue;
        }
        if !is_valid_slug(&slug) || !is_valid_domain(&domain) || !is_safe_index_file(&idx_file) {
            continue;
        }
        content.push_str(&format!(
            "{slug}|{domain}|{}|{}|{}|{idx_file}|{}\n",
            if spa { 1 } else { 0 },
            if autoindex { 1 } else { 0 },
            if req_auth { 1 } else { 0 },
            if cache_assets { 1 } else { 0 },
        ));
    }

    let dir = state.config.cert_dir.clone();
    let result = tokio::task::spawn_blocking(move || -> std::io::Result<()> {
        use std::io::Write;
        std::fs::create_dir_all(&dir)?;
        let destination = dir.join(".static-sites.tsv");
        let mut file = tempfile::NamedTempFile::new_in(&dir)?;
        file.write_all(content.as_bytes())?;
        if let Ok(meta) = std::fs::symlink_metadata(&destination) {
            if meta.is_file() {
                file.as_file().set_permissions(meta.permissions())?;
            }
        }
        file.persist(destination)?;
        Ok(())
    })
    .await;
    match result {
        Ok(Ok(())) => trigger_nginx_reload(state).await,
        Ok(Err(e)) => format!("写入 .static-sites.tsv 失败: {e}"),
        Err(e) => format!("同步 .static-sites.tsv 失败: {e}"),
    }
}
