//! Build a new provider request from an allowlist. Never forward a caller's URL, headers or raw content block.
use super::*;
use base64::{engine::general_purpose::STANDARD, Engine};

pub(super) fn text(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}
fn media<'a>(v: &'a Value, url: &'a Value) -> Inference<(&'a str, &'a str)> {
    let (mime, data) = if let Some(url) = url.as_str() {
        url.strip_prefix("data:")
            .and_then(|s| s.split_once(";base64,"))
            .ok_or_else(|| bad("仅支持内嵌的 base64 附件，禁止外部 URL"))?
    } else {
        (text(&v["mime_type"]), text(&v["data"]))
    };
    let limit = 10 * 1024 * 1024;
    if data.is_empty()
        || data.len() > limit * 4 / 3 + 4
        || STANDARD.decode(data).map_or(true, |b| b.len() > limit)
    {
        return Err(bad("附件不是有效的 base64 或已超过 10 MiB"));
    }
    Ok((mime, data))
}
fn block(part: &Value, kind: &str) -> Inference<Value> {
    let (ty, mime, data) = match text(&part["type"]) {
        "text" | "input_text" | "output_text" => {
            return Ok(
                json!({"type":"text","text":part["text"].as_str().ok_or_else(||bad("缺少文本"))?}),
            )
        }
        "image_url" | "image" | "input_image" => {
            let img = &part["image_url"];
            let (mime, data) = media(part, if img.is_object() { &img["url"] } else { img })?;
            if !matches!(
                mime,
                "image/png" | "image/jpeg" | "image/gif" | "image/webp"
            ) {
                return Err(bad("仅支持 PNG、JPEG、WebP、GIF"));
            }
            ("image", mime, data)
        }
        "file" | "document" | "input_file" => {
            let file = part.get("file").unwrap_or(part);
            let (mime, data) = media(file, &file["file_data"])?;
            if mime != "application/pdf" {
                return Err(bad("仅支持 PDF 文档"));
            }
            ("document", mime, data)
        }
        "audio" | "input_audio" => {
            let a = part.get("input_audio").unwrap_or(part);
            let (mime, data) = media(a, &Value::Null)?;
            let mime = match if mime.is_empty() {
                text(&a["format"])
            } else {
                mime
            } {
                "mp3" | "audio/mpeg" | "audio/mp3" => "audio/mpeg",
                "wav" | "audio/wav" => "audio/wav",
                "ogg" | "audio/ogg" => "audio/ogg",
                "flac" | "audio/flac" => "audio/flac",
                "aac" | "audio/aac" => "audio/aac",
                _ => return Err(bad("不支持的音频格式")),
            };
            ("audio", mime, data)
        }
        _ => return Err(bad("不支持的消息内容类型")),
    };
    Ok(match kind {
        "anthropic" if ty == "audio" => return Err(bad("Claude 不支持音频输入")),
        "anthropic" => json!({"type":ty,"source":{"type":"base64","media_type":mime,"data":data}}),
        "gemini" => json!({"type":ty,"mime_type":mime,"data":data}),
        _ if ty == "image" => {
            json!({"type":"image_url","image_url":{"url":format!("data:{mime};base64,{data}")}})
        }
        _ if ty == "document" => {
            json!({"type":"file","file":{"filename":"document.pdf","file_data":format!("data:{mime};base64,{data}")}})
        }
        _ if matches!(mime, "audio/mpeg" | "audio/wav") => {
            json!({"type":"input_audio","input_audio":{"format":if mime=="audio/mpeg"{"mp3"}else{"wav"},"data":data}})
        }
        _ => return Err(bad("OpenAI 兼容音频需使用 MP3 或 WAV")),
    })
}
fn conversation(kind: &str, v: &Value, system: &str) -> Inference<(Vec<Value>, String)> {
    let messages = v
        .as_array()
        .filter(|a| !a.is_empty() && a.len() <= 256)
        .ok_or_else(|| bad("请提供 1 至 256 条消息"))?;
    let mut turns: Vec<Value> = vec![];
    let mut instructions = Vec::new();
    if !system.trim().is_empty() {
        instructions.push(system)
    }
    for msg in messages {
        let role = text(&msg["role"]);
        if !matches!(role, "user" | "assistant" | "system" | "developer" | "tool") {
            return Err(bad("消息角色无效"));
        }
        let data = &msg["content"];
        if matches!(role, "system" | "developer") {
            if let Some(parts) = data.as_array() {
                for p in parts {
                    if !matches!(text(&p["type"]), "text" | "input_text") {
                        return Err(bad("系统消息仅支持文本"));
                    }
                    instructions.push(text(&p["text"]));
                }
            } else {
                instructions.push(data.as_str().ok_or_else(|| bad("系统消息仅支持文本"))?)
            }
            continue;
        }
        let mut blocks = if let Some(s) = data.as_str() {
            vec![json!({"type":"text","text":s})]
        } else {
            let parts = data
                .as_array()
                .filter(|a| !a.is_empty() && a.len() <= 64)
                .ok_or_else(|| bad("消息内容无效"))?;
            if parts
                .iter()
                .filter(|p| !matches!(text(&p["type"]), "text" | "input_text" | "output_text"))
                .count()
                > 10
            {
                return Err(bad("单条消息最多 10 个附件"));
            }
            parts
                .iter()
                .map(|p| block(p, kind))
                .collect::<Inference<Vec<_>>>()?
        };
        let assistant = role == "assistant";
        if kind == "openai_compat" {
            let content = if data.is_string() {
                data.clone()
            } else {
                Value::Array(blocks)
            };
            turns.push(json!({"role":role,"content":content}));
        } else {
            let (field, who) = if kind == "gemini" {
                (
                    "type",
                    if assistant {
                        "model_output"
                    } else {
                        "user_input"
                    },
                )
            } else {
                ("role", if assistant { "assistant" } else { "user" })
            };
            if let Some(prev) = turns.last_mut().filter(|m| m[field] == who) {
                prev["content"].as_array_mut().unwrap().append(&mut blocks)
            } else {
                if turns.is_empty() && assistant && kind == "anthropic" {
                    turns.push(json!({"role":"user","content":[{"type":"text","text":"Continue"}]}))
                }
                turns.push(json!({(field):who,"content":blocks}));
            }
        }
    }
    if turns.is_empty() {
        return Err(bad("缺少对话消息"));
    }
    Ok((turns, instructions.join("\n\n")))
}

