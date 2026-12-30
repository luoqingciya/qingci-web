use super::*;
use sqlx::Row;

pub(super) fn router() -> Router<Shared> {
    Router::new()
        .route("/", get(overview))
        .route("/settings", post(settings))
        .route("/providers", post(provider))
        .route("/providers/{id}/test", post(test))
        .route("/routes", post(route))
        .route("/keys", post(key))
        .route("/{kind}/{id}", delete(remove))
        .route("/sessions", post(access::issue))
        .route("/sessions/{id}", delete(access::revoke))
        .route("/logs", get(logs).delete(clear))
}
async fn overview(_: AuthUser, State(s): App) -> Result {
    let providers = sqlx::query_as::<_, Provider>("SELECT * FROM ai_providers ORDER BY id")
        .fetch_all(&s.db)
        .await?
        .into_iter()
        .map(|p| {
            let mut v = json!(p);
            v["has_key"] = json!(!p.api_key_encrypted.is_empty());
            v
        })
        .collect::<Vec<_>>();
    let routes = sqlx::query_as::<_, Route>("SELECT * FROM ai_routes ORDER BY is_default DESC,id")
        .fetch_all(&s.db)
        .await?;
    let keys = sqlx::query_as::<_, Key>("SELECT * FROM ai_keys ORDER BY id DESC")
        .fetch_all(&s.db)
        .await?;
    let stats:(i64,i64,i64,i64)=sqlx::query_as("SELECT COUNT(*),COUNT(IF(status>=400,1,NULL)),CAST(COALESCE(SUM(prompt_tokens+completion_tokens),0) AS SIGNED),CAST(COALESCE(AVG(latency_ms),0) AS SIGNED) FROM ai_usage WHERE created_at>=UTC_TIMESTAMP()-INTERVAL 1 DAY").fetch_one(&s.db).await?;
    Ok(ok(
        json!({"providers":providers,"routes":routes,"keys":keys,"sessions":s.ai.access.list(),
    "settings":operations::kv(&s,SETTINGS).await?,"stats":{"calls":stats.0,"errors":stats.1,"tokens":stats.2,"latency_ms":stats.3}}),
    ))
}

