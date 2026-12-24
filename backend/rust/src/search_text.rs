fn html_escape(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 16);
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#x27;"),
            _ => out.push(ch),
        }
    }
    out
}

fn match_case_insensitive_at(haystack: &str, needle: &str) -> Option<usize> {
    let mut h_chars = haystack.char_indices();
    let mut consumed = 0usize;
    for n_ch in needle.chars() {
        let (idx, h_ch) = h_chars.next()?;
        if !h_ch.to_lowercase().eq(n_ch.to_lowercase()) {
            return None;
        }
        consumed = idx + h_ch.len_utf8();
    }
    Some(consumed)
}

pub(crate) fn highlight_html_core(text: &str, keyword: &str) -> String {
    let escaped = html_escape(text);
    if keyword.is_empty() {
        return escaped;
    }
    let escaped_kw = html_escape(keyword);
    if escaped_kw.is_empty() {
        return escaped;
    }

    let mut out = String::with_capacity(escaped.len() + 32);
    let mut idx = 0usize;
    while idx < escaped.len() {
        let tail = &escaped[idx..];
        if let Some(matched_len) = match_case_insensitive_at(tail, &escaped_kw) {
            out.push_str("<em>");
            out.push_str(&tail[..matched_len]);
            out.push_str("</em>");
            idx += matched_len;
        } else if let Some(ch) = tail.chars().next() {
            out.push(ch);
            idx += ch.len_utf8();
        } else {
            break;
        }
    }
    out
}

pub(crate) fn extract_snippet_core(content: &str, keyword: &str, width: usize) -> String {
    let collapsed: String = content.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.is_empty() || width == 0 {
        return String::new();
    }

    let chars: Vec<char> = collapsed.chars().collect();
    if keyword.is_empty() {
        return chars.into_iter().take(width).collect();
    }

    let kw_chars: Vec<char> = keyword.chars().collect();
    let mut match_char_idx: Option<usize> = None;
    if kw_chars.len() <= chars.len() {
        for start in 0..=chars.len() - kw_chars.len() {
            let matched = chars[start..start + kw_chars.len()]
                .iter()
                .zip(kw_chars.iter())
                .all(|(a, b)| a.to_lowercase().eq(b.to_lowercase()));
            if matched {
                match_char_idx = Some(start);
                break;
            }
        }
    }

    let start = match match_char_idx {
        Some(pos) => pos.saturating_sub(width / 3),
        None => 0,
    };
    chars.into_iter().skip(start).take(width).collect()
}
