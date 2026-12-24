use pyo3::prelude::*;

fn strip_markdown_images(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(pos) = rest.find("![") {
        out.push_str(&rest[..pos]);
        let after_start = &rest[pos + 2..];
        if let Some(bracket_end) = after_start.find("](") {
            let after_paren = &after_start[bracket_end + 2..];
            if let Some(paren_end) = after_paren.find(')') {
                rest = &after_paren[paren_end + 1..];
                continue;
            }
        }
        out.push_str("![");
        rest = after_start;
    }
    out.push_str(rest);
    out
}

fn replace_markdown_links(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(pos) = rest.find('[') {
        out.push_str(&rest[..pos]);
        let after_open = &rest[pos + 1..];
        if let Some(mid) = after_open.find("](") {
            let label = &after_open[..mid];
            if !label.contains('\n') && !label.contains(']') {
                let after_paren = &after_open[mid + 2..];
                if let Some(close) = after_paren.find(')') {
                    out.push_str(label);
                    rest = &after_paren[close + 1..];
                    continue;
                }
            }
        }
        out.push('[');
        rest = after_open;
    }
    out.push_str(rest);
    out
}

fn strip_fenced_code(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(pos) = rest.find("```") {
        out.push_str(&rest[..pos]);
        let after = &rest[pos + 3..];
        if let Some(end) = after.find("```") {
            out.push(' ');
            rest = &after[end + 3..];
        } else {
            out.push_str("```");
            rest = after;
            break;
        }
    }
    out.push_str(rest);
    out
}

fn strip_html_tags(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(pos) = rest.find('<') {
        out.push_str(&rest[..pos]);
        let after = &rest[pos + 1..];
        if let Some(end) = after.find('>') {
            rest = &after[end + 1..];
        } else {
            out.push('<');
            rest = after;
            break;
        }
    }
    out.push_str(rest);
    out
}

pub(crate) fn derive_summary_core(content: &str, limit: usize) -> String {
    let step1 = strip_markdown_images(content);
    let step2 = replace_markdown_links(&step1);
    let step3 = strip_fenced_code(&step2);
    let step4 = strip_html_tags(&step3);
    let mut cleaned = String::with_capacity(step4.len());
    for ch in step4.chars() {
        if !matches!(ch, '`' | '*' | '_' | '>' | '#' | '~') {
            cleaned.push(ch);
        }
    }

    let mut collapsed = String::with_capacity(cleaned.len().min(limit * 4));
    let mut count = 0usize;
    let mut in_space = true;
    for ch in cleaned.chars() {
        if ch.is_whitespace() {
            if !in_space && count < limit {
                collapsed.push(' ');
                count += 1;
                in_space = true;
            }
        } else {
            if count >= limit {
                break;
            }
            collapsed.push(ch);
            count += 1;
            in_space = false;
        }
    }
    if collapsed.ends_with(' ') {
        collapsed.pop();
    }
    collapsed
}

include!("search_text.rs");

#[pyfunction]
#[pyo3(signature = (content, limit=160))]
pub fn derive_summary(content: &str, limit: usize) -> String {
    derive_summary_core(content, limit)
}

#[pyfunction]
pub fn highlight_html(text: &str, keyword: &str) -> String {
    highlight_html_core(text, keyword)
}

#[pyfunction]
#[pyo3(signature = (content, keyword, width=160))]
pub fn extract_snippet(content: &str, keyword: &str, width: usize) -> String {
    extract_snippet_core(content, keyword, width)
}
