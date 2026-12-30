use super::*;
use access::{Grant, Principal};
use adapter::{text, Usage};
use axum::body::Bytes;

pub(super) struct Log {
    at: Instant,
    client: String,
    ip: String,
    model: String,
    provider: String,
    streaming: bool,
    pub usage: Usage,
}
impl Log {
    pub fn new(k: &Principal, model: &str, provider: &str, streaming: bool) -> Self {
        Self {
            at: Instant::now(),
            client: k.label.clone(),
            ip: k.ip.clone(),
            model: model.into(),
            provider: provider.into(),
            streaming,
            usage: Usage::default(),
        }
    }
    pub async fn save(&self, s: &AppState, status: u16) {
        let res=sqlx::query("INSERT INTO ai_usage(client,alias,provider,status,streaming,latency_ms,prompt_tokens,completion_tokens,ip,created_at)
          VALUES(?,?,?,?,?,?,?,?,?,UTC_TIMESTAMP())").bind(&self.client).bind(&self.model).bind(&self.provider)
          .bind(i32::from(status)).bind(self.streaming).bind(self.at.elapsed().as_millis() as i32)
          .bind(self.usage.input).bind(self.usage.output).bind(&self.ip).execute(&s.db).await;
        match res {
            Err(e) => tracing::warn!("AI usage log failed: {e}"),
            Ok(row) if row.last_insert_id() % 128 == 0 => {
                let _=sqlx::query("DELETE FROM ai_usage WHERE created_at<UTC_TIMESTAMP()-INTERVAL 30 DAY OR id<=? ORDER BY id LIMIT 512")
                  .bind(row.last_insert_id().saturating_sub(50000)).execute(&s.db).await;
            }
            _ => (),
        }
    }
}

fn http(p: &Provider, s: &AppState, body: Option<Value>) -> Inference<reqwest::RequestBuilder> {
    let kind = p.provider_type.as_str();
    let path = if body.is_none() {
        "models"
    } else {
        match kind {
            "anthropic" => "messages",
            "gemini" => "interactions",
            "openai_compat" => "chat/completions",
            _ => return Err(upstream()),
        }
    };
    let url = format!("{}/{path}", p.base_url);
    let mut req = match body {
        Some(v) => {
            let accept = if v["stream"] == true {
                "text/event-stream"
            } else {
                "application/json"
            };
            s.ai.http.post(url).header(header::ACCEPT, accept).json(&v)
        }
        None => s.ai.http.get(url),
    }
    .timeout(Duration::from_secs(p.timeout_sec.clamp(5, 600) as u64));
    let secret = if p.api_key_encrypted.is_empty() {
        String::new()
    } else {
        secrets::decrypt(&p.api_key_encrypted).map_err(|_| upstream())?
    };
    req = match kind {
        "anthropic" => req
            .header("x-api-key", secret)
            .header("anthropic-version", "2023-06-01"),
        "gemini" => req.header("x-goog-api-key", secret),
        _ if !secret.is_empty() => req.bearer_auth(secret),
        _ => req,
    };
    Ok(req)
}
pub(super) async fn open(req: reqwest::RequestBuilder) -> Inference<reqwest::Response> {
    let response = req.send().await.map_err(|e| {
        if e.is_timeout() {
            Failure(StatusCode::GATEWAY_TIMEOUT, "timeout", "上游响应超时")
        } else {
            upstream()
        }
    })?;
    if response.status().is_success() {
        return Ok(response);
    }
    Err(match response.status().as_u16() {
        429 => Failure(
            StatusCode::TOO_MANY_REQUESTS,
            "upstream_rate_limit",
            "上游限流或配额不足",
        ),
        400 | 422 => bad("上游拒绝了请求，请检查模型和输入参数"),
        401 | 403 => Failure(
            StatusCode::BAD_GATEWAY,
            "upstream_auth",
            "上游认证失败，请检查服务密钥",
        ),
        _ => upstream(),
    })
}
async fn read(req: reqwest::RequestBuilder) -> Inference<Value> {
    let mut res = open(req).await?;
    let mut raw = vec![];
    while let Some(b) = res.chunk().await.map_err(|_| upstream())? {
        if raw.len() + b.len() > 8 * 1024 * 1024 {
            return Err(upstream());
        }
        raw.extend_from_slice(&b)
    }
    serde_json::from_slice(&raw).map_err(|_| upstream())
}
pub(super) async fn probe(s: &AppState, mut p: Provider, model: &str) -> Inference<Vec<String>> {
    let _slot = access::slot(s)?;
    p.timeout_sec = p.timeout_sec.min(30);
    if !model.is_empty() {
        if model.chars().count() > 160 {
            return Err(bad("测试模型名称过长"));
        }
        let r = Route {
            id: 0,
            alias: String::new(),
            provider_id: p.id,
            upstream_model: model.into(),
            system_prompt: String::new(),
            default_max_tokens: Some(32),
            default_temperature: None,
            is_default: false,
            enabled: true,
        };
        let v = adapter::request(&p.provider_type, &r, &prompt("Reply with OK", ""), false)?;
        let reply = read(http(&p, s, Some(v))?).await?;
        adapter::response(&p.provider_type, &reply, &mut Usage::default())?;
        return Ok(vec![model.to_owned()]);
    }
    let reply = read(http(&p, s, None)?).await?;
    let list = reply
        .get("data")
        .unwrap_or(&reply["models"])
        .as_array()
        .ok_or_else(upstream)?;
    Ok(list
        .iter()
        .filter_map(|v| v["id"].as_str().or_else(|| v["name"].as_str()))
        .take(60)
        .map(|s| s.trim_start_matches("models/").chars().take(160).collect())
        .collect())
}

async fn resolve(s: &AppState, key: &Principal, v: &Value) -> Inference<(Route, Provider)> {
    if !v["model"].is_null() && !v["model"].is_string() {
        return Err(bad("请求模型必须是别名"));
    }
    let alias = text(&v["model"]).trim();
    let default = alias.is_empty() || alias == "default";
    if !default && !admin::valid_alias(alias) {
        return Err(bad("无效的模型别名"));
    }
    let mut tx = s.db.begin().await?;
    let route=sqlx::query_as::<_,Route>("SELECT * FROM ai_routes WHERE enabled=1 AND IF(?,is_default=1,alias=?) ORDER BY id LIMIT 1")
       .bind(default).bind(alias).fetch_optional(&mut *tx).await?
       .ok_or(Failure(StatusCode::NOT_FOUND,"model_not_found","请检查模型别名或默认路由"))?;
    if !key.permits(route.id) {
        return Err(Failure(
            StatusCode::FORBIDDEN,
            "model_not_allowed",
            "密钥无权使用该模型",
        ));
    }
    let provider =
        sqlx::query_as::<_, Provider>("SELECT * FROM ai_providers WHERE id=? AND enabled=1")
            .bind(route.provider_id)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or(Failure(
                StatusCode::SERVICE_UNAVAILABLE,
                "provider_unavailable",
                "上游服务已停用",
            ))?;
    tx.commit().await?;
    Ok((route, provider))
}
async fn complete(p: &Provider, req: reqwest::RequestBuilder, log: &mut Log) -> Inference<Value> {
    let reply = read(req).await?;
    let (message, finish) = adapter::response(&p.provider_type, &reply, &mut log.usage)?;
    Ok(
        json!({"id":format!("chatcmpl-{}",random_code(24)),"created":chrono::Utc::now().timestamp(),
      "object":"chat.completion","model":log.model,"choices":[{"index":0,"message":message,"finish_reason":finish}],"usage":log.usage.json()}),
    )
}
fn prompt(q: &str, model: &str) -> Value {
    json!({"model":model,"messages":[{"role":"user","content":q}],"stream":true})
}

pub(super) async fn assist(
    s: &Shared,
    system: &str,
    input: &str,
    temperature: f32,
) -> Inference<String> {
    let mut v = prompt(input, "");
    v["messages"] = json!([{"role":"system","content":system},{"role":"user","content":input}]);
    v["temperature"] = json!(temperature);
    let key = Principal::internal("站内助手");
    let _slot = access::slot(s)?;
    let (r, p) = resolve(s, &key, &v).await?;
    let mut log = Log::new(&key, &r.alias, &p.name, false);
    let req = http(
        &p,
        s,
        Some(adapter::request(&p.provider_type, &r, &v, false)?),
    )?;
    let result = complete(&p, req, &mut log).await;
    log.save(s, result.as_ref().err().map_or(200, |e| e.0.as_u16()))
        .await;
    let reply = result?;
    let answer = text(&reply["choices"][0]["message"]["content"]);
    if answer.is_empty() {
        return Err(upstream());
    }
    Ok(answer.to_owned())
}

async fn run(s: Shared, Grant(key, permit): Grant, v: Value, plain: bool) -> Inference<Response> {
    if !v["stream"].is_null() && !v["stream"].is_boolean() {
        return Err(bad("stream 必须为布尔值"));
    }
    let streaming = plain || v["stream"] == true;
    let (r, p) = match resolve(&s, &key, &v).await {
        Ok(target) => target,
        Err(e) => {
            Log::new(&key, "", "", streaming)
                .save(&s, e.0.as_u16())
                .await;
            return Err(e);
        }
    };
    let mut log = Log::new(&key, &r.alias, &p.name, streaming);
    let include = v["stream_options"]["include_usage"] == true;
    let request =
        adapter::request(&p.provider_type, &r, &v, streaming).and_then(|b| http(&p, &s, Some(b)));
    drop(v);
    let req = match request {
        Ok(req) => req,
        Err(e) => {
            log.save(&s, e.0.as_u16()).await;
            return Err(e);
        }
    };
    if streaming {
        let format = stream::Format::new(r.alias, p.provider_type, plain, include);
        return stream::start(s, permit, req, format, log).await;
    }
    let result = complete(&p, req, &mut log).await;
    log.save(&s, result.as_ref().err().map_or(200, |e| e.0.as_u16()))
        .await;
    Ok(Json(result?).into_response())
}
fn bytes(
    data: std::result::Result<Bytes, axum::extract::rejection::BytesRejection>,
) -> Inference<Bytes> {
    data.map_err(|_| {
        Failure(
            StatusCode::PAYLOAD_TOO_LARGE,
            "invalid_request_error",
            "请求无法读取或超过 16 MiB",
        )
    })
}
type Input = std::result::Result<Bytes, axum::extract::rejection::BytesRejection>;
pub(super) async fn chat(State(s): App, k: Grant, body: Input) -> Inference<Response> {
    let v = serde_json::from_slice(&bytes(body)?).map_err(|_| bad("请求不是有效的 JSON"))?;
    run(s, k, v, false).await
}
pub(super) async fn ask(State(s): App, k: Grant, body: Input) -> Inference<Response> {
    ask_model(State(s), k, Path(String::new()), body).await
}
pub(super) async fn ask_model(
    State(s): App,
    k: Grant,
    Path(model): Path<String>,
    body: Input,
) -> Inference<Response> {
    let raw = bytes(body)?;
    let q = std::str::from_utf8(&raw)
        .map_err(|_| bad("请发送 UTF-8 文本"))?
        .trim();
    if q.is_empty() {
        return Err(bad("问题不能为空"));
    }
    run(s, k, prompt(q, &model), true).await
}
