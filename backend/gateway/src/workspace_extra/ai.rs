use super::*;

#[derive(Deserialize)]
pub(super) struct Request {
    text: String,
    mode: Option<String>,
}

fn setting<'a>(cfg: &'a Value, key: &str) -> &'a str {
    cfg[key].as_str().unwrap_or_default().trim()
}
fn enabled(cfg: &Value) -> bool {
    cfg["ai_enabled"] == true
        && ["ai_base_url", "ai_api_key", "ai_model"]
            .iter()
            .all(|k| !setting(cfg, k).is_empty())
}
pub(super) async fn status(_: AuthUser, State(state): App) -> Result {
    Ok(private_response(
        json!({"enabled":crate::ai_gateway::assistant_enabled(&state).await? || enabled(&operations::runtime(&state).await?)}),
    ))
}

fn upstream() -> ApiError {
    ApiError::new(StatusCode::BAD_GATEWAY, 32004, "AI 服务调用失败")
}
async fn chat(
    state: &Arc<AppState>,
    system: &str,
    input: &str,
    temperature: f32,
) -> Result<String> {
    if crate::ai_gateway::assistant_enabled(state).await? {
        return crate::ai_gateway::assist(state, system, input, temperature).await;
    }
    let cfg = operations::runtime(state).await?;
    if !enabled(&cfg) {
        return Err(ApiError::new(StatusCode::FORBIDDEN, 32003, "AI 功能未启用"));
    }
    let url = format!(
        "{}/chat/completions",
        setting(&cfg, "ai_base_url").trim_end_matches('/')
    );
    let timeout = cfg["ai_timeout"].as_f64().unwrap_or(30.0).clamp(1.0, 180.0);
    let mut response = state
        .http_client
        .post(url)
        .bearer_auth(setting(&cfg, "ai_api_key"))
        .timeout(std::time::Duration::from_secs_f64(timeout))
        .json(
            &json!({"model":setting(&cfg,"ai_model"),"temperature":temperature,"messages":[
              {"role":"system","content":system},{"role":"user","content":input}
            ]}),
        )
        .send()
        .await
        .map_err(|_| upstream())?;
    if !response.status().is_success() {
        return Err(upstream());
    }
    let mut raw = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| upstream())? {
        if raw.len().saturating_add(chunk.len()) > 2 * 1024 * 1024 {
            return Err(upstream());
        }
        raw.extend_from_slice(&chunk);
    }
    let payload: Value = serde_json::from_slice(&raw).map_err(|_| upstream())?;
    payload
        .pointer("/choices/0/message/content")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(str::to_owned)
        .ok_or_else(upstream)
}

fn parse_reply(raw: &str, input: &str) -> Result<Value> {
    let fail = || ApiError::new(StatusCode::BAD_GATEWAY, 32004, "AI 返回内容无法解析为 JSON");
    let start = raw.find('{').ok_or_else(fail)?;
    let mut json = serde_json::Deserializer::from_str(&raw[start..]);
    let v = Value::deserialize(&mut json).map_err(|_| fail())?;
    let priority = v["priority"]
        .as_i64()
        .or_else(|| v["priority"].as_str()?.parse().ok())
        .unwrap_or(0)
        .clamp(0, 3);
    let title: String = v["title"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(input)
        .chars()
        .take(255)
        .collect();
    Ok(
        json!({"title":title,"description":v["description"].as_str().filter(|v|!v.is_empty()),
       "due_at":v["due_at"].as_str().filter(|v|!v.is_empty()),"priority":priority}),
    )
}
pub(super) async fn parse_todo(
    _: AuthUser,
    State(state): App,
    Json(body): Json<Request>,
) -> Result {
    if !(1..=500).contains(&body.text.chars().count()) {
        return Err(ApiError::param_invalid("待办内容应为 1 到 500 字"));
    }
    let system=format!("把用户的待办事项解析成一个 JSON 对象，仅输出 JSON。字段包括 title（简洁的任务标题）、description（补充说明或 null）、due_at（ISO 8601 截止时间或 null）、priority（0 无，1 低，2 中，3 高）。当前时间为 {}。",to_iso8601(Utc::now().naive_utc()));
    let reply = chat(&state, &system, &body.text, 0.1).await?;
    Ok(private_response(
        json!({"enabled":true,"parsed":parse_reply(&reply,&body.text)?}),
    ))
}
pub(super) async fn summarize(_: AuthUser, State(state): App, Json(body): Json<Request>) -> Result {
    if !(1..=20000).contains(&body.text.chars().count()) {
        return Err(ApiError::param_invalid("笔记内容应为 1 到 20000 字"));
    }
    let system = match body.mode.as_deref().unwrap_or("summary") {
        "summary" => "用简洁的中文将用户提供的笔记压缩成一句话摘要。只输出摘要。",
        "rewrite" => "用中文改写用户提供的笔记，使表达更清晰通顺。保持原意，只输出改写结果。",
        _ => return Err(ApiError::param_invalid("未知的笔记处理模式")),
    };
    let reply = chat(&state, system, &body.text, 0.3).await?;
    Ok(private_response(json!({"enabled":true,"result":reply})))
}

#[test]
fn parsed_todo() {
    let reply = parse_reply("结果 {\"priority\":\"8\",\"due_at\":null} 以上", "复查").unwrap();
    assert_eq!(
        reply,
        json!({"title":"复查","description":null,"due_at":null,"priority":3})
    );
    assert!(parse_reply("{invalid}", "复查").is_err());
}
