//! A4 score reports. The Type 0 Chinese CID font and UTF-16BE hex strings
//! allow both Chinese and free-form student answers without interpolating PDF syntax.
use serde_json::Value;
use std::fmt::Write;
struct Pages {
    pages: Vec<String>,
    y: i32,
}
fn text(x: i32, y: i32, size: i32, label: &str) -> String {
    let encoded = label.encode_utf16().fold(String::new(), |mut s, c| {
        write!(s, "{c:04X}").unwrap();
        s
    });
    format!("BT /F {size} Tf {x} {y} Td <{encoded}> Tj ET\n")
}
impl Pages {
    fn draw(&mut self, op: String) {
        self.pages.last_mut().unwrap().push_str(&op)
    }
    fn reserve(&mut self, height: i32) {
        if self.y - height < 48 {
            self.pages.push(String::new());
            self.y = 771;
            self.draw(format!(
                "0.08 0.26 0.33 rg 0.08 0.26 0.33 RG 44 786 508 1 re f\n{}{}",
                text(44, 801, 11, "成绩报告"),
                text(474, 801, 10, &format!("第 {} 页", self.pages.len()))
            ));
        }
    }
    fn heading(&mut self, s: &str) {
        self.reserve(55);
        self.y -= 20;
        self.draw(format!(
            "0.04 0.34 0.39 rg {}0.11 0.18 0.23 rg\n",
            text(44, self.y, 15, s)
        ));
        self.y -= 12;
    }
    fn line(&mut self, s: &str) {
        for fragment in s.lines() {
            let mut line = String::new();
            let mut width = 0;
            for ch in fragment.chars() {
                let unit = if ch.is_ascii() { 7 } else { 11 };
                if width + unit > 500 {
                    self.reserve(18);
                    self.y -= 17;
                    self.draw(text(46, self.y, 10, &line));
                    line.clear();
                    width = 0;
                }
                if !ch.is_control() {
                    line.push(ch);
                    width += unit
                }
            }
            self.reserve(18);
            self.y -= 17;
            self.draw(text(46, self.y, 10, &line));
        }
    }
    fn bar(&mut self, label: &str, fraction: f64, mine: bool) {
        self.reserve(18);
        self.y -= 17;
        let filled = (fraction.clamp(0., 1.) * 238.).round() as i32;
        let tint = if mine {
            "0.76 0.38 0.05"
        } else {
            "0.05 0.43 0.51"
        };
        self.draw(format!(
            "{}q 0.90 0.93 0.94 rg 304 {} 238 8 re f {tint} rg 304 {} {filled} 8 re f Q\n",
            text(46, self.y, 10, label),
            self.y,
            self.y
        ));
    }
    fn radar(&mut self, tags: &[Value]) {
        if tags.len() < 3 {
            return;
        }
        let tags = &tags[..tags.len().min(12)];
        self.reserve(192);
        let y = self.y - 90;
        let point = |i: usize, r: f64| {
            let a = i as f64 * std::f64::consts::TAU / tags.len() as f64;
            (297. + r * a.sin(), y as f64 + r * a.cos())
        };
        let mut chart = String::from("q 0.73 0.80 0.82 RG 0.5 w\n");
        for factor in [0.33, 0.66, 1., 0.] {
            if factor == 0. {
                chart.push_str("0.02 0.40 0.49 RG 0.75 0.92 0.94 rg 1.5 w\n")
            }
            for (i, tag) in tags.iter().enumerate() {
                let scale = if factor == 0. {
                    num(&tag["mastery"]) / 100.
                } else {
                    factor
                };
                let (x, y) = point(i, 66. * scale);
                writeln!(chart, "{x:.2} {y:.2} {}", if i == 0 { "m" } else { "l" }).unwrap();
            }
            chart.push_str(if factor == 0. { "h B\n" } else { "h S\n" });
        }
        chart.push_str("Q\n");
        for (i, tag) in tags.iter().enumerate() {
            let (x, y) = point(i, 88.);
            let title = string(&tag["tag"]).chars().take(6).collect::<String>();
            chart.push_str(&text(
                x as i32 - (title.chars().count() as i32 * 4),
                y as i32,
                9,
                &title,
            ));
        }
        self.draw(chart);
        self.y -= 190;
    }
}
fn string(v: &Value) -> &str {
    v.as_str().unwrap_or("—")
}
fn num(v: &Value) -> f64 {
    v.as_f64().unwrap_or(0.)
}
fn rows(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}
pub(super) fn render(v: Value, base: &str) -> Vec<u8> {
    let mut p = Pages {
        pages: vec![],
        y: 0,
    };
    p.heading("个人成绩报告");
    p.line(string(&v["exam"]["title"]));
    p.line(&format!(
        "考生    {}    {}      得分    {:.1} / {:.1}      排名    {} / {}",
        string(&v["name"]),
        string(&v["student_no"]),
        num(&v["total_score"]),
        num(&v["max_score"]),
        v["rank"],
        v["total_students"]
    ));
    p.line(&format!(
        "交卷    {}      总用时    {}秒      百分位    {:.2}%",
        string(&v["submitted_at"]),
        v["time_spent_sec"],
        num(&v["percentile"])
    ));
    let signals = &v["proctor"];
    p.heading("监考数据");
    p.line(&format!(
        "切屏 {} 次     失焦 {} 次     抓拍 {} 张     可疑事件 {} 次",
        signals["tab_hidden_count"],
        signals["window_blur_count"],
        signals["snapshot_count"],
        signals["anomaly_count"]
    ));
    if let Some(url) = signals["latest_snapshot"]["url"].as_str() {
        p.line(&format!(
            "最近抓拍（需管理员登录）  {}{}",
            base.trim_end_matches('/'),
            url
        ));
    }
    p.heading("班级得分段分布");
    for band in rows(&v["distribution"]) {
        let segment = string(&band["segment"]);
        let mine = band["mine"] == true;
        p.bar(
            &format!("{segment}    {} 人", band["count"]),
            num(&band["count"]) / num(&v["total_students"]).max(1.),
            mine,
        );
        if mine {
            p.line(&format!("你的得分率位于「{segment}」档"))
        }
    }
    p.heading("知识点掌握度");
    p.radar(rows(&v["knowledge"]));
    for tag in rows(&v["knowledge"]) {
        p.line(&format!(
            "{}    {:.2}%     {} / {}",
            string(&tag["tag"]),
            num(&tag["mastery"]),
            tag["earned"],
            tag["max_score"]
        ));
    }
    p.heading("逐题得分率");
    for answer in rows(&v["answers"]) {
        let r = if num(&answer["score"]) > 0. {
            num(&answer["earned"]) / num(&answer["score"])
        } else {
            0.
        };
        p.bar(
            &format!("第 {} 题    {:.2}%", answer["order_no"], r * 100.),
            r,
            false,
        );
    }
    p.heading("逐题明细");
    for answer in rows(&v["answers"]) {
        p.reserve(76);
        p.line(&format!(
            "第 {} 题    {}    得分 {} / {}    {}秒",
            answer["order_no"],
            string(&answer["type_label"]),
            answer["earned"],
            answer["score"],
            answer["time_spent_sec"].as_i64().unwrap_or(0)
        ));
        p.line(string(&answer["stem"]));
        for (k, title) in [
            ("user_answer", "作答"),
            ("reference_answer", "参考答案"),
            ("reviewer_comment", "评语"),
        ] {
            if let Some(value) = answer[k].as_str() {
                p.line(&format!("{title}    {value}"))
            }
        }
        p.y -= 9;
    }
    finish(p.pages)
}
fn stream(data: &str) -> String {
    format!("<< /Length {} >>\nstream\n{data}\nendstream", data.len())
}
fn finish(pages: Vec<String>) -> Vec<u8> {
    let kids = (0..pages.len())
        .map(|i| format!("{} 0 R", i * 2 + 7))
        .collect::<Vec<_>>()
        .join(" ");
    let mut objects=vec![
 "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
 format!("<< /Type /Pages /Count {} /Kids [{kids}] >>",pages.len()),
 "<< /Type /Font /Subtype /Type0 /BaseFont /STSong-Light /Encoding /UniGB-UCS2-H /DescendantFonts [4 0 R] /ToUnicode 6 0 R >>".into(),
 "<< /Type /Font /Subtype /CIDFontType0 /BaseFont /STSong-Light /CIDSystemInfo << /Registry (Adobe) /Ordering (GB1) /Supplement 4 >> /DW 1000 /W [1 95 550] /FontDescriptor 5 0 R >>".into(),
 "<< /Type /FontDescriptor /FontName /STSong-Light /Flags 6 /FontBBox [-25 -254 1000 880] /Ascent 880 /Descent -120 /CapHeight 880 /ItalicAngle 0 /StemV 58 >>".into(),
 stream("/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n/CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n/CMapName /Adobe-Identity-UCS def\n/CMapType 2 def\n1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n1 beginbfrange\n<0000> <FFFF> <0000>\nendbfrange\nendcmap\nCMapName currentdict /CMap defineresource pop\nend end")];
    for page in pages {
        objects.push(format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Resources << /Font << /F 3 0 R >> >> /Contents {} 0 R >>",objects.len()+2));
        objects.push(stream(&page));
    }
    let mut pdf = String::from("%PDF-1.5\n");
    let mut table = format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1);
    for (i, obj) in objects.iter().enumerate() {
        writeln!(table, "{:010} 00000 n ", pdf.len()).unwrap();
        writeln!(pdf, "{} 0 obj\n{obj}\nendobj", i + 1).unwrap();
    }
    let offset = pdf.len();
    writeln!(
        pdf,
        "{table}trailer\n<< /Root 1 0 R /Size {} >>\nstartxref\n{offset}\n%%EOF",
        objects.len() + 1
    )
    .unwrap();
    pdf.into_bytes()
}
