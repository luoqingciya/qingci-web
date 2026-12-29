use crate::response::ApiError;
use std::path::{Component, Path, PathBuf};

pub(super) fn is_valid_slug(slug: &str) -> bool {
    let bytes = slug.as_bytes();
    (1..=63).contains(&bytes.len())
        && bytes[0].is_ascii_alphanumeric()
        && bytes
            .iter()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'-')
}

pub(super) fn is_valid_domain(domain: &str) -> bool {
    domain.len() <= 253
        && domain.contains('.')
        && domain.split('.').all(|label| {
            (1..=63).contains(&label.len())
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
}

pub(super) fn validate_mount(mode: &str, domain: Option<&str>) -> Result<(), ApiError> {
    match domain.filter(|d| !d.trim().is_empty()) {
        None if mode == "domain" => Err(ApiError::param_invalid("仅独立域名模式必须填写域名")),
        Some(d) if !is_valid_domain(d) => Err(ApiError::param_invalid("独立域名格式无效")),
        _ => Ok(()),
    }
}

pub(super) fn is_safe_index_file(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && !name.contains('/')
        && !name.contains('\\')
        && !name.contains("..")
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-' || b == b'_')
}

pub(super) fn sanitize_rel_path(raw: &str) -> Option<PathBuf> {
    let trimmed = raw.trim().replace('\\', "/");
    let stripped = trimmed.trim_start_matches('/');
    if stripped.is_empty() {
        return None;
    }
    let mut out = PathBuf::new();
    for comp in Path::new(stripped).components() {
        match comp {
            Component::Normal(seg) => {
                let s = seg.to_str()?;
                if s.is_empty() || s.contains('\0') {
                    return None;
                }
                out.push(s);
            }
            Component::CurDir => continue,
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    if out.as_os_str().is_empty() {
        None
    } else {
        Some(out)
    }
}

// A site imported from a backup may contain links even though uploads reject them.
// Inspect existing components, allowing a missing suffix for uploads and SPA routes.
pub(super) fn checked_path(root: &Path, rel: &Path) -> Result<PathBuf, ApiError> {
    let mut path = root.to_owned();
    for part in std::iter::once(None).chain(rel.components().map(Some)) {
        match part {
            Some(Component::Normal(name)) => path.push(name),
            None => {}
            _ => return Err(ApiError::forbidden("非法路径")),
        }
        match std::fs::symlink_metadata(&path) {
            Ok(meta) if meta.is_symlink() => return Err(ApiError::forbidden("站点不允许符号链接")),
            Ok(_) => {}
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
                ) => {}
            Err(_) => return Err(ApiError::not_found("无法读取文件")),
        }
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::{is_valid_slug, validate_mount};

    #[test]
    fn only_domain_mounts_require_a_hostname() {
        for domain in [None, Some(""), Some("   ")] {
            assert!(validate_mount("domain", domain).is_err());
            assert!(validate_mount("subpath", domain).is_ok());
            assert!(validate_mount("both", domain).is_ok());
        }
        assert!(validate_mount("domain", Some("docs-1.a.test")).is_ok());
        for invalid in [
            "docs",
            ".test",
            "foo..test",
            "foo-.test",
            "-foo.test",
            "foo.test.",
        ] {
            assert!(validate_mount("domain", Some(invalid)).is_err());
            assert!(validate_mount("both", Some(invalid)).is_err());
        }
        let long = format!("{}.test", "a".repeat(64));
        assert!(validate_mount("domain", Some(&long)).is_err());
    }

    #[test]
    fn site_slugs_accept_internal_dashes_and_at_most_63_ascii_characters() {
        assert!(is_valid_slug("1-docs"));
        assert!(is_valid_slug(&"a".repeat(63)));
        assert!(!is_valid_slug(&"a".repeat(64)));
        for invalid in ["", "-docs", "bad slug", "docs.test", "docs_1"] {
            assert!(!is_valid_slug(invalid));
        }
    }
}
