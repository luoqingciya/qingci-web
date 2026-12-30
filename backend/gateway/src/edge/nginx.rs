use super::{Driver, Files, PathBuf, Rule};
use tokio::{
    process::Command,
    time::{timeout, Duration},
};

pub(crate) struct Nginx;
impl Driver for Nginx {
    fn name(&self) -> &'static str {
        "Nginx"
    }
    fn runtime_file(&self) -> &'static str {
        ".runtime.env"
    }
    fn parse_runtime<'a>(&self, raw: &'a str) -> std::collections::HashMap<&'a str, &'a str> {
        let mut overrides = std::collections::HashMap::new();
        for line in raw.lines() {
            if let Some((k, v)) = line.split_once('=') {
                overrides.insert(k.trim(), v.trim().trim_matches(['"', '\'']));
            }
        }
        overrides
    }
    fn tls_snippet(&self, dir: &str, names: &str) -> (String, String, String) {
        let chain = format!("/etc/nginx/certs/{dir}/fullchain.pem");
        let key = format!("/etc/nginx/certs/{dir}/privkey.pem");
        let text=format!("server {{\n    listen 443 ssl;\n    listen [::]:443 ssl;\n    http2 on;\n    server_name {names};\n    ssl_certificate {chain};\n    ssl_certificate_key {key};\n    ssl_protocols TLSv1.2 TLSv1.3;\n}}");
        (chain, key, text)
    }
    fn access_log(&self) -> &'static str {
        "nginx-access.log"
    }
    fn timing(&self, line: &str) -> Option<(u32, Option<u32>)> {
        fn ms(raw: &str) -> Option<u32> {
            let n = raw.parse::<f64>().ok()?;
            (n.is_finite() && n >= 0.).then_some((n * 1000.).round() as u32)
        }
        let (_, timing) = line.rsplit_once(" rt=")?;
        let (total, backend) = timing.split_once(" up=")?;
        let (upstream, _) = backend.split_once(" id=")?;
        // On upstream failover, count the last attempt separately from end-to-end latency.
        Some((ms(total)?, ms(upstream.rsplit([',', ':']).next()?.trim())))
    }
    async fn connections(&self, client: &reqwest::Client) -> Option<u64> {
        if std::env::var("QINGCI_NGINX_STATUS").as_deref() != Ok("1") {
            return None;
        }
        let body = client
            .get("http://127.0.0.1:8099/status")
            .timeout(Duration::from_millis(650))
            .send()
            .await
            .ok()?
            .text()
            .await
            .ok()?;
        body.lines()
            .next()?
            .strip_prefix("Active connections: ")?
            .trim()
            .parse()
            .ok()
    }

    fn blocklist_file(&self) -> &'static str {
        ".ip-blacklist.txt"
    }
    fn proxies_file(&self) -> &'static str {
        ".proxy-rules.tsv"
    }
    fn sites_file(&self) -> &'static str {
        ".static-sites.tsv"
    }
    fn redirects_file(&self) -> &'static str {
        ".redirects.tsv"
    }
    fn certificate(&self, dir: PathBuf, chain: String, key: String) -> Files {
        vec![
            (dir.join("fullchain.pem"), chain.into_bytes(), 0o644),
            (dir.join("privkey.pem"), key.into_bytes(), 0o600),
        ]
    }
    fn encode(&self, rule: Rule<'_>) -> String {
        match rule {
            Rule::Redirect {host,path,target,status} => format!("{host}|{path}|{target}|{status}\n"),
            Rule::Proxy {host,upstream,ws,limit,auth} => format!(
                "{host}|{upstream}|{}|{limit}|{}\n", u8::from(ws),u8::from(auth)
            ),
            Rule::Site {slug,host,spa,listing,auth,index,cache} => format!(
                "{slug}|{host}|{}|{}|{}|{index}|{}\n",u8::from(spa),u8::from(listing),u8::from(auth),u8::from(cache)
            ),
            Rule::Runtime {domain,force,block_ip,hsts,size} => format!(
                "SITE_DOMAIN={domain}\nFORCE_HTTPS={force}\nBLOCK_IP_DIRECT={block_ip}\nENABLE_HSTS={hsts}\nCLIENT_MAX_BODY_MB={size}\n"
            ),
        }
    }
    async fn reload(&self, command: &str) -> Result<bool, &'static str> {
        let mut args = command.split_whitespace();
        let Some(prog) = args.next() else {
            return Ok(false);
        };
        let mut cmd = Command::new(prog);
        cmd.args(args)
            .kill_on_drop(true)
            .stdout(std::process::Stdio::null());
        match timeout(Duration::from_secs(24), cmd.status()).await {
            Ok(Ok(status)) if status.success() => Ok(true),
            Ok(_) => Err("Nginx 配置校验或重载失败，请检查服务日志"),
            Err(_) => Err("Nginx 重载超时"),
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn log_timing_includes_static_and_retried_requests() {
        assert_eq!(
            Nginx.timing("200 152 rt=0.018 up=0.010, 0.002 id=abc"),
            Some((18, Some(2)))
        );
        assert_eq!(Nginx.timing("200 18 rt=0.000 up=- id=xyz"), Some((0, None)));
        assert_eq!(Nginx.timing("200 18 rt=0.003"), None);
        assert_eq!(Nginx.timing("200 18 rt=NaN up=- id=test"), None);
    }
    #[tokio::test]
    async fn protocol_and_reload_outcomes() {
        assert_eq!(
            Nginx.encode(Rule::Site {
                host: "test.example",
                slug: "docs",
                spa: true,
                listing: false,
                auth: true,
                index: "index.html",
                cache: false
            }),
            "docs|test.example|1|0|1|index.html|0\n"
        );
        assert_eq!(Nginx.reload("").await, Ok(false));
        assert_eq!(Nginx.reload("/bin/true").await, Ok(true));
        assert!(Nginx.reload("/bin/false").await.is_err());
    }
}