pub(super) fn request(kind: &str, r: &Route, v: &Value, stream: bool) -> Inference<Value> {
    let (mut turns, system) = conversation(kind, &v["messages"], &r.system_prompt)?;
    let mut body = json!({"model":r.upstream_model,"stream":stream});
    let mut config = json!({});
    let max = v
        .get("max_tokens")
        .filter(|v| !v.is_null())
        .or(v.get("max_completion_tokens"))
        .filter(|v| !v.is_null());
    let max = if let Some(n) = max {
        Some(
            n.as_i64()
                .filter(|n| (1..=200000).contains(n))
                .ok_or_else(|| bad("max_tokens 无效"))?,
        )
    } else {
        r.default_max_tokens.map(i64::from)
    };
    for (k, upper) in [("temperature", 2.0), ("top_p", 1.0)] {
        let n = if v[k].is_null() {
            if k == "temperature" {
                r.default_temperature
            } else {
                None
            }
        } else {
            Some(
                v[k].as_f64()
                    .filter(|n| (0.0..=upper).contains(n))
                    .ok_or_else(|| bad("采样参数不正确"))?,
            )
        };
        if let Some(n) = n {
            config[k] = json!(if kind == "anthropic" { n.min(1.) } else { n })
        }
    }
    if !v["stop"].is_null() {
        let stops = if v["stop"].is_string() {
            json!([v["stop"]])
        } else {
            v["stop"].clone()
        };
        if !stops
            .as_array()
            .is_some_and(|a| a.len() <= 16 && a.iter().all(Value::is_string))
        {
            return Err(bad("stop 参数无效"));
        }
        config[if kind == "openai_compat" {
            "stop"
        } else {
            "stop_sequences"
        }] = stops;
    }
    if kind == "gemini" {
        body["store"] = json!(false);
        if !system.is_empty() {
            body["system_instruction"] = json!(system)
        }
        body["input"] = if turns.len() == 1 && turns[0]["type"] == "user_input" {
            let mut parts = turns[0]["content"].take();
            if parts.as_array().is_some_and(|a| a.len() == 1) && parts[0]["type"] == "text" {
                parts[0]["text"].take()
            } else {
                parts
            }
        } else {
            Value::Array(turns)
        };
        if let Some(n) = max {
            config["max_output_tokens"] = json!(n)
        }
        if !config.as_object().unwrap().is_empty() {
            body["generation_config"] = config
        }
    } else {
        if kind == "anthropic" {
            if !system.is_empty() {
                body["system"] = json!(system)
            }
            body["max_tokens"] = json!(max.unwrap_or(4096));
        } else {
            if !system.is_empty() {
                turns.insert(0, json!({"role":"system","content":system}))
            }
            if let Some(n) = max {
                body[if v["max_tokens"].is_null() && !v["max_completion_tokens"].is_null() {
                    "max_completion_tokens"
                } else {
                    "max_tokens"
                }] = json!(n)
            }
            if stream {
                body["stream_options"] = json!({"include_usage":true})
            }
        }
        body["messages"] = Value::Array(turns);
        body.as_object_mut()
            .unwrap()
            .append(config.as_object_mut().unwrap());
    }
    Ok(body)
}

