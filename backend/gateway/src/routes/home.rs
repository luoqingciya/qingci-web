use std::sync::Arc;

use axum::extract::{rejection::JsonRejection, State};
use axum::Json;
use chrono::NaiveDateTime;
use serde_json::{json, Map, Value};
use sqlx::types::Json as SqlxJson;
use sqlx::{FromRow, MySql, QueryBuilder};

use crate::auth::AuthUser;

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
    map.insert(
        "home_widgets".to_string(),
        json!(["clock", "quote", "random"]),
    );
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
    Ok(ok(public_config(&state).await?))
}

pub(super) async fn public_config(state: &AppState) -> Result<Value, ApiError> {
    let mut config = read_config(&state.db).await?;
    config["sharing"] = json!(super::links::read_sharing(state).await?);
    Ok(config)
}

async fn read_config<'a>(db: impl sqlx::Executor<'a, Database = MySql>) -> Result<Value, ApiError> {
    let row: Option<SiteConfigRow> = sqlx::query_as(
        "SELECT site_name, tagline, favicon, hero_images, footer_text, social_links, theme, \
         icp_enabled, icp_number, icp_link, police_enabled, police_number, police_link, \
         police_icon, updated_at FROM site_config ORDER BY id ASC LIMIT 1",
    )
    .fetch_optional(db)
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

    Ok(payload)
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

fn invalid() -> ApiError {
    ApiError::param_invalid("站点配置字段格式不正确")
}

fn string(value: &Value, max: usize) -> Result<&str, ApiError> {
    value
        .as_str()
        .filter(|s| s.chars().count() <= max)
        .ok_or_else(invalid)
}

fn link(raw: &str, social: bool) -> Result<Value, ApiError> {
    let s = raw.trim();
    let url = reqwest::Url::parse(s).map_err(|_| invalid())?;
    let valid = match url.scheme() {
        "http" | "https" => {
            s.split_once("://")
                .is_some_and(|(_, host)| !host.starts_with('/'))
                && url.has_host()
        }
        "mailto" => social && !url.path().is_empty(),
        _ => false,
    };
    if !valid || s.chars().any(char::is_control) {
        return Err(ApiError::param_invalid("链接协议或域名不合法"));
    }
    Ok(json!(s))
}

fn image(raw: &str) -> Result<Value, ApiError> {
    let s = raw.trim();
    if s.starts_with("//")
        || s.chars()
            .any(|c| c.is_whitespace() || c.is_control() || r#""'()\;"#.contains(c))
    {
        return Err(ApiError::param_invalid("图片地址包含不安全字符"));
    }
    if s.starts_with('/') {
        Ok(json!(s))
    } else {
        link(s, false)
    }
}

fn list(value: &Value) -> Result<&Vec<Value>, ApiError> {
    value
        .as_array()
        .filter(|a| a.len() <= 10)
        .ok_or_else(invalid)
}

fn validate_theme(value: &Value) -> Result<Map<String, Value>, ApiError> {
    let mut theme = Map::new();
    if value.is_null() {
        return Ok(theme);
    }
    for (key, val) in value.as_object().ok_or_else(invalid)? {
        let normalized = match key.as_str() {
            "accent" | "accent_secondary" | "background_image" if val.is_null() || val == "" => {
                Value::Null
            }
            "accent" | "accent_secondary" => {
                let color = string(val, 7)?;
                if color.len() != 7
                    || !color.starts_with('#')
                    || !color[1..].bytes().all(|b| b.is_ascii_hexdigit())
                {
                    return Err(ApiError::param_invalid("颜色必须是 #RRGGBB 形式"));
                }
                json!(color.to_ascii_lowercase())
            }
            "background_image" => image(string(val, 255)?)?,
            "background_fixed" => json!(val.as_bool().ok_or_else(invalid)?),
            "home_widgets" => {
                let widgets = val.as_array().ok_or_else(invalid)?;
                let mut seen = std::collections::HashSet::new();
                for widget in widgets {
                    let key = widget.as_str().ok_or_else(invalid)?;
                    if !matches!(key, "clock" | "quote" | "random") || !seen.insert(key) {
                        return Err(ApiError::param_invalid("首页挂件无效或重复"));
                    }
                }
                val.clone()
            }
            "background_blur" | "background_dim" => {
                let max = if key == "background_blur" { 40 } else { 100 };
                json!(val.as_u64().filter(|x| *x <= max).ok_or_else(invalid)?)
            }
            _ => continue,
        };
        theme.insert(key.clone(), normalized);
    }
    Ok(theme)
}

/// 只接受已声明的列，区分未传值和显式清空。所有内容通过绑定参数写入。
fn validate_patch(value: Value) -> Result<Map<String, Value>, ApiError> {
    let mut fields = Map::new();
    for (key, v) in value.as_object().ok_or_else(invalid)? {
        let normalized = match key.as_str() {
            "site_name" => {
                let name = string(v, 64)?;
                if name.trim().is_empty() {
                    return Err(invalid());
                }
                json!(name)
            }
            "theme" => Value::Object(validate_theme(v)?),
            "icp_enabled" | "police_enabled" => json!(v.as_bool().ok_or_else(invalid)?),
            "tagline" | "footer_text" | "about_content" | "favicon" | "hero_images"
            | "icp_number" | "police_number" | "icp_link" | "police_link" | "police_icon"
            | "social_links"
                if v.is_null() =>
            {
                Value::Null
            }
            "tagline" | "footer_text" => json!(string(v, 255)?),
            "about_content" => json!(v
                .as_str()
                .filter(|s| s.len() <= 65535)
                .ok_or_else(invalid)?),
            "icp_number" | "police_number" => json!(string(v, 64)?),
            "favicon" | "police_icon" | "icp_link" | "police_link" if v == "" => Value::Null,
            "favicon" | "police_icon" => image(string(v, 255)?)?,
            "icp_link" | "police_link" => link(string(v, 255)?, false)?,
            "hero_images" => Value::Array(
                list(v)?
                    .iter()
                    .map(|item| image(item.as_str().ok_or_else(invalid)?))
                    .collect::<Result<_, _>>()?,
            ),
            "social_links" => {
                let mut links = Vec::new();
                for item in list(v)? {
                    let name = string(&item["name"], 32)?;
                    if name.is_empty() {
                        return Err(invalid());
                    }
                    links.push(json!({"name":name,"url":link(string(&item["url"],255)?,true)?}));
                }
                Value::Array(links)
            }
            _ => continue,
        };
        fields.insert(key.clone(), normalized);
    }
    if fields.is_empty() {
        return Err(ApiError::param_invalid("没有需要更新的字段"));
    }
    Ok(fields)
}

pub async fn update_config(
    State(state): State<Arc<AppState>>,
    _user: AuthUser,
    body: Result<Json<Value>, JsonRejection>,
) -> Result<Json<Value>, ApiError> {
    let fields = validate_patch(body.map_err(|_| invalid())?.0)?;
    let db_error = |e: sqlx::Error| ApiError::internal(format!("site_config update failed: {e}"));
    let mut tx = state.db.begin().await.map_err(db_error)?;
    // 使用同一事务锁定配置行并合并外观，避免两个页面同时保存时丢失未修改的键。
    let row: Option<(i64, Option<SqlxJson<Value>>)> =
        sqlx::query_as("SELECT id,theme FROM site_config ORDER BY id LIMIT 1 FOR UPDATE")
            .fetch_optional(&mut *tx)
            .await
            .map_err(db_error)?;
    let (id, theme) = match row {
        Some(row) => row,
        None => {
            sqlx::query(
                "INSERT INTO site_config
                (id,site_name,tagline,about_content,footer_text,icp_enabled,police_enabled,
                 icp_link,police_link,updated_at)
                 VALUES (1,'清辞','记录与输出',?,'© 清辞',false,false,?,?,UTC_TIMESTAMP())",
            )
            .bind(DEFAULT_ABOUT)
            .bind(DEFAULT_ICP_LINK)
            .bind(DEFAULT_POLICE_LINK)
            .execute(&mut *tx)
            .await
            .map_err(db_error)?;
            (1, None)
        }
    };
    let mut update =
        QueryBuilder::<MySql>::new("UPDATE site_config SET updated_at=UTC_TIMESTAMP()");
    let mut merged = merge_theme(theme);
    for (name, value) in fields {
        update.push(", ").push(name).push(" = ");
        match value {
            Value::Object(patch) => {
                if let Value::Object(ref mut current) = merged {
                    current.extend(patch);
                }
                update.push_bind(SqlxJson(merged.clone()));
            }
            Value::Array(_) => {
                update.push_bind(SqlxJson(value));
            }
            Value::Bool(flag) => {
                update.push_bind(flag);
            }
            Value::String(s) => {
                update.push_bind(s);
            }
            Value::Null => {
                update.push("NULL");
            }
            Value::Number(_) => return Err(invalid()),
        }
    }
    update.push(" WHERE id = ").push_bind(id);
    update.build().execute(&mut *tx).await.map_err(db_error)?;
    let mut response = read_config(&mut *tx).await?;
    tx.commit().await.map_err(db_error)?;
    state.startup.invalidate();
    response["sharing"] = json!(super::links::read_sharing(&state).await?);
    Ok(ok(response))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_unsafe_or_invalid_fields() {
        for input in [
            json!({}),
            json!({"site_name":null}),
            json!({"favicon":"//host/image.png"}),
            json!({"theme":{"accent":"#000;xx"}}),
            json!({"theme":{"background_dim":101}}),
            json!({"theme":{"home_widgets":["clock","clock"]}}),
            json!({"theme":{"home_widgets":["unknown"]}}),
            json!({"theme":{"home_widgets":null}}),
            json!({"theme":{"background_image":"/x);color:red"}}),
            json!({"social_links":[{"name":"link","url":"javascript:alert(1)"}]}),
            json!({"icp_link":"http:/foo"}),
            json!({"hero_images":vec!["/image";11]}),
        ] {
            assert!(validate_patch(input).is_err());
        }
    }
    #[test]
    fn home_widgets_distinguish_legacy_settings_from_an_explicit_empty_list() {
        let legacy = merge_theme(Some(SqlxJson(json!({"background_fixed":false}))));
        assert_eq!(legacy["home_widgets"], json!(["clock", "quote", "random"]));
        for widgets in [json!([]), json!(["random", "clock"])] {
            let patch = validate_theme(&json!({"home_widgets":widgets})).unwrap();
            assert_eq!(patch["home_widgets"], widgets);
            assert_eq!(patch.len(), 1);
            assert_eq!(
                merge_theme(Some(SqlxJson(json!(patch))))["home_widgets"],
                widgets
            );
        }
    }
    #[test]
    fn normalizes_theme_without_resetting_unspecified_fields() {
        let patch = validate_patch(json!({"theme":{"accent":"#AabbCC","background_image":""},
            "social_links":[{"name":"mail","url":"mailto:test@example.org"}],
            "id":2, "favicon":null}))
        .unwrap();
        assert_eq!(
            patch["theme"],
            json!({"accent":"#aabbcc","background_image":null})
        );
        assert!(!patch.contains_key("id"));
        assert_eq!(patch["favicon"], Value::Null);
    }
}
