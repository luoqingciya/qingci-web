mod acme;
mod backup;
mod dns_providers;
mod exporter;
mod grading;
mod image_ops;
mod importers;
mod ip2region;
mod stats;
mod svg;
mod sysinfo_ops;
mod text;

use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;

#[pyfunction]
fn collect_server_status_json() -> PyResult<String> {
    sysinfo_ops::collect_server_status_json().map_err(PyValueError::new_err)
}

#[pyfunction]
fn collect_server_history_json(limit: usize) -> PyResult<String> {
    sysinfo_ops::collect_server_history_json(limit).map_err(PyValueError::new_err)
}

#[pyfunction]
fn start_server_history_sampler() -> PyResult<bool> {
    Ok(sysinfo_ops::start_history_sampler())
}

#[pyfunction]
fn dns_verify_account_json(provider: &str, credentials_json: &str) -> PyResult<String> {
    dns_providers::dns_verify_account_json(provider, credentials_json)
        .map_err(PyValueError::new_err)
}

#[pyfunction]
fn acme_generate_account_key_pem() -> PyResult<String> {
    acme::acme_generate_account_key_pem().map_err(PyValueError::new_err)
}

#[pyfunction]
fn cert_parse_pem_json(cert_pem: &str) -> PyResult<String> {
    acme::cert_parse_pem_json(cert_pem).map_err(PyValueError::new_err)
}

#[pyfunction]
fn cert_validate_pair_json(cert_pem: &str, key_pem: &str) -> PyResult<String> {
    acme::cert_validate_pair_json(cert_pem, key_pem).map_err(PyValueError::new_err)
}

#[pyfunction]
fn acme_issue_certificate_json(request_json: &str) -> PyResult<String> {
    acme::acme_issue_certificate_json(request_json).map_err(PyValueError::new_err)
}

