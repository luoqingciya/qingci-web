use std::sync::Arc;

use axum::extract::State;
use axum::Json;
use chrono::NaiveDateTime;
use serde_json::{json, Map, Value};
use sqlx::types::Json as SqlxJson;
use sqlx::FromRow;

use crate::response::{ok, to_iso8601, ApiError};
use crate::AppState;

const DEFAULT_ICP_LINK: &str = "https://beian.miit.gov.cn/";
const DEFAULT_POLICE_LINK: &str = "https://beian.mps.gov.cn/";
const DEFAULT_ABOUT: &str = "## 关于\n\n这里还没有内容。登录后台后可在「站点设置」中编辑关于页。\n\n- 博客：沉淀作品与长文\n- 分享：记录当下的状态\n- 考试：按链接参与的练习与测验\n";

#[derive(Debug, FromRow)]
struct SiteConfigRow {
    site_name: String,
    tagline: Option<String>,
    favicon: Option<String>,
    hero_images: Option<SqlxJson<Value>>,
    footer_text: Option<String>,
    social_links: Option<SqlxJson<Value>>,
    theme: Option<SqlxJson<Value>>,
    icp_enabled: bool,
    icp_number: Option<String>,
    icp_link: Option<String>,
    police_enabled: bool,
    police_number: Option<String>,
    police_link: Option<String>,
    police_icon: Option<String>,
    updated_at: NaiveDateTime,
}

#[derive(Debug, FromRow)]
struct AboutRow {
    about_content: Option<String>,
    updated_at: NaiveDateTime,
}

fn default_theme() -> Map<String, Value> {
    let mut map = Map::new();
    map.insert("background_image".to_string(), Value::Null);
    map.insert("background_blur".to_string(), json!(6));
    map.insert("background_dim".to_string(), json!(58));
    map.insert("background_fixed".to_string(), json!(true));
    map.insert("accent".to_string(), Value::Null);
    map.insert("accent_secondary".to_string(), Value::Null);
    map
}

fn merge_theme(raw: Option<SqlxJson<Value>>) -> Value {
    let mut merged = default_theme();
    if let Some(SqlxJson(Value::Object(custom))) = raw {
        for (k, v) in custom {
            merged.insert(k, v);
        }
    }
    Value::Object(merged)
}

fn normalize_array(raw: Option<SqlxJson<Value>>) -> Value {
    match raw {
        Some(SqlxJson(Value::Array(items))) => Value::Array(items),
        _ => Value::Array(Vec::new()),
    }
}

pub async fn get_config(State(state): State<Arc<AppState>>) -> Result<Json<Value>, ApiError> {
    let row: Option<SiteConfigRow> = sqlx::query_as(
        "SELECT site_name, tagline, favicon, hero_images, footer_text, social_links, theme, \
         icp_enabled, icp_number, icp_link, police_enabled, police_number, police_link, \
         police_icon, updated_at FROM site_config ORDER BY id ASC LIMIT 1",
    )
    .fetch_optional(&state.db)
    .await
    .map_err(|e| ApiError::internal(format!("load site_config failed: {e}")))?;

    let payload = match row {
        None => json!({
            "site_name": "清辞",
            "tagline": "记录与输出",
            "favicon": Value::Null,
            "hero_images": [],
            "footer_text": "© 清辞",
            "social_links": [],
            "theme": Value::Object(default_theme()),
            "icp_enabled": false,
            "icp_number": Value::Null,
            "icp_link": DEFAULT_ICP_LINK,
            "police_enabled": false,
            "police_number": Value::Null,
            "police_link": DEFAULT_POLICE_LINK,
            "police_icon": Value::Null,
            "updated_at": Value::Null,
        }),
        Some(cfg) => json!({
            "site_name": cfg.site_name,
            "tagline": cfg.tagline,
            "favicon": cfg.favicon,
            "hero_images": normalize_array(cfg.hero_images),
            "footer_text": cfg.footer_text,
            "social_links": normalize_array(cfg.social_links),
            "theme": merge_theme(cfg.theme),
            "icp_enabled": cfg.icp_enabled,
            "icp_number": cfg.icp_number,
            "icp_link": cfg.icp_link,
            "police_enabled": cfg.police_enabled,
            "police_number": cfg.police_number,
            "police_link": cfg.police_link,
            "police_icon": cfg.police_icon,
            "updated_at": to_iso8601(cfg.updated_at),
        }),
    };

    Ok(ok(payload))
}

pub async fn get_about(State(state): State<Arc<AppState>>) -> Result<Json<Value>, ApiError> {
    let row: Option<AboutRow> =
        sqlx::query_as("SELECT about_content, updated_at FROM site_config ORDER BY id ASC LIMIT 1")
            .fetch_optional(&state.db)
            .await
            .map_err(|e| ApiError::internal(format!("load site_config about failed: {e}")))?;

    let payload = match row {
        None => json!({
            "about_content": DEFAULT_ABOUT,
            "updated_at": Value::Null,
        }),
        Some(cfg) => json!({
            "about_content": cfg.about_content.unwrap_or_default(),
            "updated_at": to_iso8601(cfg.updated_at),
        }),
    };
    Ok(ok(payload))
}
