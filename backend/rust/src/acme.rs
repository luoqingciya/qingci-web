use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64URL;
use base64::Engine;
use chrono::{DateTime, TimeZone, Utc};
use hmac::{Hmac, Mac};
use pem::{parse_many, Pem};
use rcgen::{CertificateParams, KeyPair, PKCS_ECDSA_P256_SHA256, PKCS_ECDSA_P384_SHA384};
use ring::rand::SystemRandom;
use ring::signature::{EcdsaKeyPair, KeyPair as RingKeyPair, ECDSA_P256_SHA256_FIXED_SIGNING};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use x509_parser::extensions::GeneralName;
use x509_parser::prelude::{FromDer, X509Certificate};
use x509_parser::public_key::PublicKey;

use crate::dns_providers::{
    build_provider, make_agent, normalize_domain, wait_for_txt_propagation, DnsRecordHandle,
};

type HmacSha256 = Hmac<Sha256>;

#[derive(Debug, Serialize, Deserialize)]
pub struct CertInfo {
    pub subject_cn: String,
    pub domains: Vec<String>,
    pub issuer_cn: String,
    pub issuer_org: String,
    pub serial_hex: String,
    pub not_before: String,
    pub not_after: String,
    pub days_remaining: i64,
    pub fingerprint_sha256: String,
    pub key_algorithm: String,
    pub chain_length: usize,
}

#[derive(Debug, Deserialize)]
struct AcmeIssueRequest {
    directory_url: String,
    email: String,
    #[serde(default)]
    account_key_pem: Option<String>,
    #[serde(default)]
    eab_kid: Option<String>,
    #[serde(default)]
    eab_hmac_key: Option<String>,
    domains: Vec<String>,
    #[serde(default = "default_key_type")]
    key_type: String,
    dns_provider: String,
    dns_credentials_json: String,
    #[serde(default = "default_prop_wait")]
    propagation_wait_secs: u64,
    #[serde(default = "default_prop_doh")]
    propagation_check_doh: bool,
}

fn default_key_type() -> String {
    "ec256".to_string()
}

fn default_prop_wait() -> u64 {
    60
}

fn default_prop_doh() -> bool {
    true
}

#[derive(Debug, Serialize)]
struct AcmeIssueResult {
    ok: bool,
    fullchain_pem: Option<String>,
    privkey_pem: Option<String>,
    account_key_pem: Option<String>,
    account_url: Option<String>,
    cert_info: Option<CertInfo>,
    logs: Vec<String>,
    error: Option<String>,
}

fn log_line(logs: &mut Vec<String>, msg: impl Into<String>) {
    let ts = Utc::now().format("%Y-%m-%dT%H:%M:%SZ");
    logs.push(format!("[{ts}] {}", msg.into()));
}

pub fn acme_generate_account_key_pem() -> Result<String, String> {
    let rng = SystemRandom::new();
    let doc = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng)
        .map_err(|_| "failed to generate ACME ECDSA P-256 account key".to_string())?;
    let p = Pem::new("PRIVATE KEY", doc.as_ref().to_vec());
    Ok(pem::encode(&p))
}

fn extract_ec_p256_jwk(key_pair: &EcdsaKeyPair) -> Result<Value, String> {
    // Uncompressed EC point format: 0x04 || X (32 bytes) || Y (32 bytes)
    let pub_bytes = key_pair.public_key().as_ref();
    if pub_bytes.len() != 65 || pub_bytes[0] != 0x04 {
        return Err("unexpected ECDSA P-256 public key format".to_string());
    }
    let x = B64URL.encode(&pub_bytes[1..33]);
    let y = B64URL.encode(&pub_bytes[33..65]);
    Ok(json!({
        "crv": "P-256",
        "kty": "EC",
        "x": x,
        "y": y,
    }))
}

