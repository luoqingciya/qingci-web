use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use base64::engine::general_purpose::STANDARD as BASE64_STD;
use base64::Engine;
use chrono::Utc;
use hmac::{Hmac, Mac};
use serde::Deserialize;
use serde_json::{json, Value};
use sha1::Sha1;
use sha2::{Digest, Sha256};

type HmacSha256 = Hmac<Sha256>;
type HmacSha1 = Hmac<Sha1>;

#[derive(Debug, Clone)]
pub struct DnsRecordHandle {
    pub zone_id: String,
    pub record_id: String,
    pub domain: String,
    pub fqdn: String,
    pub value: String,
}

pub trait DnsProvider: Send + Sync {
    fn verify(&self) -> Result<String, String>;
    fn create_txt(&self, fqdn: &str, value: &str) -> Result<DnsRecordHandle, String>;
    fn delete_txt(&self, handle: &DnsRecordHandle) -> Result<(), String>;
}

pub fn normalize_domain(domain: &str) -> String {
    let trimmed = domain.trim().to_ascii_lowercase();
    let without_wildcard = trimmed.strip_prefix("*.").unwrap_or(&trimmed);
    without_wildcard.trim_end_matches('.').to_string()
}

pub fn match_zone_and_rr(fqdn: &str, zones: &[String]) -> Option<(String, String)> {
    let norm_fqdn = normalize_domain(fqdn);
    let mut best: Option<(String, String)> = None;

    for raw_zone in zones {
        let norm_zone = normalize_domain(raw_zone);
        if norm_zone.is_empty() {
            continue;
        }
        let is_exact = norm_fqdn == norm_zone;
        let suffix = format!(".{norm_zone}");
        let is_sub = norm_fqdn.ends_with(&suffix);
        if !is_exact && !is_sub {
            continue;
        }
        let replace = match &best {
            None => true,
            Some((current_zone, _)) => norm_zone.len() > current_zone.len(),
        };
        if replace {
            let rr = if is_exact {
                "@".to_string()
            } else {
                norm_fqdn[..norm_fqdn.len() - suffix.len()].to_string()
            };
            best = Some((norm_zone, rr));
        }
    }

    best
}

pub fn make_agent(timeout_secs: u64) -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(timeout_secs.clamp(5, 120)))
        .build()
}

fn sha256_hex(data: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(data);
    hex::encode(hasher.finalize())
}

fn hmac_sha256_bytes(key: &[u8], data: &[u8]) -> Result<Vec<u8>, String> {
    let mut mac =
        HmacSha256::new_from_slice(key).map_err(|e| format!("HMAC-SHA256 init error: {e}"))?;
    mac.update(data);
    Ok(mac.finalize().into_bytes().to_vec())
}

fn rfc3986_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        let unreserved = byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~');
        if unreserved {
            out.push(byte as char);
        } else {
            out.push('%');
            out.push_str(&format!("{byte:02X}"));
        }
    }
    out
}

fn read_ureq_response(
    result: Result<ureq::Response, ureq::Error>,
) -> Result<(u16, String), String> {
    match result {
        Ok(resp) => {
            let status = resp.status();
            let text = resp
                .into_string()
                .map_err(|e| format!("failed to read HTTP response body: {e}"))?;
            Ok((status, text))
        }
        Err(ureq::Error::Status(status, resp)) => {
            let text = resp.into_string().unwrap_or_default();
            Ok((status, text))
        }
        Err(ureq::Error::Transport(err)) => Err(format!("HTTP transport error: {err}")),
    }
}

fn truncate_msg(s: &str, max_len: usize) -> String {
    if s.chars().count() <= max_len {
        s.to_string()
    } else {
        let truncated: String = s.chars().take(max_len).collect();
        format!("{truncated}...")
    }
}

fn extract_host_from_url(url: &str) -> Result<String, String> {
    let without_scheme = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .ok_or_else(|| "URL must start with http:// or https://".to_string())?;
    let host_port = without_scheme
        .split('/')
        .next()
        .unwrap_or("")
        .split('?')
        .next()
        .unwrap_or("")
        .trim();
    if host_port.is_empty() {
        return Err("URL host is empty".to_string());
    }
    Ok(host_port.to_string())
}

// ============================================================================
// 1. Huawei Cloud DNS (SDK-HMAC-SHA256)
// ============================================================================

#[derive(Debug, Deserialize)]
struct HuaweiCreds {
    access_key: String,
    secret_key: String,
    #[serde(default = "default_huawei_region")]
    region: String,
    #[serde(default)]
    endpoint: String,
}

fn default_huawei_region() -> String {
    "cn-north-4".to_string()
}

struct HuaweiDnsProvider {
    agent: ureq::Agent,
    access_key: String,
    secret_key: String,
    region: String,
    endpoint: String,
    host: String,
}

