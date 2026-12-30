//! Management-only link reports. No URLs supplied by editors are fetched over the network.
use crate::{
    auth::AuthUser,
    response::{ok, to_iso8601, ApiError},
    AppState,
};
use axum::{
    extract::{DefaultBodyLimit, Query, State},
    routing::get,
    Json, Router,
};
use reqwest::Url;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::Arc;

type Shared = Arc<AppState>;
type Reply = Result<Json<Value>, ApiError>;

pub fn router() -> Router<Shared> {
    Router::new()
        .route("/links/admin/stats", get(stats))
        .route("/links/admin/history", get(history))
        .route("/links/admin/sharing", get(settings).put(save_settings))
        .route("/links/admin/check", axum::routing::post(check))
        .layer(DefaultBodyLimit::max(256 * 1024))
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Sharing {
    pub cover: String,
    pub title_template: String,
    pub summary: String,
}

impl Sharing {
    pub fn title(&self, title: &str, site: &str) -> String {
        if self.title_template.is_empty()
            || (title == site && self.title_template.contains("{site}"))
        {
            return title.to_owned();
        }
        self.title_template
            .split("{title}")
            .map(|part| part.replace("{site}", site))
            .collect::<Vec<_>>()
            .join(title)
    }

    fn valid(&self) -> bool {
        let template = &self.title_template;
        (template.is_empty()
            || (template.matches("{title}").count() == 1
                && template.matches("{site}").count() <= 1
                && !template
                    .replace("{title}", "")
                    .replace("{site}", "")
                    .contains(['{', '}'])))
            && template.chars().count() <= 100
            && self.summary.chars().count() <= 200
            && !template
                .chars()
                .chain(self.summary.chars())
                .any(char::is_control)
            && self.cover.len() <= 1024
            && !self.cover.contains(['\\', '#'])
            && !self.cover.chars().any(char::is_control)
            && (self.cover.is_empty()
                || (self.cover.starts_with("/uploads/")
                    && !self.cover.starts_with("/uploads/proctor/")
                    && self.cover.split('?').next().is_some_and(|p| {
                        p.len() > 9
                            && !p.contains('%')
                            && p[9..]
                                .split('/')
                                .all(|c| !c.is_empty() && !c.starts_with('.'))
                    }))
                || Url::parse(&self.cover).is_ok_and(|u| {
                    u.scheme() == "https"
                        && u.has_host()
                        && u.username().is_empty()
                        && u.password().is_none()
                }))
    }
}
pub(super) async fn read_sharing(s: &AppState) -> Result<Sharing, ApiError> {
    let row: Option<String> =
        sqlx::query_scalar("SELECT value_json FROM ops_kv_state WHERE `key`='links.sharing'")
            .fetch_optional(&s.db)
            .await?;
    Ok(row
        .and_then(|raw| serde_json::from_str::<Sharing>(&raw).ok())
        .filter(Sharing::valid)
        .unwrap_or_default())
}
async fn settings(_: AuthUser, State(s): State<Shared>) -> Reply {
    Ok(ok(json!(read_sharing(&s).await?)))
}
async fn save_settings(
    _: AuthUser,
    State(s): State<Shared>,
    Json(mut data): Json<Sharing>,
) -> Reply {
    data.cover = data.cover.trim().into();
    data.title_template = data.title_template.trim().into();
    data.summary = data.summary.trim().into();
    if !data.valid() {
        return Err(ApiError::param_invalid(
            "请检查封面地址、标题模板和摘要长度",
        ));
    }
    let value = json!(data).to_string();
    sqlx::query("INSERT INTO ops_kv_state(`key`,value_json,updated_at) VALUES('links.sharing',?,UTC_TIMESTAMP()) ON DUPLICATE KEY UPDATE value_json=?,updated_at=UTC_TIMESTAMP()")
        .bind(&value).bind(&value).execute(&s.db).await?;
    s.startup.invalidate();
    Ok(ok(json!(data)))
}

#[derive(Deserialize)]
struct Filter {
    before: Option<i64>,
    code: Option<String>,
}
async fn history(_: AuthUser, State(s): State<Shared>, Query(q): Query<Filter>) -> Reply {
    let rows: Vec<(i64,String,String,String,chrono::NaiveDateTime,bool)> = sqlx::query_as(
        "SELECT a.id,a.slug,p.slug,p.title,a.created_at,IF(p.status=1 AND p.published_at<=UTC_TIMESTAMP(),1,0)
        FROM post_aliases a JOIN posts p ON p.id=a.post_id WHERE a.id<? ORDER BY a.id DESC LIMIT 51")
        .bind(q.before.unwrap_or(i64::MAX)).fetch_all(&s.db).await?;
    let items: Vec<_>=rows.iter().take(50).map(|(id,old,slug,title,created,active)|json!({
        "id":id,"old":old,"slug":slug,"title":title,"created_at":to_iso8601(*created),"active":active
    })).collect();
    Ok(ok(json!({"items":items,"more":rows.len()>50})))
}

async fn stats(_: AuthUser, State(s): State<Shared>, Query(q): Query<Filter>) -> Reply {
    let code = q.code.as_deref().unwrap_or_default();
    let rows:Vec<(chrono::NaiveDate,String,String,i64)>=sqlx::query_as(
        "SELECT day_utc,outcome,source,CAST(SUM(hits) AS SIGNED) FROM link_stats s JOIN platform_short_links l ON l.id=s.link_id
        WHERE day_utc>=UTC_DATE()-INTERVAL 29 DAY AND (?='' OR l.code=?) GROUP BY day_utc,outcome,source ORDER BY day_utc")
        .bind(code).bind(code).fetch_all(&s.db).await?;
    let top:Vec<(String,i64,i64)>=sqlx::query_as(
        "SELECT l.code,CAST(SUM(IF(outcome='visit',hits,0)) AS SIGNED) AS visits,CAST(SUM(IF(outcome IN ('expired','disabled','limit'),hits,0)) AS SIGNED) AS rejected
        FROM link_stats s JOIN platform_short_links l ON l.id=s.link_id WHERE day_utc>=UTC_DATE()-INTERVAL 29 DAY
        GROUP BY l.code ORDER BY rejected DESC,visits DESC,l.code LIMIT 20").fetch_all(&s.db).await?;
    Ok(ok(
        json!({"today":chrono::Utc::now().date_naive(),"rows":rows,"top":top}),
    ))
}

#[derive(Deserialize)]
struct Check {
    slug: String,
    urls: Vec<String>,
}

async fn check(_: AuthUser, State(s): State<Shared>, Json(data): Json<Check>) -> Reply {
    if data.urls.len() > 100 || data.slug.len() > 1024 {
        return Err(ApiError::param_invalid("每次最多检查 100 个地址"));
    }
    let base = Url::parse(&s.config.post_url(&data.slug))
        .map_err(|_| ApiError::param_invalid("站点地址无效"))?;
    let modules = crate::modules::portal::try_read_modules(&s).await?;
    let mut result = Vec::new();
    for raw in data.urls {
        let status = match base.join(&raw) {
            Ok(url) if matches!(url.scheme(), "mailto" | "tel") => "skip",
            Ok(url)
                if !raw.trim().is_empty()
                    && matches!(url.scheme(), "https" | "http")
                    && url.username().is_empty()
                    && url.password().is_none() =>
            {
                inspect(&s, &modules, url).await?
            }
            _ => "invalid",
        };
        result.push(status);
    }
    Ok(ok(json!(result)))
}

async fn inspect(
    s: &AppState,
    m: &crate::modules::portal::PlatformModules,
    url: Url,
) -> Result<&'static str, ApiError> {
    let mut area = None;
    for key in ["blog", "share", "home"] {
        let origin = if key == "home" {
            s.config.site_url.clone()
        } else {
            s.config.area_url(key)
        };
        if let Ok(base) = Url::parse(&origin) {
            if url.host_str() == base.host_str() && url.port() == base.port() {
                if let Some(rest) = url.path().strip_prefix(base.path().trim_end_matches('/')) {
                    if rest.is_empty() || rest.starts_with('/') {
                        area = Some((key, rest.trim_matches('/')));
                        break;
                    }
                }
            }
        }
    }
    let Some((key, raw)) = area else {
        return Ok("external");
    };
    let Ok(path) = percent_encoding::percent_decode_str(raw).decode_utf8() else {
        return Ok("invalid");
    };
    let path = path.as_ref();
    if let Some(rel) = path.strip_prefix("uploads/") {
        if rel.starts_with("proctor/")
            || rel.contains('\\')
            || rel.split('/').any(|c| c.is_empty() || c.starts_with('.'))
        {
            return Ok("invalid");
        }
        let root = &s.config.upload_dir;
        let Ok(file) = tokio::fs::canonicalize(root.join(rel)).await else {
            return Ok("image");
        };
        if !tokio::fs::canonicalize(root)
            .await
            .is_ok_and(|r| file.starts_with(r))
        {
            return Ok("invalid");
        }
        return Ok(
            if tokio::fs::metadata(file).await.is_ok_and(|m| m.is_file()) {
                "ok"
            } else {
                "image"
            },
        );
    }
    if let Some(code) = path.strip_prefix("go/") {
        let ok:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM platform_short_links WHERE code=? AND enabled=1 AND (expires_at IS NULL OR expires_at>UTC_TIMESTAMP()) AND (max_clicks IS NULL OR clicks<max_clicks))").bind(code).fetch_one(&s.db).await?;
        return Ok(if ok { "ok" } else { "short" });
    }
    let valid = match (key, path) {
        ("blog", _) if !m.enable_blog => false,
        ("share", _) if !m.enable_share => false,
        (_, "") | ("home", "about") | ("blog", "search" | "archive") => true,
        ("home", "cube") => m.enable_tools,
        ("home", "portal") => m.enable_portal,
        ("blog", p) if p.starts_with("archive/") => p[8..]
            .parse::<u16>()
            .is_ok_and(|y| (1900..=9999).contains(&y)),
        ("blog", slug) if !slug.contains('/') => {
            let current:Option<String>=sqlx::query_scalar("SELECT slug FROM posts WHERE (slug=? OR id=(SELECT post_id FROM post_aliases WHERE slug=?)) AND status=1 AND published_at<=UTC_TIMESTAMP() LIMIT 1")
                .bind(slug).bind(slug).fetch_optional(&s.db).await?;
            return Ok(match current {
                Some(name) if name != slug => "moved",
                Some(_) => "ok",
                None => "missing",
            });
        }
        ("share", p) if p.starts_with("moment/") => {
            let id = p[7..].parse::<i64>().unwrap_or(0);
            sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM shares WHERE id=?)")
                .bind(id)
                .fetch_one(&s.db)
                .await?
        }
        ("home", p) if p.contains('.') || p.contains('/') => return Ok("skip"),
        _ => false,
    };
    Ok(if valid { "ok" } else { "missing" })
}