async fn saved(s: &Shared, user: &AuthUser, c: &Client, kind: &str, val: Value) -> Result {
    operations::audit(s, "ai", "change", &user.username, &c.ip, kind, "").await;
    Ok(ok(val))
}
#[derive(Deserialize)]
struct Settings {
    name: String,
    assistant: bool,
}
async fn settings(user: AuthUser, c: Client, State(s): App, Json(v): Json<Settings>) -> Result {
    bounded(&v.name, 80)?;
    if v.assistant && !sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT 1 FROM ai_routes r JOIN ai_providers p ON p.id=r.provider_id WHERE r.enabled AND r.is_default AND p.enabled)").fetch_one(&s.db).await?{
        return Err(invalid("请先设置可用的默认路由"))
    }
    let mut conn = s.db.acquire().await?;
    operations::set_kv(
        &mut conn,
        SETTINGS,
        &json!({"name":v.name.trim(),"assistant":v.assistant}),
    )
    .await?;
    drop(conn);
    saved(&s, &user, &c, "网关设置", json!(true)).await
}
fn bounded(v: &str, n: usize) -> Result<()> {
    if v.trim().is_empty() || v.chars().count() > n || v.chars().any(char::is_control) {
        return Err(invalid("名称或模型无效"));
    }
    Ok(())
}
fn conflict(e: sqlx::Error) -> ApiError {
    if e.as_database_error()
        .is_some_and(|d| d.is_unique_violation() || d.is_foreign_key_violation())
    {
        ApiError::conflict("名称重复或仍有模型路由引用该服务")
    } else {
        e.into()
    }
}
#[derive(Deserialize)]
struct ProviderInput {
    id: Option<i64>,
    name: String,
    provider_type: String,
    base_url: String,
    #[serde(default)]
    api_key: String,
    #[serde(default)]
    clear_key: bool,
    timeout_sec: i32,
    enabled: bool,
    #[serde(default)]
    notes: String,
}
fn base_url(url: &str, kind: &str) -> Result<String> {
    let default = match kind {
        "openai_compat" => "https://api.openai.com/v1",
        "anthropic" => "https://api.anthropic.com/v1",
        "gemini" => "https://generativelanguage.googleapis.com/v1beta",
        _ => return Err(invalid("不支持的上游协议")),
    };
    let url = if url.trim().is_empty() {
        default
    } else {
        url.trim()
    };
    let err = || invalid("上游地址必须是 HTTP(S) 服务根地址，不能包含凭据、查询参数或片段");
    if url.len() > 512 || url.contains(char::is_whitespace) {
        return Err(err());
    }
    let parsed = reqwest::Url::parse(url).map_err(|_| err())?;
    if !matches!(parsed.scheme(), "http" | "https")
        || parsed.host_str().is_none()
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.query().is_some()
        || parsed.fragment().is_some()
    {
        return Err(err());
    }
    let mut base = parsed.as_str().trim_end_matches('/').to_owned();
    if kind != "openai_compat" && !base.ends_with("/v1") && !base.ends_with("/v1beta") {
        base.push_str(if kind == "gemini" { "/v1beta" } else { "/v1" });
    }
    if base.len() > 512 {
        return Err(err());
    }
    Ok(base)
}
async fn provider(
    user: AuthUser,
    c: Client,
    State(s): App,
    Json(v): Json<ProviderInput>,
) -> Result {
    bounded(&v.name, 64)?;
    if !(5..=600).contains(&v.timeout_sec)
        || v.notes.chars().count() > 500
        || v.api_key.len() > 1024
        || v.api_key.contains(char::is_control)
    {
        return Err(invalid("请检查超时、备注或密钥"));
    }
    let base = base_url(&v.base_url, &v.provider_type)?;
    let mut tx = s.db.begin().await?;
    let old = if let Some(id) = v.id {
        Some(
            sqlx::query_as::<_, Provider>("SELECT * FROM ai_providers WHERE id=? FOR UPDATE")
                .bind(id)
                .fetch_optional(&mut *tx)
                .await?
                .ok_or_else(missing)?,
        )
    } else {
        None
    };
    let encrypted = if v.clear_key {
        String::new()
    } else if !v.api_key.trim().is_empty() {
        secrets::encrypt(v.api_key.trim())?
    } else if let Some(o) = old {
        if !o.api_key_encrypted.is_empty()
            && (o.base_url != base || o.provider_type != v.provider_type)
        {
            return Err(invalid("更换上游地址或协议时，请重新输入或清除密钥"));
        }
        o.api_key_encrypted
    } else {
        String::new()
    };
    if encrypted.is_empty() && v.provider_type != "openai_compat" {
        return Err(invalid("该上游需要 API Key"));
    }
    let query = if v.id.is_some() {
        "UPDATE ai_providers SET name=?,provider_type=?,base_url=?,api_key_encrypted=?,timeout_sec=?,enabled=?,notes=? WHERE id=?"
    } else {
        "INSERT INTO ai_providers(name,provider_type,base_url,api_key_encrypted,timeout_sec,enabled,notes,id) VALUES(?,?,?,?,?,?,?,?)"
    };
    let row = sqlx::query(query)
        .bind(v.name.trim())
        .bind(v.provider_type)
        .bind(base)
        .bind(encrypted)
        .bind(v.timeout_sec)
        .bind(v.enabled)
        .bind(v.notes)
        .bind(v.id)
        .execute(&mut *tx)
        .await
        .map_err(conflict)?;
    tx.commit().await?;
    saved(
        &s,
        &user,
        &c,
        "上游服务",
        json!({"id":v.id.unwrap_or(row.last_insert_id() as i64)}),
    )
    .await
}

