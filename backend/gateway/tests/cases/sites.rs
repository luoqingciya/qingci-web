use super::{multipart_body, req_json, req_raw};
use axum::{
    body::Body,
    http::{header, Method, Request, StatusCode},
};
use http_body_util::BodyExt;
use qingci_gateway::config::GatewayConfig;
use serde_json::{json, Value};
use std::io::{Cursor, Write};
use std::os::unix::fs::PermissionsExt;
use tower::ServiceExt;
use zip::write::SimpleFileOptions;

fn make_zip(entries: &[(&str, &str)]) -> Vec<u8> {
    let mut buf = Cursor::new(Vec::new());
    {
        let mut writer = zip::ZipWriter::new(&mut buf);
        let opts =
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        for (name, content) in entries {
            writer.start_file(*name, opts).expect("start zip file");
            writer.write_all(content.as_bytes()).expect("write zip");
        }
        writer.finish().expect("finish zip");
    }
    buf.into_inner()
}

pub(super) async fn verify(app: &axum::Router, cookie: &str, cfg: &GatewayConfig) {
    let (st, val) = req_json(
        app,
        Method::POST,
        "/api/v1/platform/sites",
        Some(cookie),
        Some(json!({ "name": "Demo Docs", "slug": "demo-docs", "spa_fallback": true })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "{val}");
    let site_id = val["data"]["id"].as_i64().unwrap();

    // Zip-Slip must be rejected
    let evil_zip = make_zip(&[("../evil.txt", "pwn")]);
    let b = "----qc-evil";
    let body = multipart_body(b, &[("file", Some("evil.zip"), &evil_zip)]);
    let (st, _, _) = req_raw(
        app,
        Method::POST,
        &format!("/api/v1/platform/sites/{site_id}/deploy"),
        Some(cookie),
        Some(&format!("multipart/form-data; boundary={b}")),
        Body::from(body),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);

    // Valid dist/ ZIP deploys with strip_root=true
    let good_zip = make_zip(&[
        ("dist/index.html", "<h1>Hello Static</h1>"),
        ("dist/assets/app.js", "console.log('ok')"),
    ]);
    let b2 = "----qc-good";
    let body2 = multipart_body(
        b2,
        &[
            ("file", Some("site.zip"), &good_zip),
            ("strip_root", None, b"true"),
        ],
    );
    let (st, _, bytes) = req_raw(
        app,
        Method::POST,
        &format!("/api/v1/platform/sites/{site_id}/deploy"),
        Some(cookie),
        Some(&format!("multipart/form-data; boundary={b2}")),
        Body::from(body2),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{}", String::from_utf8_lossy(&bytes));

    let (st, _, html) = req_raw(app, Method::GET, "/s/demo-docs/", None, None, Body::empty()).await;
    assert_eq!(st, StatusCode::OK);
    assert!(String::from_utf8_lossy(&html).contains("Hello Static"));

    // SPA fallback on unknown nested route
    let (st, _, html) = req_raw(
        app,
        Method::GET,
        "/s/demo-docs/guide/intro",
        None,
        None,
        Body::empty(),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert!(String::from_utf8_lossy(&html).contains("Hello Static"));

    // Merge retains untouched assets. Repeated replacements only keep five snapshots.
    let releases = format!("/api/v1/platform/sites/{site_id}/releases");
    for i in 1..=7 {
        let text = format!("release {i}");
        let archive = make_zip(&[("index.html", text.as_str())]);
        let mode = if i == 1 { "merge" } else { "replace" };
        let body = multipart_body(
            b2,
            &[
                ("file", Some("bundle.zip"), &archive),
                ("mode", None, mode.as_bytes()),
            ],
        );
        let (status, _, result) = req_raw(
            app,
            Method::POST,
            &format!("/api/v1/platform/sites/{site_id}/deploy"),
            Some(cookie),
            Some(&format!("multipart/form-data; boundary={b2}")),
            Body::from(body),
        )
        .await;
        assert_eq!(
            status,
            StatusCode::OK,
            "{}",
            String::from_utf8_lossy(&result)
        );
        let val: Value = serde_json::from_slice(&result).unwrap();
        assert_eq!(
            val["data"]["site"]["file_count"],
            if i == 1 { 2 } else { 1 }
        );
    }
    let (status, versions) = req_json(app, Method::GET, &releases, Some(cookie), None).await;
    assert_eq!(status, StatusCode::OK);
    let versions = versions["data"]["items"].as_array().unwrap();
    assert_eq!(versions.len(), 5);
    let restore = format!("{releases}/{}/restore", versions[0]["version"]);
    let (status, _) = req_json(app, Method::POST, &restore, None, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _) = req_json(app, Method::POST, &restore, Some(cookie), None).await;
    assert_eq!(status, StatusCode::OK);
    let (_, _, html) = req_raw(app, Method::GET, "/s/demo-docs/", None, None, Body::empty()).await;
    assert_eq!(html, b"release 6");
    let (_, versions) = req_json(app, Method::GET, &releases, Some(cookie), None).await;
    let undo = format!(
        "{releases}/{}/restore",
        versions["data"]["items"][0]["version"]
    );
    let (status, _) = req_json(app, Method::POST, &undo, Some(cookie), None).await;
    assert_eq!(status, StatusCode::OK);
    let (_, _, html) = req_raw(app, Method::GET, "/s/demo-docs/", None, None, Body::empty()).await;
    assert_eq!(html, b"release 7");

    // A tar.gz with a dist/ prefix is served from the extracted root.
    let mut tar = tar::Builder::new(flate2::write::GzEncoder::new(
        Vec::new(),
        flate2::Compression::fast(),
    ));
    let mut file = tar::Header::new_gnu();
    file.set_size(5);
    file.set_mode(0o644);
    file.set_cksum();
    tar.append_data(&mut file, "dist/index.html", &b"hello"[..])
        .unwrap();
    let tgz = tar.into_inner().unwrap().finish().unwrap();
    let body = multipart_body(b2, &[("file", Some("dist.tar.gz"), &tgz)]);
    let (status, _, result) = req_raw(
        app,
        Method::POST,
        &format!("/api/v1/platform/sites/{site_id}/deploy"),
        Some(cookie),
        Some(&format!("multipart/form-data; boundary={b2}")),
        Body::from(body),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&result)
    );
    let site = cfg.sites_dir.join("demo-docs");
    assert_eq!(std::fs::read(site.join("index.html")).unwrap(), b"hello");

    // The path may follow the file. The public response should arrive in multiple frames.
    let payload = vec![0x42; 256 * 1024];
    let body = multipart_body(
        b2,
        &[
            ("file", Some("large.bin"), &payload),
            ("path", None, b"assets"),
        ],
    );
    let (status, _, result) = req_raw(
        app,
        Method::POST,
        &format!("/api/v1/platform/sites/{site_id}/files"),
        Some(cookie),
        Some(&format!("multipart/form-data; boundary={b2}")),
        Body::from(body),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&result)
    );
    let meta = std::fs::metadata(site.join("assets/large.bin")).unwrap();
    assert_ne!(meta.permissions().mode() & 0o004, 0);
    let request = Request::get("/s/demo-docs/assets/large.bin")
        .body(Body::empty())
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.headers()[header::CONTENT_LENGTH],
        payload.len().to_string()
    );
    assert_eq!(
        response.headers()[header::CONTENT_TYPE],
        "application/octet-stream"
    );
    assert_eq!(
        response.headers()[header::CACHE_CONTROL],
        "public, max-age=31536000, immutable"
    );
    let mut body = response.into_body();
    let first = body.frame().await.unwrap().unwrap().into_data().unwrap();
    assert!(first.len() < payload.len());
    assert_eq!(first, &payload[..first.len()]);
    assert_eq!(
        body.collect().await.unwrap().to_bytes(),
        &payload[first.len()..]
    );

    let path = format!("/api/v1/platform/sites/{site_id}");
    let auth = Some(cookie);
    let map = cfg.cert_dir.join(".static-sites.tsv");
    let patch = json!({"domain":" Docs.Example.Test ","autoindex":true,"require_auth":true});
    let (status, body) = req_json(app, Method::PUT, &path, auth, Some(patch)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["domain"], "docs.example.test");
    let expected = "demo-docs|docs.example.test|1|1|1|index.html|1\n";
    assert_eq!(std::fs::read_to_string(&map).unwrap(), expected);

    // An invalid patch leaves the previous config and mapping intact.
    let patch = json!({"clear_domain":true,"mount_mode":"domain"});
    let (status, _) = req_json(app, Method::PUT, &path, auth, Some(patch)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(std::fs::read_to_string(&map).unwrap(), expected);

    let asset = "/s/demo-docs/assets/large.bin";
    let (status, _, _) = req_raw(app, Method::GET, asset, None, None, Body::empty()).await;
    assert_eq!(status, StatusCode::FOUND);
    let (status, headers, _) = req_raw(app, Method::GET, asset, auth, None, Body::empty()).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers[header::CACHE_CONTROL], "private, no-store");

    let files = format!("{path}/files");
    let (status, body) = req_json(app, Method::GET, &files, auth, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["data"]["entries"][0]["name"], "assets");
    assert_eq!(body["data"]["entries"][1]["name"], "index.html");
    let delete = format!("{files}?path=assets");
    let (status, body) = req_json(app, Method::DELETE, &delete, auth, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body["data"],
        json!({"deleted":"assets","file_count":1,"total_bytes":5})
    );
    assert!(!site.join("assets").exists());
    let (status, body) = req_json(app, Method::DELETE, &delete, auth, None).await;
    assert_eq!(status, StatusCode::OK, "repeat delete {body}");

    // Deletion must not leak the old tree to a new site that reuses the slug.
    let (status, _) = req_json(app, Method::DELETE, &path, auth, None).await;
    assert_eq!(status, StatusCode::OK);
    assert!(!site.exists());
    assert!(!cfg
        .sites_dir
        .join(".releases")
        .join(site_id.to_string())
        .exists());
    assert_eq!(std::fs::read_to_string(map).unwrap(), "");
}