impl HuaweiDnsProvider {
    fn from_json(raw: &str) -> Result<Self, String> {
        let creds: HuaweiCreds =
            serde_json::from_str(raw).map_err(|e| format!("invalid Huawei credentials: {e}"))?;
        let access_key = creds.access_key.trim().to_string();
        let secret_key = creds.secret_key.trim().to_string();
        if access_key.is_empty() || secret_key.is_empty() {
            return Err("华为云 DNS 缺少 access_key 或 secret_key".to_string());
        }
        let region = if creds.region.trim().is_empty() {
            default_huawei_region()
        } else {
            creds.region.trim().to_string()
        };
        let endpoint = if creds.endpoint.trim().is_empty() {
            format!("https://dns.{region}.myhuaweicloud.com")
        } else {
            creds.endpoint.trim().trim_end_matches('/').to_string()
        };
        let host = extract_host_from_url(&endpoint)?;
        Ok(Self {
            agent: make_agent(30),
            access_key,
            secret_key,
            region,
            endpoint,
            host,
        })
    }

    fn sign_request(
        &self,
        method: &str,
        uri_path: &str,
        query: &[(String, String)],
        x_sdk_date: &str,
        body: &[u8],
    ) -> Result<(String, String), String> {
        // Huawei SDK-HMAC-SHA256 requires trailing slash on canonical URI
        let canonical_uri = if uri_path.is_empty() {
            "/".to_string()
        } else if uri_path.ends_with('/') {
            uri_path.to_string()
        } else {
            format!("{uri_path}/")
        };

        let mut sorted_query: Vec<(String, String)> = query
            .iter()
            .map(|(k, v)| (rfc3986_encode(k), rfc3986_encode(v)))
            .collect();
        sorted_query.sort();
        let canonical_query = sorted_query
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect::<Vec<_>>()
            .join("&");

        let canonical_headers = format!(
            "content-type:application/json\nhost:{}\nx-sdk-date:{}\n",
            self.host.to_ascii_lowercase(),
            x_sdk_date
        );
        let signed_headers = "content-type;host;x-sdk-date";
        let payload_hash = sha256_hex(body);

        let canonical_request = format!(
            "{}\n{}\n{}\n{}\n{}\n{}",
            method.to_ascii_uppercase(),
            canonical_uri,
            canonical_query,
            canonical_headers,
            signed_headers,
            payload_hash
        );

        let hashed_canonical = sha256_hex(canonical_request.as_bytes());
        let string_to_sign = format!("SDK-HMAC-SHA256\n{x_sdk_date}\n{hashed_canonical}");
        let signature = hex::encode(hmac_sha256_bytes(
            self.secret_key.as_bytes(),
            string_to_sign.as_bytes(),
        )?);
        let authorization = format!(
            "SDK-HMAC-SHA256 Access={}, SignedHeaders={}, Signature={}",
            self.access_key, signed_headers, signature
        );
        Ok((authorization, canonical_query))
    }

    fn request(
        &self,
        method: &str,
        uri_path: &str,
        query: &[(String, String)],
        body: Option<&Value>,
    ) -> Result<Value, String> {
        let body_bytes = match body {
            Some(v) => serde_json::to_vec(v).map_err(|e| format!("JSON encode error: {e}"))?,
            None => Vec::new(),
        };
        let x_sdk_date = Utc::now().format("%Y%m%dT%H%M%SZ").to_string();
        let (authorization, canonical_query) =
            self.sign_request(method, uri_path, query, &x_sdk_date, &body_bytes)?;

        let url = if canonical_query.is_empty() {
            format!("{}{}", self.endpoint, uri_path)
        } else {
            format!("{}{}?{}", self.endpoint, uri_path, canonical_query)
        };

        let req = self
            .agent
            .request(method, &url)
            .set("Content-Type", "application/json")
            .set("Host", &self.host)
            .set("X-Sdk-Date", &x_sdk_date)
            .set("Authorization", &authorization);

        let res = if body_bytes.is_empty() {
            req.call()
        } else {
            req.send_bytes(&body_bytes)
        };

        let (status, text) = read_ureq_response(res)?;
        if !(200..300).contains(&status) {
            return Err(format!(
                "华为云 DNS API 错误 (HTTP {status}): {}",
                truncate_msg(&text, 400)
            ));
        }
        if text.trim().is_empty() {
            return Ok(json!({}));
        }
        serde_json::from_str(&text).map_err(|e| {
            format!(
                "华为云 DNS 响应解析失败: {e} ({})",
                truncate_msg(&text, 200)
            )
        })
    }
}

impl DnsProvider for HuaweiDnsProvider {
    fn verify(&self) -> Result<String, String> {
        let _ = self.request("GET", "/v2/zones", &[("limit".into(), "1".into())], None)?;
        Ok(format!("连接成功，已认证华为云 DNS ({})", self.region))
    }

