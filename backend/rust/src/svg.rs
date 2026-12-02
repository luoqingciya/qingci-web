use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use roxmltree::{Document, Node, NodeType, ParsingOptions};

const SVG_NS: &str = "http://www.w3.org/2000/svg";
const XLINK_NS: &str = "http://www.w3.org/1999/xlink";

const ALLOWED_TAGS: &[&str] = &[
    "svg",
    "g",
    "defs",
    "symbol",
    "use",
    "a",
    "image",
    "path",
    "rect",
    "circle",
    "ellipse",
    "line",
    "polyline",
    "polygon",
    "text",
    "tspan",
    "textPath",
    "title",
    "desc",
    "clipPath",
    "mask",
    "pattern",
    "marker",
    "linearGradient",
    "radialGradient",
    "stop",
];

const SAFE_DATA_IMAGE_PREFIXES: &[&str] = &[
    "data:image/png;",
    "data:image/jpeg;",
    "data:image/jpg;",
    "data:image/webp;",
    "data:image/gif;",
];

fn is_allowed_tag(name: &str) -> bool {
    ALLOWED_TAGS.contains(&name)
}

fn push_escaped_text(out: &mut String, text: &str) {
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(ch),
        }
    }
}

fn push_escaped_attr(out: &mut String, val: &str) {
    for ch in val.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(ch),
        }
    }
}

fn should_keep_attr(local_name: &str, value: &str) -> bool {
    let local_lower = local_name.to_ascii_lowercase();
    let val_lower = value.trim().to_ascii_lowercase();

    if local_lower.starts_with("on") {
        return false;
    }
    if local_lower == "href" {
        return val_lower.starts_with('#')
            || SAFE_DATA_IMAGE_PREFIXES
                .iter()
                .any(|prefix| val_lower.starts_with(prefix));
    }
    if local_lower == "style" {
        for bad in ["javascript:", "expression(", "@import", "url("] {
            if val_lower.contains(bad) {
                return false;
            }
        }
        return true;
    }
    !val_lower.contains("javascript:")
}

fn uses_xlink(node: Node<'_, '_>) -> bool {
    if !node.is_element() || !is_allowed_tag(node.tag_name().name()) {
        return false;
    }
    if node.attributes().any(|attr| {
        attr.namespace() == Some(XLINK_NS) && should_keep_attr(attr.name(), attr.value())
    }) {
        return true;
    }
    node.children().any(uses_xlink)
}

fn serialize_node(node: Node<'_, '_>, is_root: bool, needs_xlink_ns: bool, out: &mut String) {
    match node.node_type() {
        NodeType::Element => {
            let tag = node.tag_name().name();
            if !is_allowed_tag(tag) {
                return;
            }
            out.push('<');
            out.push_str(tag);

            if is_root {
                out.push_str(" xmlns=\"");
                out.push_str(SVG_NS);
                out.push('"');
                if needs_xlink_ns {
                    out.push_str(" xmlns:xlink=\"");
                    out.push_str(XLINK_NS);
                    out.push('"');
                }
            }

            for attr in node.attributes() {
                let local = attr.name();
                let val = attr.value();
                if !should_keep_attr(local, val) {
                    continue;
                }
                out.push(' ');
                if attr.namespace() == Some(XLINK_NS) {
                    out.push_str("xlink:");
                }
                out.push_str(local);
                out.push_str("=\"");
                push_escaped_attr(out, val);
                out.push('"');
            }

            let mut children_buf = String::new();
            for child in node.children() {
                serialize_node(child, false, needs_xlink_ns, &mut children_buf);
            }
            if children_buf.is_empty() {
                out.push_str(" />");
            } else {
                out.push('>');
                out.push_str(&children_buf);
                out.push_str("</");
                out.push_str(tag);
                out.push('>');
            }
        }
        NodeType::Text => {
            if let Some(text) = node.text() {
                push_escaped_text(out, text);
            }
        }
        _ => {}
    }
}

pub(crate) fn sanitize_svg_core(data: &[u8]) -> Result<Vec<u8>, String> {
    let text =
        std::str::from_utf8(data).map_err(|_| "SVG 无法解析，请检查文件是否完整".to_string())?;
    let opts = ParsingOptions {
        allow_dtd: false,
        ..ParsingOptions::default()
    };
    let doc = Document::parse_with_options(text, opts)
        .map_err(|_| "SVG 无法解析，请检查文件是否完整".to_string())?;
    let root = doc.root_element();
    if root.tag_name().name() != "svg" {
        return Err("文件不是 SVG".to_string());
    }

    let needs_xlink = uses_xlink(root);
    let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>");
    serialize_node(root, true, needs_xlink, &mut out);
    Ok(out.into_bytes())
}

#[pyfunction]
pub fn sanitize_svg(py: Python<'_>, data: &[u8]) -> PyResult<Vec<u8>> {
    py.detach(|| sanitize_svg_core(data))
        .map_err(PyValueError::new_err)
}
