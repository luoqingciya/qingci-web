use super::material::insert_upload;
use super::*;
fn read_tls(mut input: impl std::io::Read, separate: bool) -> Result<(String, String), ApiError> {
    use std::io::Read;
    const LIMIT: u64 = 1024 * 1024;
    let mut data = vec![];
    input
        .by_ref()
        .take(LIMIT + 1)
        .read_to_end(&mut data)
        .map_err(|_| bad("读取证书失败"))?;
    if data.len() > LIMIT as usize {
        return Err(bad("证书输入超过 1 MiB"));
    }
    if separate {
        let text = std::str::from_utf8(&data).map_err(|_| bad("证书不是 PEM 文本"))?;
        let (chain, key) = text.split_once('\0').ok_or_else(|| bad("缺少证书或私钥"))?;
        return Ok((chain.trim().into(), key.trim().into()));
    }
    let mut zip =
        zip::ZipArchive::new(std::io::Cursor::new(data)).map_err(|_| bad("证书 ZIP 格式错误"))?;
    let mut member = |name: &str| -> Result<String, ApiError> {
        let f = zip
            .by_name(name)
            .map_err(|_| bad("ZIP 根目录缺少 fullchain.pem 或 privkey.pem"))?;
        let mut data = String::new();
        f.take(LIMIT + 1)
            .read_to_string(&mut data)
            .map_err(|_| bad("证书 ZIP 文件不可读"))?;
        if data.len() > LIMIT as usize {
            return Err(bad("证书超过 1 MiB"));
        }
        Ok(data.trim().into())
    };
    Ok((member("fullchain.pem")?, member("privkey.pem")?))
}
fn trusted_leaf(host: &str, chain: &str) -> Result<Vec<u8>, ApiError> {
    use openssl::{
        stack::Stack,
        x509::{
            store::X509StoreBuilder,
            verify::{X509CheckFlags, X509VerifyParam},
            X509PurposeId, X509StoreContext,
        },
    };
    let invalid = |_| bad("无法校验证书链，请检查域名和签发机构");
    let certs = X509::stack_from_pem(chain.as_bytes()).map_err(invalid)?;
    let (leaf, others) = certs.split_first().ok_or_else(|| bad("证书为空"))?;
    if !leaf
        .subject_alt_names()
        .is_some_and(|san| san.iter().any(|n| n.dnsname().is_some()))
    {
        return Err(bad("证书缺少 DNS SAN"));
    }
    let mut intermediates = Stack::new().map_err(invalid)?;
    for cert in others {
        intermediates.push(cert.clone()).map_err(invalid)?
    }
    let mut params = X509VerifyParam::new().map_err(invalid)?;
    params
        .set_hostflags(X509CheckFlags::NO_PARTIAL_WILDCARDS | X509CheckFlags::NEVER_CHECK_SUBJECT);
    params.set_host(host).map_err(invalid)?;
    params
        .set_purpose(X509PurposeId::SSL_SERVER)
        .map_err(invalid)?;
    let mut trust = X509StoreBuilder::new().map_err(invalid)?;
    trust.set_default_paths().map_err(invalid)?;
    trust.set_param(&params).map_err(invalid)?;
    let mut ctx = X509StoreContext::new().map_err(invalid)?;
    if !ctx
        .init(&trust.build(), leaf, &intermediates, |c| c.verify_cert())
        .map_err(invalid)?
    {
        return Err(bad("证书不可信、域名不匹配或已过期"));
    }
    leaf.to_der().map_err(invalid)
}
async fn probe(host: &str, expected: Vec<u8>) -> Result<(), ApiError> {
    // Use the same trust anchors as the container's openssl and curl, including
    // private roots installed with update-ca-certificates.
    let mut builder = reqwest::Client::builder();
    if let Ok(pem) = tokio::fs::read("/etc/ssl/certs/ca-certificates.crt").await {
        for cert in
            reqwest::Certificate::from_pem_bundle(&pem).map_err(|_| fail("系统 CA 列表无效"))?
        {
            builder = builder.add_root_certificate(cert);
        }
    }
    let client = builder
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .tls_info(true)
        .timeout(Duration::from_secs(2))
        .resolve(host, "127.0.0.1:443".parse().unwrap())
        .build()
        .map_err(|_| fail("无法创建证书检查客户端"))?;
    for _ in 0..10 {
        tokio::time::sleep(Duration::from_millis(300)).await;
        if let Ok(r) = client.get(format!("https://{host}/setup")).send().await {
            if r.status().as_u16() == 200
                && r.extensions()
                    .get::<reqwest::tls::TlsInfo>()
                    .and_then(|t| t.peer_certificate())
                    == Some(expected.as_slice())
            {
                return Ok(());
            }
        }
    }
    Err(fail("后台证书或 HTTPS 初始化页面验证失败"))
}
/// CLI bootstrap: a ZIP or a NUL-separated pair of PEM files from stdin.
pub async fn bootstrap_tls(s: &AppState, separate: bool) -> Result<(), ApiError> {
    let host = format!("admin.{}", s.config.site_domain.to_ascii_lowercase());
    let origin = reqwest::Url::parse(&env("RP_ORIGIN")).map_err(|_| bad("请配置 RP_ORIGIN"))?;
    if origin.scheme() != "https"
        || origin.host_str() != Some(&host)
        || host.len() > 120
        || !crate::edge::valid_domain(&host)
    {
        return Err(bad(
            "首次导入仅支持站点的 admin 子域，请核对 RP_ORIGIN 与 SITE_DOMAIN",
        ));
    }
    let (chain, key) = tokio::task::spawn_blocking(move || read_tls(std::io::stdin(), separate))
        .await
        .map_err(|_| fail("无法读取输入"))??;
    pair(&chain, &key)?;
    let der = trusted_leaf(&host, &chain)?;
    let _guard = crate::edge::LOCK.lock().await;
    let dir = s.config.cert_dir.join(&host);
    let mut tx = s.db.begin().await?;
    if sqlx::query_scalar::<_, i64>(
        "SELECT id FROM ssl_certificates WHERE deploy_subdir=? LIMIT 1 FOR UPDATE",
    )
    .bind(&host)
    .fetch_optional(&mut *tx)
    .await?
    .is_some()
    {
        return Err(ApiError::conflict("已有后台证书记录，请在后台管理"));
    }
    let id = insert_upload(
        &mut tx,
        &json!({"name":host,"deploy_subdir":host,"fullchain_pem":chain,"privkey_pem":key}),
    )
    .await?;
    sqlx::query("UPDATE ssl_certificates SET last_deployed_at=UTC_TIMESTAMP() WHERE id=?")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tokio::fs::create_dir_all(&s.config.cert_dir)
        .await
        .map_err(|_| fail("无法创建证书根目录"))?;
    tokio::fs::DirBuilder::new()
        .mode(0o700)
        .create(&dir)
        .await
        .map_err(|_| ApiError::conflict("证书目录已存在或不可写"))?;
    let files = vec![
        (
            dir.join("fullchain.pem"),
            format!("{chain}\n").into_bytes(),
            0o644,
        ),
        (
            dir.join("privkey.pem"),
            format!("{key}\n").into_bytes(),
            0o600,
        ),
    ];
    let applied = crate::edge::apply_checked(s, tx, files, true, probe(&host, der)).await;
    if applied.is_err() {
        let _ = tokio::fs::remove_dir(&dir).await;
    }
    applied.map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bootstrap_pair_and_zip_are_bounded() {
        use std::io::{Cursor, Write};
        let expected = ("chain".into(), "key".into());
        assert_eq!(read_tls(&b"chain\n\0key\n"[..], true).unwrap(), expected);
        assert!(read_tls(&b"chain"[..], true).is_err());
        assert!(read_tls(&vec![0; 1024 * 1024 + 1][..], true).is_err());
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, content) in [("fullchain.pem", "chain"), ("privkey.pem", "key")] {
            zip.start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(content.as_bytes()).unwrap();
        }
        let data = zip.finish().unwrap().into_inner();
        assert_eq!(read_tls(&data[..], false).unwrap(), expected);
    }
}