    fn create_txt(&self, fqdn: &str, value: &str) -> Result<DnsRecordHandle, String> {
        let norm_fqdn = normalize_domain(fqdn);
        let resp = self.request(
            "GET",
            "/v2/zones",
            &[
                ("type".into(), "public".into()),
                ("limit".into(), "500".into()),
            ],
            None,
        )?;
        let zones_arr = resp["zones"]
            .as_array()
            .ok_or_else(|| "华为云 DNS 未返回 zones 列表".to_string())?;
        let mut zone_map = Vec::new();
        let mut zone_names = Vec::new();
        for z in zones_arr {
            if let (Some(id), Some(name)) = (z["id"].as_str(), z["name"].as_str()) {
                let norm_name = normalize_domain(name);
                zone_names.push(norm_name.clone());
                zone_map.push((norm_name, id.to_string()));
            }
        }
        let (matched_zone, _) = match_zone_and_rr(&norm_fqdn, &zone_names)
            .ok_or_else(|| format!("华为云 DNS 账户下未找到匹配 {norm_fqdn} 的公网域名"))?;
        let zone_id = zone_map
            .into_iter()
            .find(|(name, _)| name == &matched_zone)
            .map(|(_, id)| id)
            .ok_or_else(|| "无法定位华为云 zone_id".to_string())?;

        let record_name = format!("{norm_fqdn}.");
        let payload = json!({
            "name": record_name,
            "type": "TXT",
            "ttl": 300,
            "records": [format!("\"{value}\"")],
        });
        let created = self.request(
            "POST",
            &format!("/v2/zones/{zone_id}/recordsets"),
            &[],
            Some(&payload),
        )?;
        let record_id = created["id"]
            .as_str()
            .ok_or_else(|| "华为云 DNS 创建 TXT 记录未返回 id".to_string())?
            .to_string();

        Ok(DnsRecordHandle {
            zone_id,
            record_id,
            domain: matched_zone,
            fqdn: norm_fqdn,
            value: value.to_string(),
        })
    }

    fn delete_txt(&self, handle: &DnsRecordHandle) -> Result<(), String> {
        let _ = self.request(
            "DELETE",
            &format!(
                "/v2/zones/{}/recordsets/{}",
                handle.zone_id, handle.record_id
            ),
            &[],
            None,
        )?;
        Ok(())
    }
}

// ============================================================================
// 2. Custom Webhook DNS Provider
// ============================================================================

#[derive(Debug, Deserialize)]
struct WebhookCreds {
    endpoint_url: String,
    #[serde(default)]
    auth_header: String,
    #[serde(default)]
    auth_token: String,
    #[serde(default)]
    hmac_secret: String,
    #[serde(default = "default_webhook_timeout")]
    timeout_secs: u64,
}

fn default_webhook_timeout() -> u64 {
    30
}

struct WebhookDnsProvider {
    agent: ureq::Agent,
    endpoint_url: String,
    auth_header: String,
    auth_token: String,
    hmac_secret: String,
}

impl WebhookDnsProvider {
    fn from_json(raw: &str) -> Result<Self, String> {
        let creds: WebhookCreds =
            serde_json::from_str(raw).map_err(|e| format!("invalid Webhook credentials: {e}"))?;
        let endpoint_url = creds.endpoint_url.trim().to_string();
        if !(endpoint_url.starts_with("https://") || endpoint_url.starts_with("http://")) {
            return Err("Webhook URL 必须以 http:// 或 https:// 开头".to_string());
        }
        let auth_header = if creds.auth_header.trim().is_empty() {
            "Authorization".to_string()
        } else {
            creds.auth_header.trim().to_string()
        };
        Ok(Self {
            agent: make_agent(creds.timeout_secs.clamp(5, 120)),
            endpoint_url,
            auth_header,
            auth_token: creds.auth_token.trim().to_string(),
            hmac_secret: creds.hmac_secret.trim().to_string(),
        })
    }

    fn compute_hmac_header(&self, body: &[u8]) -> Result<Option<String>, String> {
        if self.hmac_secret.is_empty() {
            return Ok(None);
        }
        let sig = hmac_sha256_bytes(self.hmac_secret.as_bytes(), body)?;
        Ok(Some(format!("sha256={}", hex::encode(sig))))
    }

    fn post_action(&self, payload: &Value) -> Result<Value, String> {
        let body_bytes =
            serde_json::to_vec(payload).map_err(|e| format!("JSON encode error: {e}"))?;
        let mut req = self
            .agent
            .post(&self.endpoint_url)
            .set("Content-Type", "application/json");
        if !self.auth_token.is_empty() {
            req = req.set(&self.auth_header, &self.auth_token);
        }
        if let Some(sig) = self.compute_hmac_header(&body_bytes)? {
            req = req.set("X-Webhook-Signature", &sig);
        }
        let (status, text) = read_ureq_response(req.send_bytes(&body_bytes))?;
        if !(200..300).contains(&status) {
            return Err(format!(
                "Webhook DNS 返回错误 (HTTP {status}): {}",
                truncate_msg(&text, 400)
            ));
        }
        if text.trim().is_empty() {
            return Ok(json!({}));
        }
        Ok(serde_json::from_str(&text).unwrap_or_else(|_| json!({ "raw": text })))
    }
}

