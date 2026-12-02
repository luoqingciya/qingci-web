mod image_ops;
mod stats;
mod svg;
mod text;

use pyo3::prelude::*;

#[pymodule]
fn qingci_accel(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add("__version__", env!("CARGO_PKG_VERSION"))?;
    m.add_function(wrap_pyfunction!(image_ops::process_static_image, m)?)?;
    m.add_function(wrap_pyfunction!(svg::sanitize_svg, m)?)?;
    m.add_function(wrap_pyfunction!(text::derive_summary, m)?)?;
    m.add_function(wrap_pyfunction!(text::highlight_html, m)?)?;
    m.add_function(wrap_pyfunction!(text::extract_snippet, m)?)?;
    m.add_function(wrap_pyfunction!(stats::neutralize_formula, m)?)?;
    m.add_function(wrap_pyfunction!(stats::compute_score_summary, m)?)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use image::{ImageFormat, RgbImage};

    use super::image_ops::process_static_image_core;
    use super::stats::{compute_score_summary_core, neutralize_formula_core};
    use super::svg::sanitize_svg_core;
    use super::text::{derive_summary_core, extract_snippet_core, highlight_html_core};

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
    }
}
