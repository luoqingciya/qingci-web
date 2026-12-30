//! Bounded SSE conversion. Keep the first upstream error as an HTTP response,
//! send comments during slow requests, and stop reading when the client leaves.
use super::*;
use adapter::{reason, text, Usage};
use axum::body::Bytes;
use tokio::sync::mpsc;
type Sender = mpsc::Sender<Inference<Bytes>>;
pub(super) struct Format {
    model: String,
    kind: String,
    plain: bool,
    include: bool,
    id: String,
    created: i64,
    stop: Option<&'static str>,
    started: bool,
}
impl Format {
    pub fn new(model: String, kind: String, plain: bool, include: bool) -> Self {
        Self {
            model,
            kind,
            plain,
            include,
            id: format!("chatcmpl-{}", random_code(24)),
            created: chrono::Utc::now().timestamp(),
            stop: None,
            started: false,
        }
    }
    fn chunk(&self, delta: Value, finish: Option<&str>, usage: Option<&Usage>) -> String {
        let mut v = json!({"id":self.id,"created":self.created,"model":self.model,"object":"chat.completion.chunk",
            "choices":[{"index":0,"delta":delta,"finish_reason":finish}]});
        if let Some(u) = usage {
            v["usage"] = u.json();
            v["choices"] = json!([])
        }
        format!("data: {v}\n\n")
    }
    fn finish(&self, u: &Usage) -> String {
        if self.plain {
            return String::new();
        }
        let mut r = self.chunk(json!({}), Some(self.stop.unwrap_or("stop")), None);
        if self.include {
            r.push_str(&self.chunk(json!({}), None, Some(u)))
        }
        r.push_str("data: [DONE]\n\n");
        r
    }
    fn event(&mut self, v: &Value, usage: &mut Usage) -> Inference<(String, bool)> {
        let mut body = "";
        let mut thought = "";
        let mut end = false;
        let ty = text(v.get("event_type").unwrap_or(&v["type"]));
        if ty == "error" || !v["error"].is_null() || ty == "interaction.failed" {
            return Err(upstream());
        }
        usage.read(&v["usage"]);
        let d = &v["delta"];
        match self.kind.as_str() {
            "anthropic" => match ty {
                "message_start" => usage.read(&v["message"]["usage"]),
                "content_block_start" => body = text(&v["content_block"]["text"]),
                "content_block_delta" if d["type"] == "text_delta" => body = text(&d["text"]),
                "content_block_delta" if d["type"] == "thinking_delta" => {
                    thought = text(&d["thinking"])
                }
                "message_delta" => self.stop = Some(reason(&d["stop_reason"])),
                "message_stop" => end = true,
                _ => (),
            },
            "gemini" => match ty {
                "step.delta" | "content.delta" if d["type"] == "text" => body = text(&d["text"]),
                "step.delta" | "content.delta" if d["type"] == "thought_summary" => {
                    thought = text(d["content"].get("text").unwrap_or(&d["text"]))
                }
                "interaction.completed" => {
                    usage.read(&v["interaction"]["usage"]);
                    end = true
                }
                _ => (),
            },
            _ => {
                let c = &v["choices"][0];
                let delta = &c["delta"];
                body = text(&delta["content"]);
                thought = text(
                    delta
                        .get("reasoning_content")
                        .unwrap_or(&delta["reasoning"]),
                );
                if c["finish_reason"].is_string() {
                    self.stop = Some(reason(&c["finish_reason"]))
                }
            }
        }
        if body.is_empty() && (thought.is_empty() || self.plain) {
            return Ok((String::new(), end));
        }
        let mut result = String::new();
        if !self.started && !self.plain {
            result.push_str(&self.chunk(json!({"role":"assistant","content":""}), None, None))
        }
        self.started = true;
        if self.plain {
            result.push_str(body)
        } else {
            let mut delta = json!({});
            if !body.is_empty() {
                delta["content"] = json!(body)
            }
            if !thought.is_empty() {
                delta["reasoning_content"] = json!(thought)
            }
            result.push_str(&self.chunk(delta, None, None));
        }
        Ok((result, end))
    }
}
async fn send(out: &Sender, b: String) -> Inference<()> {
    if !b.is_empty() {
        out.send_timeout(Ok(Bytes::from(b)), Duration::from_secs(30))
            .await
            .map_err(|_| upstream())?
    }
    Ok(())
}
async fn relay(
    req: reqwest::RequestBuilder,
    f: &mut Format,
    usage: &mut Usage,
    out: &Sender,
) -> Inference<()> {
    let mut res = relay::open(req).await?;
    let mut line = Vec::new();
    let mut len = 0;
    let mut done = false;
    'outer: while let Some(chunk) = res.chunk().await.map_err(|_| upstream())? {
        len += chunk.len();
        if len > 32 * 1024 * 1024 {
            return Err(upstream());
        }
        for part in chunk.split_inclusive(|b| *b == b'\n') {
            line.extend_from_slice(part);
            if line.len() > 2 * 1024 * 1024 {
                return Err(upstream());
            }
            if !line.ends_with(b"\n") {
                continue;
            }
            if let Some(raw) = line.strip_prefix(b"data:") {
                let raw = std::str::from_utf8(raw).map_err(|_| upstream())?.trim();
                if raw == "[DONE]" {
                    done = true;
                    break 'outer;
                }
                if !raw.is_empty() {
                    let event = serde_json::from_str(raw).map_err(|_| upstream())?;
                    let (chunk, end) = f.event(&event, usage)?;
                    send(out, chunk).await?;
                    if end {
                        done = true;
                        break 'outer;
                    }
                }
            }
            line.clear()
        }
    }
    if !f.started || (!done && f.stop.is_none()) {
        return Err(upstream());
    }
    send(out, f.finish(usage)).await
}
pub(super) async fn start(
    s: Shared,
    permit: tokio::sync::OwnedSemaphorePermit,
    req: reqwest::RequestBuilder,
    mut format: Format,
    mut log: relay::Log,
) -> Inference<Response> {
    let plain = format.plain;
    let (tx, mut rx) = mpsc::channel(8);
    tokio::spawn(async move {
        let _permit = permit;
        let status = {
            let task = relay(req, &mut format, &mut log.usage, &tx);
            tokio::pin!(task);
            let mut tick = tokio::time::interval(Duration::from_secs(5));
            tick.tick().await;
            loop {
                tokio::select! {
                    biased;
                    result=&mut task=>{
                        match result {
                            Ok(())=>break 200,
                            Err(e)=>{
                                let status=e.0.as_u16();
                                let _=tx.send_timeout(Err(e),Duration::from_secs(5)).await;
                                break status
                            }
                        }
                    }
                    _=tx.closed()=>break 499,
                    _=tick.tick(),if !plain=>{let _=tx.try_send(Ok(Bytes::from_static(b": keep-alive\n\n")));}
                }
            }
        };
        drop(tx);
        log.save(&s, status).await;
    });
    let first = rx.recv().await.ok_or_else(upstream)??;
    let body = futures_util::stream::unfold((Some(first), rx), move |(head, mut rx)| async move {
        let chunk = match head {
            Some(b) => b,
            None => match rx.recv().await? {
                Ok(b) => b,
                Err(e) if plain => Bytes::from(format!("\n[网关错误] {}\n", e.2)),
                Err(e) => Bytes::from(format!("data: {}\n\ndata: [DONE]\n\n", e.json())),
            },
        };
        Some((Ok::<_, std::convert::Infallible>(chunk), (None, rx)))
    });
    let mime = if plain {
        "text/plain; charset=utf-8"
    } else {
        "text/event-stream; charset=utf-8"
    };
    Ok((
        [
            ("content-type", mime),
            ("x-accel-buffering", "no"),
            ("cache-control", "private, no-cache, no-store, no-transform"),
        ],
        Body::from_stream(body),
    )
        .into_response())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn streamed_usage_and_completion_are_translated() {
        let mut f = Format::new("route".into(), "anthropic".into(), false, true);
        let mut u = Usage::default();
        f.event(
            &json!({"type":"message_start","message":{"usage":{"input_tokens":8}}}),
            &mut u,
        )
        .unwrap();
        let (content, _) = f
            .event(
                &json!({"type":"content_block_delta","delta":{"type":"text_delta","text":"hello"}}),
                &mut u,
            )
            .unwrap();
        assert!(content.contains("hello"));
        f.event(&json!({"type":"message_delta","delta":{"stop_reason":"max_tokens"},"usage":{"output_tokens":9}}),&mut u).unwrap();
        let s = f.finish(&u);
        assert!(s.contains("length") && s.contains("17") && s.ends_with("data: [DONE]\n\n"));
        let mut g = Format::new("route".into(), "gemini".into(), false, true);
        let (thought,_)=g.event(&json!({"event_type":"step.delta","delta":{"type":"thought_summary","content":{"text":"brief"}}}),&mut u).unwrap();
        assert!(thought.contains("reasoning_content"));
        let (_,done)=g.event(&json!({"event_type":"interaction.completed","interaction":{"usage":{"total_input_tokens":15,"total_output_tokens":1}}}),&mut u).unwrap();
        assert!(done);
        assert_eq!(u.input, 15);
        assert!(g
            .event(
                &json!({"event_type":"error","error":{"message":"private"}}),
                &mut u
            )
            .is_err())
    }
}