fn infer_base_domain(fqdn: &str) -> String {
    let norm = normalize_domain(fqdn);
    norm.strip_prefix("_acme-challenge.")
        .unwrap_or(&norm)
        .to_string()
}

impl DnsProvider for WebhookDnsProvider {
    fn verify(&self) -> Result<String, String> {
        let _ = self.post_action(&json!({ "action": "verify" }))?;
        Ok("连接成功，Webhook 回调返回 2xx".to_string())
    }

    fn create_txt(&self, fqdn: &str, value: &str) -> Result<DnsRecordHandle, String> {
        let norm_fqdn = normalize_domain(fqdn);
        let domain = infer_base_domain(&norm_fqdn);
        let resp = self.post_action(&json!({
            "action": "present",
            "fqdn": norm_fqdn,
            "domain": domain,
            "value": value,
        }))?;
        let record_id = resp["record_id"]
            .as_str()
            .map(|s| s.to_string())
            .or_else(|| resp["record_id"].as_i64().map(|n| n.to_string()))
            .or_else(|| resp["id"].as_str().map(|s| s.to_string()))
            .unwrap_or_default();
        Ok(DnsRecordHandle {
            zone_id: String::new(),
            record_id,
            domain,
            fqdn: norm_fqdn,
            value: value.to_string(),
        })
    }

    fn delete_txt(&self, handle: &DnsRecordHandle) -> Result<(), String> {
        let _ = self.post_action(&json!({
            "action": "cleanup",
            "fqdn": handle.fqdn,
            "domain": handle.domain,
            "value": handle.value,
            "record_id": handle.record_id,
        }))?;
        Ok(())
    }
}

// ============================================================================
// 3. Cloudflare DNS API v4
// ============================================================================

#[derive(Debug, Deserialize)]
struct CloudflareCreds {
    api_token: String,
    #[serde(default)]
    zone_id: String,
}

struct CloudflareDnsProvider {
    agent: ureq::Agent,
    api_token: String,
    zone_id: String,
}

impl CloudflareDnsProvider {
    fn from_json(raw: &str) -> Result<Self, String> {
        let creds: CloudflareCreds = serde_json::from_str(raw)
            .map_err(|e| format!("invalid Cloudflare credentials: {e}"))?;
        let api_token = creds.api_token.trim().to_string();
        if api_token.is_empty() {
            return Err("Cloudflare 缺少 api_token".to_string());
        }
        Ok(Self {
            agent: make_agent(30),
            api_token,
            zone_id: creds.zone_id.trim().to_string(),
        })
    }

    fn request(&self, method: &str, path: &str, body: Option<&Value>) -> Result<Value, String> {
        let url = format!("https://api.cloudflare.com/client/v4{path}");
        let req = self
            .agent
            .request(method, &url)
            .set("Authorization", &format!("Bearer {}", self.api_token))
            .set("Content-Type", "application/json");
        let res = match body {
            Some(v) => {
                let bytes = serde_json::to_vec(v).map_err(|e| format!("JSON encode error: {e}"))?;
                req.send_bytes(&bytes)
            }
            None => req.call(),
        };
        let (status, text) = read_ureq_response(res)?;
        let parsed: Value = serde_json::from_str(&text).unwrap_or_else(|_| json!({}));
        if !(200..300).contains(&status) || parsed["success"].as_bool() == Some(false) {
            return Err(format!(
                "Cloudflare DNS API 错误 (HTTP {status}): {}",
                truncate_msg(&text, 400)
            ));
        }
        Ok(parsed)
    }

    fn resolve_zone_id(&self, fqdn: &str) -> Result<(String, String), String> {
        if !self.zone_id.is_empty() {
            return Ok((self.zone_id.clone(), infer_base_domain(fqdn)));
        }
        let norm = infer_base_domain(fqdn);
        let labels: Vec<&str> = norm.split('.').collect();
        for start in 0..labels.len().saturating_sub(1) {
            let candidate = labels[start..].join(".");
            let encoded = urlencoding::encode(&candidate);
            let resp = self.request("GET", &format!("/zones?name={encoded}"), None)?;
            if let Some(arr) = resp["result"].as_array() {
                if let Some(first) = arr.first() {
                    if let Some(id) = first["id"].as_str() {
                        return Ok((id.to_string(), candidate));
                    }
                }
            }
        }
        Err(format!("Cloudflare 账户下未找到匹配 {fqdn} 的 Zone"))
    }
}

impl DnsProvider for CloudflareDnsProvider {
    fn verify(&self) -> Result<String, String> {
        if self.request("GET", "/user/tokens/verify", None).is_ok() {
            return Ok("连接成功，Cloudflare API Token 有效".to_string());
        }
        let _ = self.request("GET", "/zones?per_page=1", None)?;
        Ok("连接成功，已认证 Cloudflare DNS".to_string())
    }