#[derive(Deserialize)]
struct RouteInput {
    id: Option<i64>,
    alias: String,
    provider_id: i64,
    upstream_model: String,
    #[serde(default)]
    system_prompt: String,
    default_max_tokens: Option<i32>,
    default_temperature: Option<f64>,
    is_default: bool,
    enabled: bool,
}
pub(super) fn valid_alias(alias: &str) -> bool {
    alias.len() <= 80
        && alias
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphanumeric)
        && alias
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._:/-".contains(&b))
}
async fn route(user: AuthUser, c: Client, State(s): App, Json(v): Json<RouteInput>) -> Result {
    bounded(&v.upstream_model, 160)?;
    if v.alias == "default" || !valid_alias(&v.alias) {
        return Err(invalid(
            "别名须以字母或数字开头，最多 80 字符，可用 . _ : / -",
        ));
    }
    if v.system_prompt.chars().count() > 8000
        || v.default_max_tokens
            .is_some_and(|n| !(1..=200000).contains(&n))
        || v.default_temperature
            .is_some_and(|n| !(0.0..=2.0).contains(&n))
    {
        return Err(invalid("系统提示或生成参数超出范围"));
    }
    let mut tx = s.db.begin().await?;
    let ids: Vec<i64> = sqlx::query_scalar("SELECT id FROM ai_routes FOR UPDATE")
        .fetch_all(&mut *tx)
        .await?;
    if v.id.is_some_and(|id| !ids.contains(&id)) {
        return Err(missing());
    }
    let default = v.enabled && (v.is_default || ids.is_empty());
    if default {
        sqlx::query("UPDATE ai_routes SET is_default=0 WHERE is_default=1")
            .execute(&mut *tx)
            .await?;
    }
    let query = if v.id.is_some() {
        "UPDATE ai_routes SET alias=?,provider_id=?,upstream_model=?,system_prompt=?,default_max_tokens=?,default_temperature=?,is_default=?,enabled=? WHERE id=?"
    } else {
        "INSERT INTO ai_routes(alias,provider_id,upstream_model,system_prompt,default_max_tokens,default_temperature,is_default,enabled,id) VALUES(?,?,?,?,?,?,?,?,?)"
    };
    let row = sqlx::query(query)
        .bind(v.alias)
        .bind(v.provider_id)
        .bind(v.upstream_model.trim())
        .bind(v.system_prompt)
        .bind(v.default_max_tokens)
        .bind(v.default_temperature)
        .bind(default)
        .bind(v.enabled)
        .bind(v.id)
        .execute(&mut *tx)
        .await
        .map_err(conflict)?;
    tx.commit().await?;
    saved(
        &s,
        &user,
        &c,
        "模型路由",
        json!({"id":v.id.unwrap_or(row.last_insert_id() as i64)}),
    )
    .await
}
#[derive(Deserialize)]
struct KeyInput {
    id: Option<i64>,
    name: String,
    route_ids: Vec<i64>,
    rate_limit_rpm: i32,
    enabled: bool,
}
async fn key(user: AuthUser, c: Client, State(s): App, Json(v): Json<KeyInput>) -> Result {
    bounded(&v.name, 80)?;
    if !(0..=10000).contains(&v.rate_limit_rpm) || v.route_ids.len() > 500 {
        return Err(invalid("密钥限额或路由数量超出范围"));
    }
    let routes: Vec<i64> = sqlx::query_scalar("SELECT id FROM ai_routes")
        .fetch_all(&s.db)
        .await?;
    if v.route_ids.iter().any(|id| !routes.contains(id)) {
        return Err(invalid("指定的模型路由已不存在，请重新选择"));
    }
    let ids = json!(v.route_ids).to_string();
    let result = if let Some(id) = v.id {
        let row = sqlx::query(
            "UPDATE ai_keys SET name=?,route_ids=?,rate_limit_rpm=?,enabled=? WHERE id=?",
        )
        .bind(v.name.trim())
        .bind(ids)
        .bind(v.rate_limit_rpm)
        .bind(v.enabled)
        .bind(id)
        .execute(&s.db)
        .await?;
        if row.rows_affected() == 0 {
            return Err(missing());
        }
        json!({"id":id})
    } else {
        let token = format!("gw-{}", random_code(48));
        let row=sqlx::query("INSERT INTO ai_keys(name,digest,prefix,route_ids,rate_limit_rpm,enabled,created_at) VALUES(?,?,?,?,?,?,UTC_TIMESTAMP())")
            .bind(v.name.trim()).bind(auth::sha256_hex(&token)).bind(&token[..10]).bind(ids).bind(v.rate_limit_rpm).bind(v.enabled).execute(&s.db).await?;
        json!({"id":row.last_insert_id(),"key":token})
    };
    saved(&s, &user, &c, "设备密钥", result).await
}
async fn remove(
    user: AuthUser,
    c: Client,
    State(s): App,
    Path((kind, id)): Path<(String, i64)>,
) -> Result {
    let sql = match kind.as_str() {
        "providers" => "DELETE FROM ai_providers WHERE id=?",
        "routes" => "DELETE FROM ai_routes WHERE id=?",
        "keys" => "DELETE FROM ai_keys WHERE id=?",
        _ => return Err(missing()),
    };
    if sqlx::query(sql)
        .bind(id)
        .execute(&s.db)
        .await
        .map_err(conflict)?
        .rows_affected()
        == 0
    {
        return Err(missing());
    }
    saved(&s, &user, &c, &format!("删除 {kind} #{id}"), json!(true)).await
}
#[derive(Deserialize)]
struct Probe {
    model: Option<String>,
}
async fn test(_: AuthUser, State(s): App, Path(id): Path<i64>, Json(v): Json<Probe>) -> Result {
    let p = sqlx::query_as::<_, Provider>("SELECT * FROM ai_providers WHERE id=?")
        .bind(id)
        .fetch_optional(&s.db)
        .await?
        .ok_or_else(missing)?;
    let start = Instant::now();
    let models = relay::probe(&s, p, v.model.as_deref().unwrap_or_default().trim())
        .await
        .map_err(|e| ApiError::new(e.0, 32004, e.2))?;
    Ok(ok(
        json!({"latency_ms":start.elapsed().as_millis(),"models":models}),
    ))
}
#[derive(Deserialize)]
struct Filter {
    model: Option<String>,
    before: Option<i64>,
}
async fn logs(_: AuthUser, State(s): App, Query(q): Query<Filter>) -> Result {
    let model = q.model.unwrap_or_default();
    let rows = sqlx::query(
        "SELECT * FROM ai_usage WHERE id<? AND (?='' OR alias=?) ORDER BY id DESC LIMIT 50",
    )
    .bind(q.before.unwrap_or(i64::MAX))
    .bind(&model)
    .bind(&model)
    .fetch_all(&s.db)
    .await?;
    let mut out = vec![];
    for r in rows {
        out.push(json!({"id":r.get::<i64,_>("id"),"alias":r.get::<String,_>("alias"),"provider":r.get::<String,_>("provider"),
         "ip":r.get::<String,_>("ip"),"client":r.get::<String,_>("client"),"status":r.get::<i32,_>("status"),"streaming":r.get::<bool,_>("streaming"),
         "latency_ms":r.get::<i32,_>("latency_ms"),"prompt_tokens":r.get::<i64,_>("prompt_tokens"),"completion_tokens":r.get::<i64,_>("completion_tokens"),
         "created_at":crate::response::to_iso8601(r.get("created_at"))}))
    }
    Ok(ok(json!(out)))
}
async fn clear(user: AuthUser, c: Client, State(s): App) -> Result {
    sqlx::query("DELETE FROM ai_usage").execute(&s.db).await?;
    saved(&s, &user, &c, "清空调用日志", json!(true)).await
}