#[derive(Default)]
pub(super) struct Usage {
    pub input: i64,
    pub output: i64,
    total: i64,
}
impl Usage {
    pub fn read(&mut self, v: &Value) {
        for (dest, names) in [
            (
                &mut self.input,
                &["prompt_tokens", "input_tokens", "total_input_tokens"][..],
            ),
            (
                &mut self.output,
                &["completion_tokens", "output_tokens", "total_output_tokens"][..],
            ),
            (&mut self.total, &["total_tokens"][..]),
        ] {
            if let Some(n) = names.iter().find_map(|k| v[k].as_i64()) {
                *dest = n.clamp(0, 1_000_000_000)
            }
        }
    }
    pub fn json(&self) -> Value {
        json!({"prompt_tokens":self.input,"completion_tokens":self.output,"total_tokens":self.total.max(self.input+self.output)})
    }
}
fn blocks(v: &Value) -> String {
    v.as_array()
        .into_iter()
        .flatten()
        .filter(|b| b["type"] == "text")
        .map(|b| text(&b["text"]))
        .collect()
}
pub(super) fn reason(v: &Value) -> &'static str {
    match text(v) {
        "max_tokens" | "length" => "length",
        "content_filter" => "content_filter",
        "tool_calls" => "tool_calls",
        _ => "stop",
    }
}
pub(super) fn response(
    kind: &str,
    v: &Value,
    usage: &mut Usage,
) -> Inference<(Value, &'static str)> {
    usage.read(&v["usage"]);
    let mut message = json!({"role":"assistant"});
    let (content, stop) = match kind {
        "anthropic" => (blocks(&v["content"]), reason(&v["stop_reason"])),
        "gemini" => {
            let mut out = text(&v["output_text"]).to_owned();
            if out.is_empty() {
                out = blocks(&v["outputs"])
            }
            if out.is_empty() {
                out = v["steps"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|s| s["type"] == "model_output")
                    .map(|s| blocks(&s["content"]))
                    .collect()
            }
            (out, "stop")
        }
        _ => {
            let c = &v["choices"][0];
            let msg = &c["message"];
            if let Some(r) = msg["reasoning_content"].as_str() {
                message["reasoning_content"] = json!(r)
            }
            (
                text(&msg["content"]).to_owned(),
                reason(&c["finish_reason"]),
            )
        }
    };
    if content.is_empty() && message["reasoning_content"].is_null() {
        return Err(upstream());
    }
    message["content"] = json!(content);
    Ok((message, stop))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn route() -> Route {
        Route {
            id: 1,
            alias: "demo".into(),
            provider_id: 2,
            upstream_model: "actual".into(),
            system_prompt: "rules".into(),
            default_max_tokens: Some(256),
            default_temperature: Some(0.5),
            is_default: true,
            enabled: true,
        }
    }
    #[test]
    fn native_roles_multimodal_and_options() {
        let v = json!({"temperature":1.3,"top_p":0.5,"stop":"stop","max_completion_tokens":30,"messages":[
         {"role":"system","content":"extra"},{"role":"user","content":"hey"},
         {"role":"user","content":[{"type":"image_url","image_url":{"url":"data:image/png;base64,YQ=="}},{"type":"file","file":{"file_data":"data:application/pdf;base64,Yg=="}}]},
         {"role":"assistant","content":"hello"},{"role":"user","content":"what?"}]});
        let g = request("gemini", &route(), &v, true).unwrap();
        assert_eq!(g["system_instruction"], "rules\n\nextra");
        assert_eq!(g["input"][0]["content"][1]["type"], "image");
        assert_eq!(g["input"][1]["type"], "model_output");
        assert_eq!(g["generation_config"]["max_output_tokens"], 30);
        assert_eq!(g["store"], false);
        let c = request("anthropic", &route(), &v, true).unwrap();
        assert_eq!(c["messages"].as_array().unwrap().len(), 3);
        assert_eq!(
            c["messages"][0]["content"][2]["source"]["media_type"],
            "application/pdf"
        );
        assert_eq!(c["temperature"], 1.0);
        assert_eq!(c["stop_sequences"], json!(["stop"]));
        let o = request("openai_compat", &route(), &v, false).unwrap();
        assert_eq!(o["model"], "actual");
        assert_eq!(o["max_completion_tokens"], 30);
        assert_eq!(o["messages"][0]["content"], "rules\n\nextra");
    }
    #[test]
    fn rejects_unsafe_media_and_invalid_sampling() {
        for url in [
            "https://example.org/img",
            "file:///etc/passwd",
            "data:image/svg+xml;base64,YQ==",
            "data:image/png;base64,***",
        ] {
            assert!(block(
                &json!({"type":"image_url","image_url":{"url":url}}),
                "gemini"
            )
            .is_err())
        }
        let audio = json!({"type":"input_audio","input_audio":{"data":"YQ==","format":"mp3"}});
        assert_eq!(block(&audio, "gemini").unwrap()["mime_type"], "audio/mpeg");
        assert!(block(&audio, "anthropic").is_err());
        assert!(request(
            "openai_compat",
            &route(),
            &json!({"temperature":3,"messages":[{"role":"user","content":"ok"}]}),
            true
        )
        .is_err())
    }
    #[test]
    fn native_nonstream_replies() {
        let mut u = Usage::default();
        let (m,finish)=response("gemini",&json!({"steps":[{"type":"model_output","content":[{"type":"text","text":"A"},{"type":"text","text":"B"}]}],"usage":{"total_input_tokens":1,"total_output_tokens":2}}),&mut u).unwrap();
        assert_eq!(m["content"], "AB");
        assert_eq!(finish, "stop");
        assert_eq!(u.json()["total_tokens"], 3);
        let (m,finish)=response("anthropic",&json!({"content":[{"type":"thinking","thinking":"ignore"},{"type":"text","text":"ok"}],"stop_reason":"max_tokens"}),&mut Usage::default()).unwrap();
        assert_eq!(m["content"], "ok");
        assert_eq!(finish, "length")
    }
}