    fn create_txt(&self, fqdn: &str, value: &str) -> Result<DnsRecordHandle, String> {
        let norm_fqdn = normalize_domain(fqdn);
        let (zone_id, domain) = self.resolve_zone_id(&norm_fqdn)?;
        let resp = self.request(
            "POST",
            &format!("/zones/{zone_id}/dns_records"),
            Some(&json!({
                "type": "TXT",
                "name": norm_fqdn,
                "content": value,
                "ttl": 120,
            })),
        )?;
        let record_id = resp["result"]["id"]
            .as_str()
            .ok_or_else(|| "Cloudflare 创建 TXT 记录未返回 id".to_string())?
            .to_string();
        Ok(DnsRecordHandle {
            zone_id,
            record_id,
            domain,
            fqdn: norm_fqdn,
            value: value.to_string(),
        })
    }

    fn delete_txt(&self, handle: &DnsRecordHandle) -> Result<(), String> {
        let _ = self.request(
            "DELETE",
            &format!("/zones/{}/dns_records/{}", handle.zone_id, handle.record_id),
            None,
        )?;
        Ok(())
    }
}

// ============================================================================
// 4. Aliyun DNS (RPC v1 HMAC-SHA1)
// ============================================================================

#[derive(Debug, Deserialize)]
struct AliyunCreds {
    access_key_id: String,
    access_key_secret: String,
}

struct AliyunDnsProvider {
    agent: ureq::Agent,
    access_key_id: String,
    access_key_secret: String,
}

impl AliyunDnsProvider {
    fn from_json(raw: &str) -> Result<Self, String> {
        let creds: AliyunCreds =
            serde_json::from_str(raw).map_err(|e| format!("invalid Aliyun credentials: {e}"))?;
        let access_key_id = creds.access_key_id.trim().to_string();
        let access_key_secret = creds.access_key_secret.trim().to_string();
        if access_key_id.is_empty() || access_key_secret.is_empty() {
            return Err("阿里云 DNS 缺少 access_key_id 或 access_key_secret".to_string());
        }
        Ok(Self {
            agent: make_agent(30),
            access_key_id,
            access_key_secret,
        })
    }

    fn sign_params(&self, mut params: BTreeMap<String, String>) -> Result<String, String> {
        params.insert("Format".into(), "JSON".into());
        params.insert("Version".into(), "2015-01-09".into());
        params.insert("AccessKeyId".into(), self.access_key_id.clone());
        params.insert("SignatureMethod".into(), "HMAC-SHA1".into());
        params.insert(
            "Timestamp".into(),
            Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string(),
        );
        params.insert("SignatureVersion".into(), "1.0".into());
        let nonce = format!(
            "{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        );
        params.insert("SignatureNonce".into(), nonce);

        let canonical_query = params
            .iter()
            .map(|(k, v)| format!("{}={}", rfc3986_encode(k), rfc3986_encode(v)))
            .collect::<Vec<_>>()
            .join("&");

        let string_to_sign = format!("GET&%2F&{}", rfc3986_encode(&canonical_query));
        let key = format!("{}&", self.access_key_secret);
        let mut mac = HmacSha1::new_from_slice(key.as_bytes())
            .map_err(|e| format!("HMAC-SHA1 error: {e}"))?;
        mac.update(string_to_sign.as_bytes());
        let signature = BASE64_STD.encode(mac.finalize().into_bytes());
        Ok(format!(
            "{}&Signature={}",
            canonical_query,
            rfc3986_encode(&signature)
        ))
    }

    fn call_action(&self, action: &str, extra: &[(&str, &str)]) -> Result<Value, String> {
        let mut params = BTreeMap::new();
        params.insert("Action".to_string(), action.to_string());
        for (k, v) in extra {
            params.insert((*k).to_string(), (*v).to_string());
        }
        let query = self.sign_params(params)?;
        let url = format!("https://alidns.aliyuncs.com/?{query}");
        let (status, text) = read_ureq_response(self.agent.get(&url).call())?;
        if !(200..300).contains(&status) {
            return Err(format!(
                "阿里云 DNS API 错误 (HTTP {status}): {}",
                truncate_msg(&text, 400)
            ));
        }
        serde_json::from_str(&text).map_err(|e| {
            format!(
                "阿里云 DNS 响应解析失败: {e} ({})",
                truncate_msg(&text, 200)
            )
        })
    }
}

impl DnsProvider for AliyunDnsProvider {
    fn verify(&self) -> Result<String, String> {
        let _ = self.call_action("DescribeDomains", &[("PageSize", "1")])?;
        Ok("连接成功，已认证阿里云 DNS".to_string())
    }