fn jwk_thumbprint(jwk: &Value) -> Result<String, String> {
    let crv = jwk["crv"].as_str().ok_or("JWK missing crv")?;
    let kty = jwk["kty"].as_str().ok_or("JWK missing kty")?;
    let x = jwk["x"].as_str().ok_or("JWK missing x")?;
    let y = jwk["y"].as_str().ok_or("JWK missing y")?;
    // RFC 7638 lexicographically sorted members with no whitespace
    let canonical = format!(r#"{{"crv":"{crv}","kty":"{kty}","x":"{x}","y":"{y}"}}"#);
    let digest = Sha256::digest(canonical.as_bytes());
    Ok(B64URL.encode(digest))
}

fn dns01_txt_value(token: &str, thumbprint: &str) -> String {
    let key_auth = format!("{token}.{thumbprint}");
    B64URL.encode(Sha256::digest(key_auth.as_bytes()))
}

fn sign_jws_es256(
    key_pair: &EcdsaKeyPair,
    protected_json: &Value,
    payload_bytes: &[u8],
) -> Result<String, String> {
    let protected_raw =
        serde_json::to_vec(protected_json).map_err(|e| format!("JWS protected encode: {e}"))?;
    let protected_b64 = B64URL.encode(protected_raw);
    let payload_b64 = B64URL.encode(payload_bytes);
    let signing_input = format!("{protected_b64}.{payload_b64}");

    let rng = SystemRandom::new();
    let sig = key_pair
        .sign(&rng, signing_input.as_bytes())
        .map_err(|_| "ES256 JWS signing failed".to_string())?;
    let sig_b64 = B64URL.encode(sig.as_ref());

    serde_json::to_string(&json!({
        "protected": protected_b64,
        "payload": payload_b64,
        "signature": sig_b64,
    }))
    .map_err(|e| format!("JWS encode error: {e}"))
}

fn decode_eab_hmac_key(raw: &str) -> Result<Vec<u8>, String> {
    let trimmed = raw.trim();
    if let Ok(bytes) = B64URL.decode(trimmed) {
        return Ok(bytes);
    }
    let padded = match trimmed.len() % 4 {
        2 => format!("{trimmed}=="),
        3 => format!("{trimmed}="),
        _ => trimmed.to_string(),
    };
    base64::engine::general_purpose::URL_SAFE
        .decode(padded.as_bytes())
        .or_else(|_| base64::engine::general_purpose::STANDARD.decode(trimmed.as_bytes()))
        .map_err(|e| format!("EAB HMAC Key Base64 解码失败: {e}"))
}

fn build_eab_jws(
    eab_kid: &str,
    eab_hmac_key: &str,
    account_jwk: &Value,
    new_account_url: &str,
) -> Result<Value, String> {
    let key_bytes = decode_eab_hmac_key(eab_hmac_key)?;
    let protected_json = json!({
        "alg": "HS256",
        "kid": eab_kid.trim(),
        "url": new_account_url,
    });
    let protected_b64 =
        B64URL.encode(serde_json::to_vec(&protected_json).map_err(|e| format!("{e}"))?);
    let payload_b64 = B64URL.encode(serde_json::to_vec(account_jwk).map_err(|e| format!("{e}"))?);
    let signing_input = format!("{protected_b64}.{payload_b64}");
    let mut mac =
        HmacSha256::new_from_slice(&key_bytes).map_err(|e| format!("EAB HMAC init error: {e}"))?;
    mac.update(signing_input.as_bytes());
    let sig_b64 = B64URL.encode(mac.finalize().into_bytes());
    Ok(json!({
        "protected": protected_b64,
        "payload": payload_b64,
        "signature": sig_b64,
    }))
}

fn parse_asn1_utc(ts: i64) -> DateTime<Utc> {
    Utc.timestamp_opt(ts, 0).single().unwrap_or_else(Utc::now)
}

fn format_fingerprint_sha256(der: &[u8]) -> String {
    let digest = Sha256::digest(der);
    digest
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect::<Vec<_>>()
        .join(":")
}

fn describe_public_key(cert: &X509Certificate<'_>) -> String {
    match cert.public_key().parsed() {
        Ok(PublicKey::RSA(rsa)) => format!("RSA {}", rsa.key_size()),
        Ok(PublicKey::EC(ec)) => {
            let bits = (ec.data().len().saturating_sub(1)) * 4;
            match bits {
                256 => "ECDSA P-256".to_string(),
                384 => "ECDSA P-384".to_string(),
                521 | 528 => "ECDSA P-521".to_string(),
                _ => format!("ECDSA ({bits}-bit)"),
            }
        }
        Ok(PublicKey::Unknown(_)) => "Unknown".to_string(),
        _ => "Unknown".to_string(),
    }
}

pub fn cert_parse_pem_core(cert_pem: &str) -> Result<CertInfo, String> {
    let blocks = parse_many(cert_pem).map_err(|e| format!("证书 PEM 解析失败: {e}"))?;
    let certs: Vec<&Pem> = blocks.iter().filter(|b| b.tag() == "CERTIFICATE").collect();
    if certs.is_empty() {
        return Err("未在 PEM 中找到 CERTIFICATE 证书块".to_string());
    }
    let leaf_der = certs[0].contents();
    let (_, cert) =
        X509Certificate::from_der(leaf_der).map_err(|e| format!("X.509 证书 DER 解析失败: {e}"))?;

    let subject_cn = cert
        .subject()
        .iter_common_name()
        .next()
        .and_then(|v| v.as_str().ok())
        .unwrap_or("")
        .to_string();
    let issuer_cn = cert
        .issuer()
        .iter_common_name()
        .next()
        .and_then(|v| v.as_str().ok())
        .unwrap_or("")
        .to_string();
    let issuer_org = cert
        .issuer()
        .iter_organization()
        .next()
        .and_then(|v| v.as_str().ok())
        .unwrap_or("")
        .to_string();

    let mut domains = Vec::new();
    let mut seen = HashSet::new();
    if let Ok(Some(san)) = cert.subject_alternative_name() {
        for name in &san.value.general_names {
            if let GeneralName::DNSName(dns) = name {
                let d = dns.trim().to_ascii_lowercase();
                if !d.is_empty() && seen.insert(d.clone()) {
                    domains.push(d);
                }
            }
        }
    }
    if domains.is_empty() && !subject_cn.is_empty() {
        domains.push(subject_cn.to_ascii_lowercase());
    }

    let nb = parse_asn1_utc(cert.validity().not_before.timestamp());
    let na = parse_asn1_utc(cert.validity().not_after.timestamp());
    let now = Utc::now();
    let days_remaining = (na - now).num_days();

    Ok(CertInfo {
        subject_cn,
        domains,
        issuer_cn,
        issuer_org,
        serial_hex: cert.raw_serial_as_string().to_ascii_uppercase(),
        not_before: nb.to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
        not_after: na.to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
        days_remaining,
        fingerprint_sha256: format_fingerprint_sha256(leaf_der),
        key_algorithm: describe_public_key(&cert),
        chain_length: certs.len(),
    })
}

pub fn cert_parse_pem_json(cert_pem: &str) -> Result<String, String> {
    let info = cert_parse_pem_core(cert_pem)?;
    serde_json::to_string(&info).map_err(|e| format!("failed to serialize cert info: {e}"))
}

pub fn cert_validate_pair_json(cert_pem: &str, key_pem: &str) -> Result<String, String> {
    let info = cert_parse_pem_core(cert_pem)?;
    let key_blocks = parse_many(key_pem).map_err(|e| format!("私钥 PEM 解析失败: {e}"))?;
    let has_key = key_blocks
        .iter()
        .any(|b| b.tag().ends_with("PRIVATE KEY") && !b.contents().is_empty());
    if !has_key {
        return Err("未在私钥 PEM 中找到有效的 PRIVATE KEY 数据块".to_string());
    }
    serde_json::to_string(&info).map_err(|e| format!("failed to serialize cert info: {e}"))
}

struct AcmeClient {
    agent: ureq::Agent,
    new_nonce_url: String,
    new_account_url: String,
    new_order_url: String,
    key_pair: EcdsaKeyPair,
    jwk: Value,
    thumbprint: String,
    account_url: Option<String>,
    nonce: Option<String>,
}

impl AcmeClient {
    fn from_directory(directory_url: &str, account_key_pem: &str) -> Result<Self, String> {
        let dir_url = directory_url.trim();
        if !(dir_url.starts_with("https://") || dir_url.starts_with("http://")) {
            return Err("ACME Directory URL 必须以 http:// 或 https:// 开头".to_string());
        }
        let key_blocks =
            parse_many(account_key_pem).map_err(|e| format!("ACME 账户私钥 PEM 解析失败: {e}"))?;
        let key_pem = key_blocks
            .iter()
            .find(|b| b.tag() == "PRIVATE KEY")
            .ok_or_else(|| "ACME 账户私钥必须是 PKCS#8 PRIVATE KEY PEM 格式".to_string())?;
        let rng = SystemRandom::new();
        let key_pair =
            EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, key_pem.contents(), &rng)
                .map_err(|_| "ACME 账户私钥无效（需要 ECDSA P-256 PKCS#8）".to_string())?;
        let jwk = extract_ec_p256_jwk(&key_pair)?;
        let thumbprint = jwk_thumbprint(&jwk)?;

        let agent = make_agent(30);
        let dir_resp = agent
            .get(dir_url)
            .call()
            .map_err(|e| format!("获取 ACME Directory 失败: {e}"))?;
        let dir_json: Value = dir_resp
            .into_json()
            .map_err(|e| format!("解析 ACME Directory JSON 失败: {e}"))?;

        let new_nonce_url = dir_json["newNonce"]
            .as_str()
            .ok_or("ACME Directory 缺少 newNonce")?
            .to_string();
        let new_account_url = dir_json["newAccount"]
            .as_str()
            .ok_or("ACME Directory 缺少 newAccount")?
            .to_string();
        let new_order_url = dir_json["newOrder"]
            .as_str()
            .ok_or("ACME Directory 缺少 newOrder")?
            .to_string();

        Ok(Self {
            agent,
            new_nonce_url,
            new_account_url,
            new_order_url,
            key_pair,
            jwk,
            thumbprint,
            account_url: None,
            nonce: None,
        })
    }

    fn fetch_nonce(&mut self) -> Result<String, String> {
        let resp = self
            .agent
            .head(&self.new_nonce_url)
            .call()
            .map_err(|e| format!("获取 ACME Replay-Nonce 失败: {e}"))?;
        let nonce = resp
            .header("replay-nonce")
            .ok_or("ACME 服务器未返回 Replay-Nonce 响应头")?
            .to_string();
        self.nonce = Some(nonce.clone());
        Ok(nonce)
    }

    fn next_nonce(&mut self) -> Result<String, String> {
        if let Some(n) = self.nonce.take() {
            return Ok(n);
        }
        self.fetch_nonce()
    }

    fn signed_post(
        &mut self,
        url: &str,
        payload: Option<&Value>,
        use_jwk: bool,
    ) -> Result<(u16, Option<String>, String), String> {
        let payload_bytes = match payload {
            Some(v) => serde_json::to_vec(v).map_err(|e| format!("payload encode error: {e}"))?,
            None => Vec::new(), // POST-as-GET
        };

        for attempt in 0..3 {
            let nonce = self.next_nonce()?;
            let mut protected = json!({
                "alg": "ES256",
                "nonce": nonce,
                "url": url,
            });
            if use_jwk {
                protected["jwk"] = self.jwk.clone();
            } else {
                let kid = self
                    .account_url
                    .clone()
                    .ok_or("ACME account_url 尚未初始化")?;
                protected["kid"] = json!(kid);
            }

            let body = sign_jws_es256(&self.key_pair, &protected, &payload_bytes)?;
            let res = self
                .agent
                .post(url)
                .set("Content-Type", "application/jose+json")
                .send_string(&body);

            let (status, location, new_nonce, text) = match res {
                Ok(resp) => {
                    let status = resp.status();
                    let loc = resp.header("location").map(|s| s.to_string());
                    let nn = resp.header("replay-nonce").map(|s| s.to_string());
                    let text = resp.into_string().unwrap_or_default();
                    (status, loc, nn, text)
                }
                Err(ureq::Error::Status(status, resp)) => {
                    let loc = resp.header("location").map(|s| s.to_string());
                    let nn = resp.header("replay-nonce").map(|s| s.to_string());
                    let text = resp.into_string().unwrap_or_default();
                    (status, loc, nn, text)
                }
                Err(ureq::Error::Transport(err)) => {
                    return Err(format!("ACME HTTP 传输错误 ({url}): {err}"));
                }
            };

            if let Some(nn) = new_nonce {
                self.nonce = Some(nn);
            }
            if status == 400 && text.contains("badNonce") && attempt < 2 {
                continue;
            }
            return Ok((status, location, text));
        }

        Err("ACME Replay-Nonce 重试次数耗尽".to_string())
    }

    fn ensure_account(
        &mut self,
        email: &str,
        eab_kid: Option<&str>,
        eab_hmac_key: Option<&str>,
    ) -> Result<String, String> {
        let contact = if email.trim().is_empty() {
            vec![]
        } else {
            vec![format!("mailto:{}", email.trim())]
        };
        let mut payload = json!({
            "termsOfServiceAgreed": true,
            "contact": contact,
        });
        if let (Some(kid), Some(hmac_key)) = (eab_kid, eab_hmac_key) {
            if !kid.trim().is_empty() && !hmac_key.trim().is_empty() {
                payload["externalAccountBinding"] =
                    build_eab_jws(kid, hmac_key, &self.jwk, &self.new_account_url)?;
            }
        }
        let (status, location, text) =
            self.signed_post(&self.new_account_url.clone(), Some(&payload), true)?;
        if !(200..300).contains(&status) {
            return Err(format!("ACME 账户注册失败 (HTTP {status}): {text}"));
        }
        let acct_url = location.ok_or("ACME newAccount 未返回 Location 账户地址")?;
        self.account_url = Some(acct_url.clone());
        Ok(acct_url)
    }

    fn create_order(&mut self, domains: &[String]) -> Result<(String, Value), String> {
        let identifiers: Vec<Value> = domains
            .iter()
            .map(|d| json!({ "type": "dns", "value": d }))
            .collect();
        let (status, location, text) = self.signed_post(
            &self.new_order_url.clone(),
            Some(&json!({ "identifiers": identifiers })),
            false,
        )?;
        if !(200..300).contains(&status) {
            return Err(format!("ACME 创建订单失败 (HTTP {status}): {text}"));
        }
        let order_url = location.ok_or("ACME newOrder 未返回 Location 订单地址")?;
        let order_json: Value =
            serde_json::from_str(&text).map_err(|e| format!("解析 ACME Order 失败: {e}"))?;
        Ok((order_url, order_json))
    }

    fn post_as_get_json(&mut self, url: &str) -> Result<Value, String> {
        let (status, _, text) = self.signed_post(url, None, false)?;
        if !(200..300).contains(&status) {
            return Err(format!("ACME GET 失败 (HTTP {status}, {url}): {text}"));
        }
        serde_json::from_str(&text).map_err(|e| format!("ACME JSON 解析失败 ({url}): {e}"))
    }

    fn trigger_challenge(&mut self, url: &str) -> Result<(), String> {
        let (status, _, text) = self.signed_post(url, Some(&json!({})), false)?;
        if !(200..300).contains(&status) {
            return Err(format!("ACME 触发 DNS-01 挑战失败 (HTTP {status}): {text}"));
        }
        Ok(())
    }

    fn finalize_order(&mut self, finalize_url: &str, csr_der: &[u8]) -> Result<Value, String> {
        let csr_b64 = B64URL.encode(csr_der);
        let (status, _, text) =
            self.signed_post(finalize_url, Some(&json!({ "csr": csr_b64 })), false)?;
        if !(200..300).contains(&status) {
            return Err(format!("ACME 提交 CSR 失败 (HTTP {status}): {text}"));
        }
        serde_json::from_str(&text).map_err(|e| format!("解析 finalize 响应失败: {e}"))
    }

    fn download_certificate(&mut self, cert_url: &str) -> Result<String, String> {
        let (status, _, text) = self.signed_post(cert_url, None, false)?;
        if !(200..300).contains(&status) {
            return Err(format!("ACME 下载证书链失败 (HTTP {status}): {text}"));
        }
        Ok(text)
    }
}

