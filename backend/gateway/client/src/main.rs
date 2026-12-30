//! Standalone Rust terminal client. No shell interpolation or execution of model output.
use base64::{engine::general_purpose::STANDARD, Engine};
use reqwest::blocking::{Client, Response};
use serde_json::{json, Value};
use std::{
    env, fs,
    io::{self, BufRead, IsTerminal, Read, Write},
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const HELP: &str = "ai login <网关 Base URL> | logout | ls | use [别名] | status | update
ai [@别名] [-c] [-f 文件] [-p] [--think] [-x] [问题]
-c 接续对话，-p 粘贴截图，-x 仅生成命令，不自动执行。可通过管道输入。
交互模式支持 /m 别名、/f 文件、/p、/c、/q。环境变量 AIGW_URL、AIGW_API_KEY、AIGW_MODEL。";
fn home() -> Result<PathBuf> {
    let root = env::var_os("AIGW_HOME")
        .map(PathBuf::from)
        .or_else(|| {
            env::var_os("HOME")
                .or_else(|| env::var_os("USERPROFILE"))
                .map(|p| PathBuf::from(p).join(".qingci-ai"))
        })
        .ok_or("无法定位用户目录")?;
    fs::create_dir_all(&root)?;
    Ok(root)
}
fn read(path: &Path) -> Result<Value> {
    if !path.exists() {
        return Ok(json!({}));
    }
    Ok(serde_json::from_slice(&fs::read(path)?)?)
}
fn write(path: &Path, data: &Value) -> Result<()> {
    let mut opts = fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    let mut f = opts.open(&tmp)?;
    f.write_all(&serde_json::to_vec(data)?)?;
    drop(f);
    fs::rename(tmp, path)?;
    Ok(())
}
fn validated(raw: &str) -> Result<String> {
    let url = reqwest::Url::parse(raw)?;
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err("请填写正确的网关地址".into());
    }
    Ok(if url.path() == "/" {
        format!("{}api/v1/ai", url)
    } else {
        url.as_str().trim_end_matches('/').into()
    })
}
fn clean(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
        .collect()
}
fn checked(r: Response) -> Result<Response> {
    let status = r.status();
    if status.is_success() {
        return Ok(r);
    }
    let obj = r.json::<Value>().unwrap_or_default();
    Err(format!(
        "{status} {}",
        clean(obj["error"]["message"].as_str().unwrap_or("网关请求失败"))
    )
    .into())
}
struct Session {
    http: Client,
    base: String,
    key: String,
    model: String,
    think: bool,
    history: Vec<Value>,
    path: PathBuf,
}
impl Session {
    fn update(&self) -> Result<()> {
        let url = reqwest::Url::parse(&self.base)?;
        if url.scheme() != "https"
            && !matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"))
        {
            return Err("更新客户端需要可信的 HTTPS 网关".into());
        }
        if !io::stdin().is_terminal()
            || line(&format!(
                "将从 {} 下载源码并使用 Cargo 安装，仅信任该站点时输入 yes",
                self.base
            ))? != "yes"
        {
            return Err("更新已取消".into());
        }
        let dir = tempfile::tempdir()?;
        fs::create_dir(dir.path().join("src"))?;
        for (file, dest) in [
            ("Cargo.toml", "Cargo.toml"),
            ("Cargo.lock", "Cargo.lock"),
            ("main.rs", "src/main.rs"),
        ] {
            let res = checked(
                self.http
                    .get(format!("{}/client/{file}", self.base))
                    .send()?,
            )?;
            let mut data = vec![];
            res.take(1_048_577).read_to_end(&mut data)?;
            if data.is_empty() || data.len() > 1_048_576 {
                return Err("客户端源码大小异常".into());
            }
            fs::write(dir.path().join(dest), data)?;
        }
        let status = Command::new("cargo")
            .args(["install", "--locked", "--force", "--path"])
            .arg(dir.path())
            .env_remove("AIGW_API_KEY")
            .env_remove("OPENAI_API_KEY")
            .status()?;
        if !status.success() {
            return Err("客户端安装失败".into());
        }
        Ok(())
    }
    fn models(&self) -> Result<Vec<String>> {
        let v = checked(
            self.http
                .get(format!("{}/models", self.base))
                .bearer_auth(&self.key)
                .send()?,
        )?
        .json::<Value>()?;
        Ok(v["data"]
            .as_array()
            .ok_or("模型列表异常")?
            .iter()
            .filter_map(|v| v["id"].as_str().map(str::to_owned))
            .collect())
    }
    fn ask(&mut self, text: &str, mut files: Vec<Value>) -> Result<()> {
        if !text.is_empty() {
            files.push(json!({"type":"text","text":text}))
        }
        let mut messages = self.history.clone();
        messages.push(json!({"role":"user","content":files}));
        let body =
            serde_json::to_vec(&json!({"messages":messages,"model":self.model,"stream":true}))?;
        if body.len() > 16 * 1024 * 1024 {
            return Err("对话超过 16 MiB，请减少附件或清空上下文".into());
        }
        let res = checked(
            self.http
                .post(format!("{}/chat/completions", self.base))
                .bearer_auth(&self.key)
                .header("Content-Type", "application/json")
                .body(body)
                .send()?,
        )?;
        let mut answer = String::new();
        for raw in io::BufReader::new(res).lines() {
            let line = raw?;
            let Some(event) = line.strip_prefix("data:").map(str::trim) else {
                continue;
            };
            if event == "[DONE]" {
                println!();
                self.history.push(json!({"role":"user","content":text}));
                self.history
                    .push(json!({"role":"assistant","content":answer}));
                if self.history.len() > 40 {
                    self.history.drain(..self.history.len() - 40);
                }
                write(
                    &self.path,
                    &json!({"base":self.base,"model":self.model,"messages":self.history}),
                )?;
                return Ok(());
            }
            let v: Value = serde_json::from_str(event)?;
            if let Some(e) = v["error"]["message"].as_str() {
                return Err(clean(e).into());
            }
            let d = &v["choices"][0]["delta"];
            if self.think {
                if let Some(s) = d["reasoning_content"].as_str() {
                    eprint!("{}", clean(s))
                }
            }
            if let Some(s) = d["content"].as_str() {
                let s = clean(s);
                print!("{s}");
                io::stdout().flush()?;
                answer.push_str(&s)
            }
        }
        Err("传输中断".into())
    }
}
fn attachment(name: &str, raw: Vec<u8>) -> Result<Value> {
    if raw.is_empty() || raw.len() > 10 * 1024 * 1024 {
        return Err("附件为空或超过 10 MiB".into());
    }
    let ext = Path::new(name)
        .extension()
        .and_then(|v| v.to_str())
        .unwrap_or("")
        .to_lowercase();
    let mime = match ext.as_str() {
        "png" => "image/png",
        "jpeg" | "jpg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "pdf" => "application/pdf",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "ogg" => "audio/ogg",
        "flac" => "audio/flac",
        "aac" => "audio/aac",
        _ => {
            return Ok(json!({"type":"text","text":format!("{}\n{}",name,String::from_utf8(raw)?)}))
        }
    };
    let kind = if mime.starts_with("audio") {
        "audio"
    } else if mime == "application/pdf" {
        "document"
    } else {
        "image"
    };
    Ok(json!({"type":kind,"data":STANDARD.encode(raw),"mime_type":mime}))
}
fn file(raw: &str) -> Result<Value> {
    let path = Path::new(raw);
    let meta = fs::metadata(path)?;
    if !meta.is_file() || meta.len() > 10 * 1024 * 1024 {
        return Err("需要不超过 10 MiB 的普通文件".into());
    }
    attachment(
        path.file_name().and_then(|s| s.to_str()).unwrap_or("file"),
        fs::read(path)?,
    )
}
fn paste() -> Result<Value> {
    let tools: &[(&str, &[&str])] = if cfg!(windows) {
        &[("powershell",&["-NoProfile","-STA","-Command","Add-Type -AssemblyName System.Windows.Forms; $i=[Windows.Forms.Clipboard]::GetImage(); if(!$i){exit 1}; $s=New-Object IO.MemoryStream; $i.Save($s,[Drawing.Imaging.ImageFormat]::Png); $s.WriteTo([Console]::OpenStandardOutput())"])]
    } else if cfg!(target_os = "macos") {
        &[("pngpaste", &["-"])]
    } else {
        &[
            ("wl-paste", &["--no-newline", "--type", "image/png"]),
            (
                "xclip",
                &["-selection", "clipboard", "-t", "image/png", "-o"],
            ),
        ]
    };
    for (tool, args) in tools {
        if let Ok(out) = Command::new(tool).args(*args).output() {
            if out.status.success() && out.stdout.starts_with(b"\x89PNG") {
                return attachment("clipboard.png", out.stdout);
            }
        }
    }
    Err("未读取到截图。Linux 需要 wl-paste 或 xclip，macOS 需要 pngpaste。".into())
}
fn line(label: &str) -> Result<String> {
    eprint!("{label} ");
    let mut s = String::new();
    if io::stdin().read_line(&mut s)? == 0 {
        return Ok("/q".into());
    }
    Ok(s.trim().into())
}
fn run() -> Result<()> {
    let mut args = env::args().skip(1).peekable();
    let cmd = args.peek().cloned().unwrap_or_default();
    if matches!(cmd.as_str(), "--help" | "-h" | "help") {
        println!("{HELP}");
        return Ok(());
    }
    let dir = home()?;
    let cfg = dir.join("config.json");
    let path = dir.join("last.json");
    let mut saved = read(&cfg)?;
    let login = cmd == "login";
    let raw = if login { args.nth(1) } else { None }
        .or_else(|| env::var("AIGW_URL").ok())
        .or_else(|| env::var("OPENAI_BASE_URL").ok())
        .or_else(|| saved["base"].as_str().map(str::to_owned));
    let base = validated(&raw.ok_or("先运行 ai login <Base URL>")?)?;
    let matching = saved["base"] == base;
    let key = if login {
        rpassword::prompt_password("输入设备密钥或临时密钥: ")?
    } else {
        env::var("AIGW_API_KEY")
            .ok()
            .or_else(|| {
                env::var("OPENAI_API_KEY")
                    .ok()
                    .filter(|key| key.starts_with("gw-") || key.starts_with("gwt-"))
            })
            .or_else(|| {
                if matching {
                    saved["key"].as_str().map(str::to_owned)
                } else {
                    None
                }
            })
            .ok_or("网关地址变更，请重新登录")?
    };
    let model = env::var("AIGW_MODEL").unwrap_or_else(|_| {
        if matching {
            saved["model"].as_str().unwrap_or("").into()
        } else {
            String::new()
        }
    });
    let http = Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(620))
        .build()?;
    let mut s = Session {
        http,
        base,
        key,
        model,
        think: false,
        history: vec![],
        path,
    };
    match cmd.as_str() {
        "login" => {
            s.models()?;
            if s.path.exists() {
                fs::remove_file(&s.path)?
            }
            write(&cfg, &json!({"base":s.base,"key":s.key,"model":s.model}))?;
            println!("已连接 {}", s.base);
            return Ok(());
        }
        "logout" => {
            if s.key.starts_with("gwt-") {
                let _ = s
                    .http
                    .post(format!("{}/logout", s.base))
                    .bearer_auth(&s.key)
                    .send();
            }
            for p in [cfg, s.path] {
                if p.exists() {
                    fs::remove_file(p)?
                }
            }
            return Ok(());
        }
        "ls" | "use" | "status" => {
            let models = s.models()?;
            println!(
                "{} · 默认 {}",
                s.base,
                if s.model.is_empty() {
                    "跟随网关"
                } else {
                    &s.model
                }
            );
            for (i, name) in models.iter().enumerate() {
                println!("{}  {}", i + 1, name)
            }
            if cmd == "use" {
                if !matching {
                    return Err("请先使用 ai login 登录该网关".into());
                }
                let name = match args.nth(1) {
                    Some(v) => v,
                    None => line("编号或别名")?,
                };
                let selected = name
                    .parse::<usize>()
                    .ok()
                    .and_then(|n| models.get(n.checked_sub(1)?))
                    .unwrap_or(&name);
                if !models.contains(selected) {
                    return Err("模型不可用".into());
                }
                saved["model"] = json!(selected);
                write(&cfg, &saved)?;
            }
            return Ok(());
        }
        "update" => return s.update(),
        _ => (),
    }
    let mut files = vec![];
    let mut words = vec![];
    let mut resume = false;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-f" | "--file" => files.push(file(&args.next().ok_or("缺少文件路径")?)?),
            "-p" | "--paste" => files.push(paste()?),
            "-c" | "--continue" => resume = true,
            "-x" => words.push("请只生成一条终端命令，避免破坏性操作。".into()),
            "--think" => s.think = true,
            _ if arg.starts_with('@') => s.model = arg[1..].into(),
            _ if !arg.starts_with('-') && Path::new(&arg).is_file() => files.push(file(&arg)?),
            _ => words.push(arg),
        }
        if files.len() > 10 {
            return Err("最多 10 个附件".into());
        }
    }
    if resume {
        let old = read(&s.path)?;
        if old["base"] != s.base {
            return Err("当前网关没有上一轮对话".into());
        }
        s.history = old["messages"].as_array().cloned().unwrap_or_default();
        if s.model.is_empty() {
            s.model = old["model"].as_str().unwrap_or("").into()
        }
    }
    if !io::stdin().is_terminal() {
        let mut pipe = String::new();
        io::stdin()
            .take(16 * 1024 * 1024 + 1)
            .read_to_string(&mut pipe)?;
        if !pipe.is_empty() {
            words.push(pipe)
        }
    }
    if !words.is_empty() || !files.is_empty() {
        return s.ask(&words.join(" "), files);
    }
    if !io::stdin().is_terminal() {
        return Err("输入为空".into());
    }
    eprintln!("{HELP}");
    loop {
        let q = line(">")?;
        if q == "/q" {
            break;
        }
        if q.is_empty() {
            if !io::stdin().is_terminal() {
                break;
            }
            continue;
        }
        if q == "/c" {
            s.history.clear();
            if s.path.exists() {
                fs::remove_file(&s.path)?
            }
            continue;
        }
        if let Some(name) = q.strip_prefix("/m ") {
            s.model = name.into();
            continue;
        }
        if files.len() >= 10 && (q.starts_with("/f ") || q == "/p") {
            eprintln!("最多 10 个附件");
            continue;
        }
        if let Some(path) = q.strip_prefix("/f ") {
            files.push(file(path)?);
            continue;
        }
        if q == "/p" {
            files.push(paste()?);
            continue;
        }
        if let Err(e) = s.ask(&q, std::mem::take(&mut files)) {
            eprintln!("{e}")
        }
    }
    Ok(())
}
fn main() {
    if let Err(e) = run() {
        eprintln!("ai: {e}");
        std::process::exit(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn address_and_media() {
        assert_eq!(
            validated("http://localhost:8080").unwrap(),
            "http://localhost:8080/api/v1/ai"
        );
        assert!(validated("https://user:pass@host/path").is_err());
        assert_eq!(attachment("a.jpg", vec![1]).unwrap()["type"], "image");
        assert_eq!(attachment("a.pdf", vec![1]).unwrap()["type"], "document");
        assert_eq!(attachment("a.txt", vec![65]).unwrap()["type"], "text");
        assert_eq!(clean("\x1b[2Jabc"), "[2Jabc");
    }
}