    fn create_txt(&self, fqdn: &str, value: &str) -> Result<DnsRecordHandle, String> {
        let norm_fqdn = normalize_domain(fqdn);
        let resp = self.call_action("DescribeDomains", &[("PageSize", "100")])?;
        let domains: Vec<String> = resp["Domains"]["Domain"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .filter_map(|d| d["DomainName"].as_str().map(normalize_domain))
                    .collect()
            })
            .unwrap_or_default();
        let (zone, rr) = match_zone_and_rr(&norm_fqdn, &domains)
            .ok_or_else(|| format!("阿里云 DNS 账户下未找到匹配 {norm_fqdn} 的域名"))?;
        let created = self.call_action(
            "AddDomainRecord",
            &[
                ("DomainName", &zone),
                ("RR", &rr),
                ("Type", "TXT"),
                ("Value", value),
            ],
        )?;
        let record_id = created["RecordId"]
            .as_str()
            .ok_or_else(|| "阿里云 DNS 创建 TXT 记录未返回 RecordId".to_string())?
            .to_string();
        Ok(DnsRecordHandle {
            zone_id: zone.clone(),
            record_id,
            domain: zone,
            fqdn: norm_fqdn,
            value: value.to_string(),
        })
    }

    fn delete_txt(&self, handle: &DnsRecordHandle) -> Result<(), String> {
        let _ = self.call_action("DeleteDomainRecord", &[("RecordId", &handle.record_id)])?;
        Ok(())
    }
}

// ============================================================================
// 5. Tencent Cloud DNSPod (TC3-HMAC-SHA256)
// ============================================================================

#[derive(Debug, Deserialize)]
struct DnspodCreds {
    secret_id: String,
    secret_key: String,
}

struct DnspodDnsProvider {
    agent: ureq::Agent,
    secret_id: String,
    secret_key: String,
}

impl DnspodDnsProvider {
    fn from_json(raw: &str) -> Result<Self, String> {
        let creds: DnspodCreds =
            serde_json::from_str(raw).map_err(|e| format!("invalid DNSPod credentials: {e}"))?;
        let secret_id = creds.secret_id.trim().to_string();
        let secret_key = creds.secret_key.trim().to_string();
        if secret_id.is_empty() || secret_key.is_empty() {
            return Err("腾讯云 DNSPod 缺少 secret_id 或 secret_key".to_string());
        }
        Ok(Self {
            agent: make_agent(30),
            secret_id,
            secret_key,
        })
    }

    fn sign_tc3(
        &self,
        action: &str,
        timestamp: i64,
        date_utc: &str,
        payload_bytes: &[u8],
    ) -> Result<String, String> {
        let service = "dnspod";
        let host = "dnspod.tencentcloudapi.com";
        let content_type = "application/json; charset=utf-8";
        let action_lower = action.to_ascii_lowercase();
        let canonical_headers =
            format!("content-type:{content_type}\nhost:{host}\nx-tc-action:{action_lower}\n");
        let signed_headers = "content-type;host;x-tc-action";
        let hashed_payload = sha256_hex(payload_bytes);
        let canonical_request =
            format!("POST\n/\n\n{canonical_headers}\n{signed_headers}\n{hashed_payload}");
        let credential_scope = format!("{date_utc}/{service}/tc3_request");
        let string_to_sign = format!(
            "TC3-HMAC-SHA256\n{timestamp}\n{credential_scope}\n{}",
            sha256_hex(canonical_request.as_bytes())
        );

        let k_date = hmac_sha256_bytes(
            format!("TC3{}", self.secret_key).as_bytes(),
            date_utc.as_bytes(),
        )?;
        let k_service = hmac_sha256_bytes(&k_date, service.as_bytes())?;
        let k_signing = hmac_sha256_bytes(&k_service, b"tc3_request")?;
        let signature = hex::encode(hmac_sha256_bytes(&k_signing, string_to_sign.as_bytes())?);

        Ok(format!(
            "TC3-HMAC-SHA256 Credential={}/{}, SignedHeaders={}, Signature={}",
            self.secret_id, credential_scope, signed_headers, signature
        ))
    }

    fn call_action(&self, action: &str, payload: &Value) -> Result<Value, String> {
        let body_bytes =
            serde_json::to_vec(payload).map_err(|e| format!("JSON encode error: {e}"))?;
        let now = Utc::now();
        let timestamp = now.timestamp();
        let date_utc = now.format("%Y-%m-%d").to_string();
        let authorization = self.sign_tc3(action, timestamp, &date_utc, &body_bytes)?;

        let res = self
            .agent
            .post("https://dnspod.tencentcloudapi.com")
            .set("Content-Type", "application/json; charset=utf-8")
            .set("Host", "dnspod.tencentcloudapi.com")
            .set("X-TC-Action", action)
            .set("X-TC-Version", "2021-03-23")
            .set("X-TC-Timestamp", &timestamp.to_string())
            .set("Authorization", &authorization)
            .send_bytes(&body_bytes);

        let (status, text) = read_ureq_response(res)?;
        let parsed: Value = serde_json::from_str(&text)
            .map_err(|e| format!("DNSPod 响应解析失败: {e} ({})", truncate_msg(&text, 200)))?;
        if !(200..300).contains(&status) || parsed["Response"]["Error"].is_object() {
            return Err(format!(
                "腾讯云 DNSPod API 错误 (HTTP {status}): {}",
                truncate_msg(&text, 400)
            ));
        }
        Ok(parsed["Response"].clone())
    }
}

