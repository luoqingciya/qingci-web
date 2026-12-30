use super::paths::{is_safe_index_file, is_valid_domain, is_valid_slug};
use crate::{
    edge::{self, Driver, Rule, EDGE},
    AppState,
};

pub(super) async fn publish(state: &AppState) -> String {
    let _guard = edge::LOCK.lock().await;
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
        content.push_str(&EDGE.encode(Rule::Site {
            slug: &slug,
            host: &domain,
            spa,
            listing: autoindex,
            auth: req_auth,
            index: &idx_file,
            cache: cache_assets,
        }));
    }

    let path = state.config.cert_dir.join(EDGE.sites_file());
    let files = vec![(path, content.into_bytes(), 0o644)];
    edge::publish(
        state,
        files,
        true,
        |e| crate::response::ApiError::internal(e.to_owned()),
        async { Ok(()) },
    )
    .await
    .map(|p| p.message)
    .unwrap_or_else(|error| {
        tracing::error!(?error, "静态站点网关发布失败");
        "站点已保存，网关配置发布失败，请检查日志后重新保存".into()
    })
}