#[pymodule]
fn qingci_accel(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add("__version__", env!("CARGO_PKG_VERSION"))?;
    // Image & SVG
    m.add_function(wrap_pyfunction!(image_ops::process_static_image, m)?)?;
    m.add_function(wrap_pyfunction!(svg::sanitize_svg, m)?)?;
    // Text helpers
    m.add_function(wrap_pyfunction!(text::derive_summary, m)?)?;
    m.add_function(wrap_pyfunction!(text::highlight_html, m)?)?;
    m.add_function(wrap_pyfunction!(text::extract_snippet, m)?)?;
    // ip2region offline XDB lookup
    m.add_function(wrap_pyfunction!(ip2region::ip2region_resolve_buffer, m)?)?;
    m.add_function(wrap_pyfunction!(ip2region::ip2region_resolve_file, m)?)?;
    m.add_function(wrap_pyfunction!(ip2region::ip2region_clear_cache, m)?)?;
    // Exam grading
    m.add_function(wrap_pyfunction!(grading::normalize_judge_answer, m)?)?;
    m.add_function(wrap_pyfunction!(grading::judge_answer, m)?)?;
    // Exam statistics & CSV/Excel formula guard
    m.add_function(wrap_pyfunction!(stats::neutralize_formula, m)?)?;
    m.add_function(wrap_pyfunction!(stats::compute_score_summary, m)?)?;
    m.add_function(wrap_pyfunction!(stats::stats_mean, m)?)?;
    m.add_function(wrap_pyfunction!(stats::stats_median, m)?)?;
    m.add_function(wrap_pyfunction!(stats::stats_population_std, m)?)?;
    m.add_function(wrap_pyfunction!(stats::stats_rate, m)?)?;
    m.add_function(wrap_pyfunction!(stats::stats_resolve_pass_score, m)?)?;
    m.add_function(wrap_pyfunction!(stats::stats_score_distribution_json, m)?)?;
    m.add_function(wrap_pyfunction!(stats::stats_discrimination_group_size, m)?)?;
    m.add_function(wrap_pyfunction!(stats::build_exam_statistics_json, m)?)?;
    m.add_function(wrap_pyfunction!(stats::knowledge_mastery_json, m)?)?;
    m.add_function(wrap_pyfunction!(stats::rank_submissions_json, m)?)?;
    m.add_function(wrap_pyfunction!(stats::build_student_report_json, m)?)?;
    // Exam importers (JSON / CSV / XLSX)
    m.add_function(wrap_pyfunction!(importers::parse_questions_from_json, m)?)?;
    m.add_function(wrap_pyfunction!(importers::parse_questions_from_xlsx, m)?)?;
    m.add_function(wrap_pyfunction!(importers::parse_participants_from_csv, m)?)?;
    m.add_function(wrap_pyfunction!(
        importers::parse_participants_from_xlsx,
        m
    )?)?;
    // Exam exporters & simple template XLSX
    m.add_function(wrap_pyfunction!(exporter::export_exam_csv, m)?)?;
    m.add_function(wrap_pyfunction!(exporter::export_exam_xlsx, m)?)?;
    m.add_function(wrap_pyfunction!(exporter::export_simple_xlsx, m)?)?;
    // WebDAV PROPFIND XML & backup archive engine
    m.add_function(wrap_pyfunction!(backup::parse_propfind_xml, m)?)?;
    m.add_function(wrap_pyfunction!(backup::backup_safe_rel_path, m)?)?;
    m.add_function(wrap_pyfunction!(backup::backup_scan_uploads_dir, m)?)?;
    m.add_function(wrap_pyfunction!(backup::backup_create_archive, m)?)?;
    m.add_function(wrap_pyfunction!(backup::backup_read_manifest, m)?)?;
    m.add_function(wrap_pyfunction!(backup::backup_stage_tables, m)?)?;
    m.add_function(wrap_pyfunction!(backup::backup_stage_uploads, m)?)?;
    m.add_function(wrap_pyfunction!(backup::backup_apply_uploads, m)?)?;
    // Server telemetry (sysinfo)
    m.add_function(wrap_pyfunction!(collect_server_status_json, m)?)?;
    m.add_function(wrap_pyfunction!(collect_server_history_json, m)?)?;
    m.add_function(wrap_pyfunction!(start_server_history_sampler, m)?)?;
    // DNS-01 providers & ACME v2 / X.509 certificate engine
    m.add_function(wrap_pyfunction!(dns_verify_account_json, m)?)?;
    m.add_function(wrap_pyfunction!(acme_generate_account_key_pem, m)?)?;
    m.add_function(wrap_pyfunction!(cert_parse_pem_json, m)?)?;
    m.add_function(wrap_pyfunction!(cert_validate_pair_json, m)?)?;
    m.add_function(wrap_pyfunction!(acme_issue_certificate_json, m)?)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use image::{ImageFormat, RgbImage};
    use serde_json::Value;

    use super::backup::{
        apply_uploads_core, create_archive_core, parse_propfind_xml_core, read_manifest_core,
        safe_rel_path_core, scan_uploads_dir_core, stage_uploads_core,
    };
    use super::exporter::{export_exam_csv_core, export_exam_xlsx_core, export_simple_xlsx_core};
    use super::grading::{judge_answer_core, normalize_judge_answer_core};
    use super::image_ops::process_static_image_core;
    use super::importers::{
        parse_participants_from_csv_core, parse_participants_from_xlsx_core,
        parse_questions_from_json_core, parse_questions_from_xlsx_core,
    };
    use super::ip2region::{extract_province, resolve_region_buffer, search_xdb_buffer};
    use super::stats::{
        build_exam_statistics_core, build_student_report_core, compute_score_summary_core,
        knowledge_mastery_core, neutralize_formula_core, rank_submissions_core,
    };
    use super::svg::sanitize_svg_core;
    use super::text::{derive_summary_core, extract_snippet_core, highlight_html_core};

    /// Build a minimal valid IPv4 XDB buffer with two segments in `114.114.*.*`.
    fn build_synthetic_xdb() -> Vec<u8> {
        const HEADER: usize = 256;
        const VEC_LEN: usize = 256 * 256 * 8;
        let data_offset = HEADER + VEC_LEN;
        let region_js = "中国|江苏省|南京市|0|CN".as_bytes();
        let region_lan = "0|内网IP|内网IP|0|0".as_bytes();

        let seg1_data_ptr = data_offset;
        let seg2_data_ptr = seg1_data_ptr + region_js.len();
        let index_offset = seg2_data_ptr + region_lan.len();

        let mut buf = vec![0u8; index_offset + 28];
        buf[seg1_data_ptr..seg1_data_ptr + region_js.len()].copy_from_slice(region_js);
        buf[seg2_data_ptr..seg2_data_ptr + region_lan.len()].copy_from_slice(region_lan);

        // Segment 1: 114.114.0.0 - 114.114.120.255 -> 江苏省
        let s1_start = u32::from_be_bytes([114, 114, 0, 0]);
        let s1_end = u32::from_be_bytes([114, 114, 120, 255]);
        buf[index_offset..index_offset + 4].copy_from_slice(&s1_start.to_le_bytes());
        buf[index_offset + 4..index_offset + 8].copy_from_slice(&s1_end.to_le_bytes());
        buf[index_offset + 8..index_offset + 10]
            .copy_from_slice(&(region_js.len() as u16).to_le_bytes());
        buf[index_offset + 10..index_offset + 14]
            .copy_from_slice(&(seg1_data_ptr as u32).to_le_bytes());

        // Segment 2: 114.114.200.0 - 114.114.200.255 -> 内网IP
        let s2_off = index_offset + 14;
        let s2_start = u32::from_be_bytes([114, 114, 200, 0]);
        let s2_end = u32::from_be_bytes([114, 114, 200, 255]);
        buf[s2_off..s2_off + 4].copy_from_slice(&s2_start.to_le_bytes());
        buf[s2_off + 4..s2_off + 8].copy_from_slice(&s2_end.to_le_bytes());
        buf[s2_off + 8..s2_off + 10].copy_from_slice(&(region_lan.len() as u16).to_le_bytes());
        buf[s2_off + 10..s2_off + 14].copy_from_slice(&(seg2_data_ptr as u32).to_le_bytes());

        // Vector index entry for (114, 114)
        let vec_off = HEADER + (114 * 256 + 114) * 8;
        buf[vec_off..vec_off + 4].copy_from_slice(&(index_offset as u32).to_le_bytes());
        buf[vec_off + 4..vec_off + 8].copy_from_slice(&((index_offset + 14) as u32).to_le_bytes());
        buf
    }

    #[test]
    fn test_svg_sanitizer_strips_scripts_and_is_idempotent() {
        let dirty = br#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" onload="alert(1)"><script>alert(2)</script><rect width="10" height="10" style="background:url(https://evil.example)"/><a xlink:href="javascript:alert(3)"><text>ok</text></a></svg>"#;
        let first = sanitize_svg_core(dirty).expect("sanitize succeeds");
        let text = std::str::from_utf8(&first).expect("utf8");
        assert!(!text.contains("<script"));
        assert!(!text.contains("onload"));
        assert!(!text.contains("javascript:"));
        assert!(!text.contains("url("));
        assert!(text.contains("<rect"));
        assert!(text.contains("<text>ok</text>"));
        let second = sanitize_svg_core(&first).expect("idempotent pass");
        assert_eq!(first, second);
    }

    #[test]
    fn test_svg_rejects_doctype() {
        let xxe = br#"<!DOCTYPE svg [<!ENTITY xxe SYSTEM "file:///etc/passwd">]><svg xmlns="http://www.w3.org/2000/svg"><text>&xxe;</text></svg>"#;
        assert!(sanitize_svg_core(xxe).is_err());
    }

    #[test]
    fn test_image_resize_webp_and_thumb() {
        let img = RgbImage::from_pixel(400, 200, image::Rgb([120, 180, 220]));
        let mut png = Vec::new();
        img.write_to(&mut Cursor::new(&mut png), ImageFormat::Png)
            .expect("png encode");

        let (webp_bytes, thumb_bytes, used_q) =
            process_static_image_core(&png, 200, &[80], None, Some(100), 64_000_000)
                .expect("process ok");
        assert_eq!(used_q, 80);
        assert!(webp_bytes.starts_with(b"RIFF"));
        assert!(thumb_bytes.expect("thumb present").starts_with(b"RIFF"));
    }

    #[test]
    fn test_image_rejects_decompression_bomb() {
        let img = RgbImage::from_pixel(10, 10, image::Rgb([1, 2, 3]));
        let mut png = Vec::new();
        img.write_to(&mut Cursor::new(&mut png), ImageFormat::Png)
            .expect("png encode");
        let err = process_static_image_core(&png, 10, &[80], None, None, 10)
            .expect_err("must reject bomb");
        assert!(err.starts_with("DECOMPRESSION_BOMB:"));
    }

    #[test]
    fn test_text_helpers() {
        let md = "# 标题\n\n![img](a.png)[链接文本](https://x.com) ```rs\ncode\n``` **加粗** <span>标签</span>";
        assert_eq!(derive_summary_core(md, 160), "标题 链接文本 加粗 标签");
        assert_eq!(
            highlight_html_core("<a Python & python>", "python"),
            "&lt;a <em>Python</em> &amp; <em>python</em>&gt;"
        );
        assert_eq!(
            extract_snippet_core("alpha   beta\nPython   gamma", "python", 16),
            "beta Python gamm"
        );
    }

    #[test]
    fn test_ip2region_lookup_and_province_extraction() {
        let xdb = build_synthetic_xdb();
        assert_eq!(
            search_xdb_buffer(&xdb, "114.114.114.114").as_deref(),
            Some("中国|江苏省|南京市|0|CN")
        );
        assert_eq!(
            resolve_region_buffer(&xdb, "114.114.0.0").as_deref(),
            Some("江苏省")
        );
        assert_eq!(
            resolve_region_buffer(&xdb, "114.114.120.255").as_deref(),
            Some("江苏省")
        );
        assert_eq!(resolve_region_buffer(&xdb, "114.114.150.1"), None);
        assert_eq!(resolve_region_buffer(&xdb, "114.114.200.5"), None);
        assert_eq!(resolve_region_buffer(&xdb, "2001:db8::1"), None);
        assert_eq!(resolve_region_buffer(&xdb, "not-an-ip"), None);
        assert_eq!(
            extract_province("中国|0|深圳市|0|CN").as_deref(),
            Some("深圳市")
        );
        assert_eq!(extract_province("0|内网IP|内网IP|0|0"), None);
    }

    #[test]
    fn test_grading_rules() {
        assert_eq!(
            judge_answer_core(1, Some("A"), Some("5"), Some("a. pip")),
            (true, Some(true), "5".to_string(), false)
        );
        assert_eq!(
            judge_answer_core(2, Some("A,B"), Some("10"), Some("B、A;A")),
            (true, Some(true), "10".to_string(), false)
        );
        assert_eq!(normalize_judge_answer_core("  √ "), "对");
        assert_eq!(normalize_judge_answer_core("FALSE"), "错");
        assert_eq!(normalize_judge_answer_core("maybe"), "maybe");
        assert_eq!(
            judge_answer_core(4, Some("hello world"), Some("5"), Some("Hello   world")),
            (true, Some(true), "5".to_string(), false)
        );
        assert_eq!(
            judge_answer_core(4, Some("def"), Some("5"), Some("fn")),
            (false, None, "0".to_string(), true)
        );
        assert_eq!(
            judge_answer_core(6, Some("ref"), Some("10"), Some("answer")),
            (false, None, "0".to_string(), true)
        );
        assert_eq!(
            judge_answer_core(6, Some("ref"), Some("10"), Some("   ")),
            (true, Some(false), "0".to_string(), false)
        );
        assert_eq!(
            judge_answer_core(1, Some("A"), Some("bad"), Some("A")),
            (true, Some(true), "0".to_string(), false)
        );
    }

    #[test]
    fn test_stats_and_formula_neutralize() {
        assert_eq!(neutralize_formula_core("=CMD()"), "'=CMD()");
        assert_eq!(neutralize_formula_core(" =1+1"), "' =1+1");
        assert_eq!(neutralize_formula_core("\tfoo"), "'\tfoo");
        assert_eq!(neutralize_formula_core("normal"), "normal");

        let (passed, avg, median, std, hi, lo, buckets) = compute_score_summary_core(
            &[
                "55".into(),
                "65".into(),
                "75".into(),
                "85".into(),
                "95".into(),
            ],
            "100",
            "60",
        )
        .expect("stats ok");
        assert_eq!(passed, 4);
        assert_eq!(avg.as_deref(), Some("75.00"));
        assert_eq!(median.as_deref(), Some("75.00"));
        assert_eq!(std.as_deref(), Some("14.14"));
        assert_eq!(hi.as_deref(), Some("95.00"));
        assert_eq!(lo.as_deref(), Some("55.00"));
        assert_eq!(buckets, vec![1, 1, 1, 1, 1]);

        let questions = r#"[
            {"id":1,"order_no":1,"type":1,"score":"10","knowledge_tags":["Python","基础"]},
            {"id":2,"order_no":2,"type":1,"score":"10","knowledge_tags":["网络"]}
        ]"#;
        let submissions = r#"[
            {"submission_id":1,"participant_id":1,"student_no":"A","name":"A","status":2,"total_score":"20","submitted_at":"2026-10-12T10:00:00Z","answers":[{"question_id":1,"score":"10","answered":true,"time_spent_sec":30},{"question_id":2,"score":"10","answered":true,"time_spent_sec":20}]},
            {"submission_id":2,"participant_id":2,"student_no":"B","name":"B","status":2,"total_score":"10","submitted_at":null,"answers":[{"question_id":1,"score":"10","answered":true,"time_spent_sec":15},{"question_id":2,"score":"0","answered":true,"time_spent_sec":10}]},
            {"submission_id":3,"participant_id":3,"student_no":"C","name":"C","status":2,"total_score":"10","submitted_at":null,"answers":[{"question_id":1,"score":"10","answered":true},{"question_id":2,"score":"0","answered":false}]},
            {"submission_id":4,"participant_id":4,"student_no":"D","name":"D","status":1,"total_score":"0","submitted_at":null,"answers":[]}
        ]"#;

        let exam_val: Value = serde_json::from_str(
            &build_exam_statistics_core(questions, submissions, 5, None).expect("exam stats"),
        )
        .expect("json");
        assert_eq!(exam_val["summary"]["participation_rate"], 80.0);
        assert_eq!(exam_val["summary"]["pending_review_count"], 1);
        assert_eq!(exam_val["summary"]["pass_score"], 12.0);
        assert_eq!(exam_val["questions"][1]["discrimination"], 50.0);

        let mastery_val: Value =
            serde_json::from_str(&knowledge_mastery_core(questions, submissions).expect("mastery"))
                .expect("json");
        assert_eq!(mastery_val[0]["tag"], "网络");
        assert_eq!(mastery_val[0]["mastery"], 25.0);

        let ranks_val: Value =
            serde_json::from_str(&rank_submissions_core(submissions).expect("ranks"))
                .expect("json");
        assert_eq!(ranks_val["2"]["rank"], 2);
        assert_eq!(ranks_val["3"]["rank"], 2);
        assert_eq!(ranks_val["2"]["percentile"], 25.0);
        assert_eq!(ranks_val["4"]["rank"], 4);

        let report_val: Value = serde_json::from_str(
            &build_student_report_core(questions, submissions, 2).expect("report"),
        )
        .expect("json");
        assert_eq!(report_val["rank"], 2);
        assert_eq!(report_val["time_spent_sec"], 25);
        assert!(report_val["distribution"]
            .as_array()
            .expect("array")
            .iter()
            .any(|item| item["mine"] == true));
        assert_eq!(
            build_student_report_core(questions, submissions, 999).expect("missing"),
            "{}"
        );
    }

    #[test]
    fn test_importers_and_exporters_roundtrip() {
        let json_q = r#"{"questions":[{"type":"单选","stem":"1+1=?","options":[{"key":"A","text":"2"}],"answer":"A","knowledge_tags":"math、basic","score":5}]}"#.as_bytes();
        let parsed_q: Value =
            serde_json::from_str(&parse_questions_from_json_core(json_q, 100).expect("json q"))
                .expect("val");
        assert_eq!(parsed_q[0]["type"], 1);
        assert_eq!(
            parsed_q[0]["knowledge_tags"],
            serde_json::json!(["math", "basic"])
        );
        assert!(parse_questions_from_json_core(json_q, 0).is_err());

        // GBK CSV participant import
        let (gbk_bytes, _, _) = encoding_rs::GBK.encode("姓名,学号\n张三,20260001\n");
        let parsed_p: Value = serde_json::from_str(
            &parse_participants_from_csv_core(&gbk_bytes, 100).expect("gbk csv"),
        )
        .expect("val");
        assert_eq!(parsed_p[0]["name"], "张三");
        assert_eq!(parsed_p[0]["student_no"], "20260001");

        // Export simple template XLSX and parse back with calamine
        let q_xlsx = export_simple_xlsx_core(
            "questions",
            r#"[["type","stem","option_a","option_b","answer","score"],["单选","Q1","Yes","No","A",5]]"#,
        )
        .expect("q template");
        let reparsed_q: Value = serde_json::from_str(
            &parse_questions_from_xlsx_core(&q_xlsx, 64 * 1024 * 1024, 100).expect("reparse q"),
        )
        .expect("val");
        assert_eq!(reparsed_q[0]["stem"], "Q1");
        assert_eq!(reparsed_q[0]["options"][0]["key"], "A");

        let p_xlsx =
            export_simple_xlsx_core("participants", r#"[["姓名","学号"],["李四",20260002]]"#)
                .expect("p template");
        let reparsed_p: Value = serde_json::from_str(
            &parse_participants_from_xlsx_core(&p_xlsx, 64 * 1024 * 1024, 100).expect("reparse p"),
        )
        .expect("val");
        assert_eq!(reparsed_p[0]["student_no"], "20260002");

        // Exam CSV + XLSX export
        let payload = r#"{
            "exam":{"title":"期中测试"},
            "summary":{"participant_count":2,"submitted_count":1,"participation_rate":50.0,"avg_score":80.0,"pass_score":60.0,"pass_rate":100.0,"pending_review_count":0},
            "students":[{"student_no":"=CMD()","name":"张三","total_score":80.0,"max_score":100.0,"rank":1,"percentile":null,"tab_hidden_count":1,"snapshot_count":1,"snapshot_ids":[7],"submitted_at":"2026-10-12T10:00:00Z","ip":"1.2.3.4","browser":"Chrome","os":"Linux","window_blur_count":0,"anomaly_count":1,"fingerprint":"fp1"}],
            "questions":[{"order_no":1,"type_label":"单选","score":100.0,"avg_score":80.0,"correct_rate":80.0,"discrimination":null,"answered_count":1}],
            "knowledge":[{"tag":"Rust","question_count":1,"answered_count":1,"max_score":100.0,"earned":80.0,"mastery":80.0}]
        }"#;
        let csv_bytes = export_exam_csv_core(payload).expect("csv export");
        assert!(csv_bytes.starts_with(b"\xef\xbb\xbf"));
        let csv_str = std::str::from_utf8(&csv_bytes).expect("utf8");
        assert!(csv_str.contains("'=CMD()"));
        assert!(csv_str.contains("张三"));

        let xlsx_bytes = export_exam_xlsx_core(payload, "https://example.com").expect("xlsx");
        assert!(xlsx_bytes.starts_with(b"PK"));
    }

    #[test]
    fn test_backup_propfind_and_archive_roundtrip() {
        let xml = br#"<?xml version="1.0" encoding="utf-8"?>
        <D:multistatus xmlns:D="DAV:">
          <D:response><D:href>/dav/b/</D:href><D:propstat><D:prop><D:resourcetype><D:collection/></D:resourcetype></D:prop></D:propstat></D:response>
          <D:response><D:href>/dav/b/inc.tar.gz</D:href><D:propstat><D:prop><D:getcontentlength>512</D:getcontentlength><D:resourcetype/></D:prop></D:propstat></D:response>
          <D:response><D:href>/dav/b/full.tar.gz</D:href><D:propstat><D:prop><D:getcontentlength>2048</D:getcontentlength><D:resourcetype/></D:prop></D:propstat></D:response>
        </D:multistatus>"#;
        let list =
            parse_propfind_xml_core(xml, "https://dav.example.com/dav/b/").expect("propfind");
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].0, "inc.tar.gz");
        assert_eq!(list[0].1, 512);

        let xxe = br#"<!DOCTYPE x [<!ENTITY e "1">]><D:multistatus xmlns:D="DAV:"/>"#;
        assert!(parse_propfind_xml_core(xxe, "https://dav.example.com/").is_err());

        assert_eq!(safe_rel_path_core("/a//b/").expect("safe"), "a/b");
        assert!(safe_rel_path_core("../etc/passwd").is_err());

        let tmp = std::env::temp_dir().join(format!("qingci_backup_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let uploads = tmp.join("uploads");
        std::fs::create_dir_all(uploads.join("sub")).expect("mkdir");
        std::fs::write(uploads.join("sub/a.txt"), b"hello-rust").expect("write");

        let snap_str = scan_uploads_dir_core(&uploads, "{}").expect("scan");
        let snap: Value = serde_json::from_str(&snap_str).expect("json");
        assert!(snap.get("sub/a.txt").is_some());

        let manifest = serde_json::json!({
            "backup_id": "b1",
            "include_uploads": true,
            "files": snap,
        })
        .to_string();
        let arc_path = tmp.join("b1.tar.gz");
        let table = tmp.join("todos.jsonl.gz");
        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        std::io::Write::write_all(&mut encoder, b"{\"id\":1}\n").unwrap();
        std::fs::write(&table, encoder.finish().unwrap()).unwrap();
        let size = create_archive_core(
            &arc_path,
            manifest.as_bytes(),
            &[("todos".to_string(), table)],
            &uploads,
            &["sub/a.txt".to_string()],
        )
        .expect("archive");
        assert!(size > 0);

        let read_m = read_manifest_core(&arc_path).expect("read manifest");
        assert!(read_m.contains("\"backup_id\":\"b1\""));

        std::fs::write(uploads.join("sub/a.txt"), b"corrupt").expect("corrupt");
        std::fs::write(uploads.join("extra.txt"), b"dirty").expect("dirty");
        let staging = tmp.join("staging");
        let needed = stage_uploads_core(&[arc_path], &manifest, &staging, &uploads).expect("stage");
        let (restored, removed) = apply_uploads_core(&staging, &uploads, &needed).expect("apply");
        assert_eq!((restored, removed), (1, 1));
        assert_eq!(
            std::fs::read(uploads.join("sub/a.txt")).expect("read"),
            b"hello-rust"
        );
        assert!(!uploads.join("extra.txt").exists());
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