impl DnsProvider for DnspodDnsProvider {
    fn verify(&self) -> Result<String, String> {
        let _ = self.call_action("DescribeDomainList", &json!({ "Limit": 1 }))?;
        Ok("连接成功，已认证腾讯云 DNSPod".to_string())
    }

    fn create_txt(&self, fqdn: &str, value: &str) -> Result<DnsRecordHandle, String> {
        let norm_fqdn = normalize_domain(fqdn);
        let resp = self.call_action("DescribeDomainList", &json!({ "Limit": 1000 }))?;
        let domains: Vec<String> = resp["DomainList"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .filter_map(|d| d["Name"].as_str().map(normalize_domain))
                    .collect()
            })
            .unwrap_or_default();
        let (zone, sub_domain) = match_zone_and_rr(&norm_fqdn, &domains)
            .ok_or_else(|| format!("腾讯云 DNSPod 账户下未找到匹配 {norm_fqdn} 的域名"))?;
        let created = self.call_action(
            "CreateRecord",
            &json!({
                "Domain": zone,
                "SubDomain": sub_domain,
                "RecordType": "TXT",
                "RecordLine": "默认",
                "Value": value,
            }),
        )?;
        let record_id = created["RecordId"]
            .as_u64()
            .map(|n| n.to_string())
            .or_else(|| created["RecordId"].as_str().map(|s| s.to_string()))
            .ok_or_else(|| "DNSPod 创建 TXT 记录未返回 RecordId".to_string())?;
        Ok(DnsRecordHandle {
            zone_id: zone.clone(),
            record_id,
            domain: zone,
            fqdn: norm_fqdn,
            value: value.to_string(),
        })
    }

    fn delete_txt(&self, handle: &DnsRecordHandle) -> Result<(), String> {
        let record_id: u64 = handle
            .record_id
            .parse()
            .map_err(|_| format!("DNSPod RecordId 无效: {}", handle.record_id))?;
        let _ = self.call_action(
            "DeleteRecord",
            &json!({
                "Domain": handle.domain,
                "RecordId": record_id,
            }),
        )?;
        Ok(())
    }
}

// ============================================================================
// Factory, Verify Entry, and DoH Propagation Helper
// ============================================================================

pub fn build_provider(
    provider: &str,
    credentials_json: &str,
) -> Result<Box<dyn DnsProvider>, String> {
    match provider.trim().to_ascii_lowercase().as_str() {
        "huawei" => Ok(Box::new(HuaweiDnsProvider::from_json(credentials_json)?)),
        "webhook" => Ok(Box::new(WebhookDnsProvider::from_json(credentials_json)?)),
        "cloudflare" => Ok(Box::new(CloudflareDnsProvider::from_json(
            credentials_json,
        )?)),
        "aliyun" => Ok(Box::new(AliyunDnsProvider::from_json(credentials_json)?)),
        "dnspod" => Ok(Box::new(DnspodDnsProvider::from_json(credentials_json)?)),
        other => Err(format!("不支持的 DNS 服务商: {other}")),
    }
}

pub fn dns_verify_account_json(provider: &str, credentials_json: &str) -> Result<String, String> {
    let result = build_provider(provider, credentials_json).and_then(|p| p.verify());
    let payload = match result {
        Ok(msg) => json!({ "ok": true, "message": msg }),
        Err(err) => json!({ "ok": false, "message": err }),
    };
    serde_json::to_string(&payload).map_err(|e| format!("failed to serialize verify result: {e}"))
}

fn doh_has_txt(agent: &ureq::Agent, url: &str, expected: &str) -> bool {
    let res = agent.get(url).set("Accept", "application/dns-json").call();
    let Ok((status, text)) = read_ureq_response(res) else {
        return false;
    };
    if !(200..300).contains(&status) {
        return false;
    }
    let Ok(parsed) = serde_json::from_str::<Value>(&text) else {
        return false;
    };
    let Some(answers) = parsed["Answer"].as_array() else {
        return false;
    };
    for ans in answers {
        if let Some(data) = ans["data"].as_str() {
            let cleaned = data.trim().trim_matches('"').replace("\" \"", "");
            if cleaned == expected || cleaned.contains(expected) {
                return true;
            }
        }
    }
    false
}