fn generate_csr_and_key(domains: &[String], key_type: &str) -> Result<(Vec<u8>, String), String> {
    let alg = match key_type.trim().to_ascii_lowercase().as_str() {
        "ec384" => &PKCS_ECDSA_P384_SHA384,
        _ => &PKCS_ECDSA_P256_SHA256,
    };
    let key_pair = KeyPair::generate_for(alg).map_err(|e| format!("生成域名私钥失败: {e}"))?;
    let mut params =
        CertificateParams::new(domains.to_vec()).map_err(|e| format!("构建 CSR 参数失败: {e}"))?;
    // RFC 8555 §7.4 requires exactly the identifiers from newOrder. rcgen
    // otherwise inserts a default common name in addition to our DNS SANs.
    params.distinguished_name = rcgen::DistinguishedName::new();
    let csr = params
        .serialize_request(&key_pair)
        .map_err(|e| format!("生成 CSR 失败: {e}"))?;
    Ok((csr.der().to_vec(), key_pair.serialize_pem()))
}

fn issue_inner(
    req: &AcmeIssueRequest,
    logs: &mut Vec<String>,
) -> Result<(String, String, String, String, CertInfo), String> {
    let mut domains = Vec::new();
    let mut seen = HashSet::new();
    for raw in &req.domains {
        let d = raw
            .trim()
            .to_ascii_lowercase()
            .trim_end_matches('.')
            .to_string();
        if !d.is_empty() && seen.insert(d.clone()) {
            domains.push(d);
        }
    }
    if domains.is_empty() {
        return Err("域名列表不能为空".to_string());
    }

    let account_key_pem = match req.account_key_pem.as_deref() {
        Some(k) if !k.trim().is_empty() => k.to_string(),
        _ => {
            log_line(
                logs,
                "未检测到 ACME 账户私钥，正在生成 ECDSA P-256 账户密钥...",
            );
            acme_generate_account_key_pem()?
        }
    };

    log_line(
        logs,
        format!("连接 ACME Directory: {}", req.directory_url.trim()),
    );
    let mut client = AcmeClient::from_directory(&req.directory_url, &account_key_pem)?;
    let account_url = client.ensure_account(
        &req.email,
        req.eab_kid.as_deref(),
        req.eab_hmac_key.as_deref(),
    )?;
    log_line(logs, format!("ACME 账户就绪: {account_url}"));

    let dns_provider = build_provider(&req.dns_provider, &req.dns_credentials_json)?;
    let (order_url, order_json) = client.create_order(&domains)?;
    let finalize_url = order_json["finalize"]
        .as_str()
        .ok_or("ACME 订单缺少 finalize URL")?
        .to_string();
    let authz_urls: Vec<String> = order_json["authorizations"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default();

    log_line(
        logs,
        format!(
            "已创建 ACME 订单，域名: {}，授权数: {}",
            domains.join(", "),
            authz_urls.len()
        ),
    );

    let mut created_handles: Vec<DnsRecordHandle> = Vec::new();
    let mut challenge_urls: Vec<(String, String)> = Vec::new();
    let mut pending_txt_checks: HashMap<String, String> = HashMap::new();

    let flow_result: Result<(String, String, CertInfo), String> = (|| {
        for authz_url in &authz_urls {
            let authz = client.post_as_get_json(authz_url)?;
            let status = authz["status"].as_str().unwrap_or("");
            let ident = authz["identifier"]["value"].as_str().unwrap_or("");
            if status == "valid" {
                log_line(logs, format!("域名授权已有效，跳过 DNS-01: {ident}"));
                continue;
            }
            let challenges = authz["challenges"]
                .as_array()
                .ok_or_else(|| format!("域名 {ident} 未返回 challenges"))?;
            let dns_chal = challenges
                .iter()
                .find(|c| c["type"].as_str() == Some("dns-01"))
                .ok_or_else(|| format!("域名 {ident} 不支持 dns-01 挑战"))?;
            let chal_url = dns_chal["url"]
                .as_str()
                .ok_or("dns-01 challenge 缺少 url")?
                .to_string();
            let token = dns_chal["token"]
                .as_str()
                .ok_or("dns-01 challenge 缺少 token")?;
            let txt_value = dns01_txt_value(token, &client.thumbprint);
            let base_domain = normalize_domain(ident);
            let fqdn = format!("_acme-challenge.{base_domain}");

            log_line(
                logs,
                format!("通过 {} 添加 TXT 记录: {fqdn}", req.dns_provider),
            );
            let handle = dns_provider.create_txt(&fqdn, &txt_value)?;
            log_line(logs, format!("TXT 记录已创建 (id={})", handle.record_id));
            created_handles.push(handle);
            pending_txt_checks.insert(fqdn, txt_value);
            challenge_urls.push((ident.to_string(), chal_url));
        }

        if !pending_txt_checks.is_empty() {
            for (fqdn, txt_value) in &pending_txt_checks {
                wait_for_txt_propagation(
                    fqdn,
                    txt_value,
                    req.propagation_wait_secs,
                    req.propagation_check_doh,
                    logs,
                );
            }
            for (ident, chal_url) in &challenge_urls {
                log_line(logs, format!("通知 ACME 验证 DNS-01: {ident}"));
                client.trigger_challenge(chal_url)?;
            }
        }

        let poll_deadline = Instant::now() + Duration::from_secs(180);
        let mut current_order = client.post_as_get_json(&order_url)?;
        loop {
            let status = current_order["status"].as_str().unwrap_or("");
            match status {
                "ready" | "valid" => break,
                "invalid" => {
                    return Err(format!("ACME 订单校验失败: {current_order}"));
                }
                _ => {
                    if Instant::now() >= poll_deadline {
                        return Err(format!("等待 ACME 订单 ready 超时（最后状态: {status}）"));
                    }
                    std::thread::sleep(Duration::from_secs(3));
                    current_order = client.post_as_get_json(&order_url)?;
                }
            }
        }

        if current_order["status"].as_str() == Some("ready") {
            log_line(
                logs,
                format!("订单已就绪，正在生成域名密钥 ({}) 与 CSR...", req.key_type),
            );
            let (csr_der, privkey_pem) = generate_csr_and_key(&domains, &req.key_type)?;
            let mut fin_order = client.finalize_order(&finalize_url, &csr_der)?;
            let fin_deadline = Instant::now() + Duration::from_secs(120);
            loop {
                let st = fin_order["status"].as_str().unwrap_or("");
                match st {
                    "valid" => break,
                    "invalid" => {
                        return Err(format!("ACME 签发失败: {fin_order}"));
                    }
                    _ => {
                        if Instant::now() >= fin_deadline {
                            return Err(format!("等待 ACME 签发完成超时（最后状态: {st}）"));
                        }
                        std::thread::sleep(Duration::from_secs(3));
                        fin_order = client.post_as_get_json(&order_url)?;
                    }
                }
            }
            let cert_url = fin_order["certificate"]
                .as_str()
                .ok_or("ACME 订单 valid 但未返回 certificate URL")?;
            log_line(logs, "正在下载 fullchain 证书链...");
            let fullchain_pem = client.download_certificate(cert_url)?;
            let cert_info = cert_parse_pem_core(&fullchain_pem)?;
            log_line(
                logs,
                format!(
                    "证书签发成功！颁发者: {}，有效期至: {}",
                    if cert_info.issuer_org.is_empty() {
                        &cert_info.issuer_cn
                    } else {
                        &cert_info.issuer_org
                    },
                    cert_info.not_after
                ),
            );
            Ok((fullchain_pem, privkey_pem, cert_info))
        } else {
            Err("ACME 订单在提交 CSR 前已变为 valid，但缺少本地私钥".to_string())
        }
    })();

    // Always clean up DNS TXT records regardless of success or error
    for handle in &created_handles {
        match dns_provider.delete_txt(handle) {
            Ok(()) => log_line(
                logs,
                format!(
                    "已清理 DNS TXT 记录: {} (id={})",
                    handle.fqdn, handle.record_id
                ),
            ),
            Err(err) => log_line(
                logs,
                format!(
                    "清理 DNS TXT 记录失败（请手动检查）: {} -> {err}",
                    handle.fqdn
                ),
            ),
        }
    }

    let (fullchain_pem, privkey_pem, cert_info) = flow_result?;
    Ok((
        fullchain_pem,
        privkey_pem,
        account_key_pem,
        account_url,
        cert_info,
    ))
}

pub fn acme_issue_certificate_json(request_json: &str) -> Result<String, String> {
    let req: AcmeIssueRequest =
        serde_json::from_str(request_json).map_err(|e| format!("ACME 请求参数解析失败: {e}"))?;
    let mut logs = Vec::new();
    let result = match issue_inner(&req, &mut logs) {
        Ok((fullchain_pem, privkey_pem, account_key_pem, account_url, cert_info)) => {
            AcmeIssueResult {
                ok: true,
                fullchain_pem: Some(fullchain_pem),
                privkey_pem: Some(privkey_pem),
                account_key_pem: Some(account_key_pem),
                account_url: Some(account_url),
                cert_info: Some(cert_info),
                logs,
                error: None,
            }
        }
        Err(err) => {
            log_line(&mut logs, format!("签发流程失败: {err}"));
            AcmeIssueResult {
                ok: false,
                fullchain_pem: None,
                privkey_pem: None,
                account_key_pem: None,
                account_url: None,
                cert_info: None,
                logs,
                error: Some(err),
            }
        }
    };
    serde_json::to_string(&result).map_err(|e| format!("failed to serialize ACME result: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn csr_contains_only_the_ordered_dns_names() {
        use x509_parser::certification_request::X509CertificationRequest;
        use x509_parser::extensions::ParsedExtension;
        for (key_type, names) in [
            ("ec256", vec!["git.example.org"]),
            (
                "ec384",
                vec!["example.org", "*.example.org", "git.example.org"],
            ),
        ] {
            let domains = names.iter().map(|s| s.to_string()).collect::<Vec<_>>();
            let (der, _) = generate_csr_and_key(&domains, key_type).unwrap();
            let (_, csr) = X509CertificationRequest::from_der(&der).unwrap();
            let subject = &csr.certification_request_info.subject;
            assert!(
                subject.iter_common_name().next().is_none(),
                "unexpected CSR subject: {subject}"
            );
            let san = csr
                .requested_extensions()
                .unwrap()
                .find_map(|ext| match ext {
                    ParsedExtension::SubjectAlternativeName(san) => Some(san),
                    _ => None,
                })
                .expect("order identifiers must be encoded in subjectAltName");
            let actual: Vec<_> = san
                .general_names
                .iter()
                .map(|name| match name {
                    GeneralName::DNSName(dns) => *dns,
                    _ => panic!("unexpected non-DNS identifier"),
                })
                .collect();
            assert_eq!(actual, names);
        }
    }

    #[test]
    fn account_key_jwk_thumbprint_and_jws_signing() {
        let key_pem = acme_generate_account_key_pem().expect("generate key");
        assert!(key_pem.contains("BEGIN PRIVATE KEY"));

        let blocks = parse_many(&key_pem).unwrap();
        let rng = SystemRandom::new();
        let kp =
            EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, blocks[0].contents(), &rng)
                .unwrap();
        let jwk = extract_ec_p256_jwk(&kp).unwrap();
        assert_eq!(jwk["kty"], "EC");
        assert_eq!(jwk["crv"], "P-256");

        let tp = jwk_thumbprint(&jwk).unwrap();
        assert_eq!(tp.len(), 43); // 32 bytes base64url no padding

        let txt = dns01_txt_value("sample-token", &tp);
        assert_eq!(txt.len(), 43);

        let jws_str = sign_jws_es256(
            &kp,
            &json!({"alg": "ES256", "nonce": "n1", "url": "https://acme.test/newOrder"}),
            br#"{"test":true}"#,
        )
        .unwrap();
        let jws: Value = serde_json::from_str(&jws_str).unwrap();
        assert!(jws["protected"].is_string());
        assert!(jws["payload"].is_string());
        assert!(jws["signature"].is_string());

        let eab = build_eab_jws(
            "eab-kid-1",
            &B64URL.encode(b"super-secret-hmac-key-bytes"),
            &jwk,
            "https://acme.test/newAccount",
        )
        .unwrap();
        assert!(eab["protected"].is_string());
        assert!(eab["signature"].is_string());
    }

    #[test]
    fn cert_parse_and_validate_pair_roundtrip_with_wildcard_san() {
        let domains = vec!["example.com".to_string(), "*.example.com".to_string()];
        let kp = KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256).unwrap();
        let params = CertificateParams::new(domains).unwrap();
        let cert = params.self_signed(&kp).unwrap();
        let cert_pem = cert.pem();
        let key_pem = kp.serialize_pem();

        let info_raw = cert_validate_pair_json(&cert_pem, &key_pem).expect("valid pair");
        let info: CertInfo = serde_json::from_str(&info_raw).unwrap();
        assert_eq!(info.chain_length, 1);
        assert!(info.domains.contains(&"example.com".to_string()));
        assert!(info.domains.contains(&"*.example.com".to_string()));
        assert_eq!(info.key_algorithm, "ECDSA P-256");
        assert!(info.fingerprint_sha256.contains(':'));
        assert!(info.not_after.ends_with('Z'));

        assert!(cert_validate_pair_json(&cert_pem, "not a private key").is_err());
        assert!(cert_parse_pem_json("not a cert").is_err());
    }
}