pub fn wait_for_txt_propagation(
    fqdn: &str,
    expected_value: &str,
    wait_secs: u64,
    check_doh: bool,
    logs: &mut Vec<String>,
) {
    let norm = normalize_domain(fqdn);
    let max_wait = wait_secs.clamp(5, 300);
    if !check_doh {
        logs.push(format!(
            "等待 DNS TXT 生效（固定等待 {max_wait} 秒）: {norm}"
        ));
        std::thread::sleep(Duration::from_secs(max_wait));
        return;
    }

    let agent = make_agent(10);
    let encoded = urlencoding::encode(&norm);
    let alidns_url = format!("https://dns.alidns.com/resolve?name={encoded}&type=16");
    let cf_url = format!("https://cloudflare-dns.com/dns-query?name={encoded}&type=TXT");

    let start = Instant::now();
    let min_settle = Duration::from_secs(10.min(max_wait));
    std::thread::sleep(min_settle);

    let deadline = start + Duration::from_secs(max_wait);
    let mut attempts = 0u32;
    loop {
        attempts += 1;
        let ok_ali = doh_has_txt(&agent, &alidns_url, expected_value);
        let ok_cf = doh_has_txt(&agent, &cf_url, expected_value);
        if ok_ali || ok_cf {
            logs.push(format!(
                "DoH 已检测到 TXT 记录生效 ({norm}, 第 {attempts} 次探测, ali={ok_ali}, cf={ok_cf})"
            ));
            return;
        }
        if Instant::now() >= deadline {
            logs.push(format!(
                "DoH 探测超时（{max_wait} 秒，仍将继续向 CA 提交验证）: {norm}"
            ));
            return;
        }
        std::thread::sleep(Duration::from_secs(5));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn match_zone_handles_wildcards_and_multilevel_tlds() {
        let zones = vec![
            "example.com".to_string(),
            "sub.example.com".to_string(),
            "example.com.cn".to_string(),
        ];

        assert_eq!(
            match_zone_and_rr("_acme-challenge.example.com", &zones),
            Some(("example.com".to_string(), "_acme-challenge".to_string()))
        );
        assert_eq!(
            match_zone_and_rr("_acme-challenge.a.sub.example.com.", &zones),
            Some((
                "sub.example.com".to_string(),
                "_acme-challenge.a".to_string()
            ))
        );
        assert_eq!(
            match_zone_and_rr("*.example.com.cn", &zones),
            Some(("example.com.cn".to_string(), "@".to_string()))
        );
        assert_eq!(
            match_zone_and_rr("_acme-challenge.example.com.cn", &zones),
            Some(("example.com.cn".to_string(), "_acme-challenge".to_string()))
        );
        assert_eq!(match_zone_and_rr("_acme-challenge.other.org", &zones), None);
    }

    #[test]
    fn huawei_sdk_hmac_sha256_produces_expected_header_format() {
        let provider = HuaweiDnsProvider::from_json(
            r#"{"access_key":"AKTEST","secret_key":"SKTEST","region":"cn-north-4"}"#,
        )
        .unwrap();
        let (auth, canonical_query) = provider
            .sign_request(
                "GET",
                "/v2/zones",
                &[
                    ("type".into(), "public".into()),
                    ("limit".into(), "1".into()),
                ],
                "20261223T020000Z",
                b"",
            )
            .unwrap();
        assert_eq!(canonical_query, "limit=1&type=public");
        assert!(auth.starts_with(
            "SDK-HMAC-SHA256 Access=AKTEST, SignedHeaders=content-type;host;x-sdk-date, Signature="
        ));
        let sig = auth.split("Signature=").nth(1).unwrap();
        assert_eq!(sig.len(), 64);
        assert!(sig.chars().all(|c| c.is_ascii_hexdigit()));
    }

    #[test]
    fn aliyun_rfc3986_encoding_and_signature() {
        assert_eq!(rfc3986_encode("a b~*"), "a%20b~%2A");
        let provider = AliyunDnsProvider::from_json(
            r#"{"access_key_id":"AKID","access_key_secret":"SECRET"}"#,
        )
        .unwrap();
        let mut params = BTreeMap::new();
        params.insert("Action".into(), "DescribeDomains".into());
        let signed = provider.sign_params(params).unwrap();
        assert!(signed.contains("AccessKeyId=AKID"));
        assert!(signed.contains("SignatureMethod=HMAC-SHA1"));
        assert!(signed.contains("&Signature="));
    }

    #[test]
    fn dnspod_tc3_signature_format() {
        let provider =
            DnspodDnsProvider::from_json(r#"{"secret_id":"SID","secret_key":"SKEY"}"#).unwrap();
        let auth = provider
            .sign_tc3("DescribeDomainList", 1700000000, "2023-11-14", b"{}")
            .unwrap();
        assert!(auth.starts_with(
            "TC3-HMAC-SHA256 Credential=SID/2023-11-14/dnspod/tc3_request, SignedHeaders=content-type;host;x-tc-action, Signature="
        ));
        let sig = auth.split("Signature=").nth(1).unwrap();
        assert_eq!(sig.len(), 64);
    }

    #[test]
    fn webhook_validates_scheme_and_computes_hmac() {
        assert!(WebhookDnsProvider::from_json(r#"{"endpoint_url":"ftp://bad"}"#).is_err());
        let provider = WebhookDnsProvider::from_json(
            r#"{"endpoint_url":"https://dns.example.com/hook","hmac_secret":"mysecret"}"#,
        )
        .unwrap();
        let hdr = provider
            .compute_hmac_header(br#"{"action":"verify"}"#)
            .unwrap()
            .unwrap();
        assert!(hdr.starts_with("sha256="));
        assert_eq!(hdr.len(), 7 + 64);
    }
}
