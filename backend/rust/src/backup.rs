use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};

#[cfg(unix)]
use std::os::unix::fs::MetadataExt;

use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use flate2::{Compression, GzBuilder};
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use roxmltree::{Document, ParsingOptions};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use tar::{Archive, Builder, Header};

const HASH_CHUNK_SIZE: usize = 256 * 1024;

#[derive(Debug, Clone, Deserialize, Serialize)]
struct FileMeta {
    size: u64,
    mtime_ns: i128,
    sha256: String,
}

#[derive(Debug, Deserialize)]
struct TableMeta {
    rows: usize,
    sha256: String,
}

fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                out.push((hi << 4) | lo);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn url_path(url: &str) -> String {
    let rest = if let Some(idx) = url.find("://") {
        let after_scheme = &url[idx + 3..];
        match after_scheme.find('/') {
            Some(slash) => &after_scheme[slash..],
            None => "",
        }
    } else {
        url
    };
    let without_query = rest.split(['?', '#']).next().unwrap_or(rest);
    percent_decode(without_query)
        .trim_end_matches('/')
        .to_string()
}

pub(crate) fn parse_propfind_xml_core(
    xml_bytes: &[u8],
    dir_url: &str,
) -> Result<Vec<(String, u64, Option<String>)>, String> {
    let text =
        std::str::from_utf8(xml_bytes).map_err(|e| format!("解析 WebDAV 目录响应失败：{e}"))?;
    let opts = ParsingOptions {
        allow_dtd: false,
        ..ParsingOptions::default()
    };
    let doc = Document::parse_with_options(text, opts)
        .map_err(|e| format!("解析 WebDAV 目录响应失败：{e}"))?;

    let dir_path = url_path(dir_url);
    let mut results = Vec::new();

    for node in doc.descendants() {
        if !node.is_element() || !node.tag_name().name().eq_ignore_ascii_case("response") {
            continue;
        }
        let mut href_text = String::new();
        let mut size_val: u64 = 0;
        let mut last_mod: Option<String> = None;
        let mut is_collection = false;

        for child in node.descendants() {
            if !child.is_element() {
                continue;
            }
            let local = child.tag_name().name().to_ascii_lowercase();
            match local.as_str() {
                "href" if href_text.is_empty() => {
                    if let Some(t) = child.text() {
                        let trimmed = t.trim();
                        if !trimmed.is_empty() {
                            href_text = trimmed.to_string();
                        }
                    }
                }
                "collection" => {
                    is_collection = true;
                }
                "getcontentlength" => {
                    if let Some(t) = child.text() {
                        size_val = t.trim().parse::<u64>().unwrap_or(0);
                    }
                }
                "getlastmodified" => {
                    if let Some(t) = child.text() {
                        let trimmed = t.trim();
                        if !trimmed.is_empty() {
                            last_mod = Some(trimmed.to_string());
                        }
                    }
                }
                _ => {}
            }
        }

        if is_collection || href_text.is_empty() {
            continue;
        }
        let item_path = url_path(&href_text);
        if item_path == dir_path {
            continue;
        }
        let name = item_path.rsplit('/').next().unwrap_or("");
        if name.is_empty() {
            continue;
        }
        results.push((name.to_string(), size_val, last_mod));
    }

    results.sort_by(|a, b| b.0.cmp(&a.0));
    Ok(results)
}

pub(crate) fn safe_rel_path_core(rel_path: &str) -> Result<String, String> {
    let normalized = rel_path.replace('\\', "/");
    let mut parts = Vec::new();
    for part in normalized.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." {
            return Err("非法文件路径".to_string());
        }
        parts.push(part);
    }
    if parts.is_empty() {
        return Err("非法文件路径".to_string());
    }
    Ok(parts.join("/"))
}

fn sha256_file(path: &Path) -> Result<String, String> {
    let mut fh = File::open(path).map_err(|e| format!("无法读取文件 {}: {e}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; HASH_CHUNK_SIZE];
    loop {
        let n = fh
            .read(&mut buf)
            .map_err(|e| format!("读取文件失败 {}: {e}", path.display()))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex_encode(&hasher.finalize()))
}

fn file_mtime_ns(meta: &fs::Metadata) -> i128 {
    #[cfg(unix)]
    {
        i128::from(meta.mtime()) * 1_000_000_000 + i128::from(meta.mtime_nsec())
    }
    #[cfg(not(unix))]
    {
        meta.modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_nanos() as i128)
    }
}

fn walk_files_sorted(
    root: &Path,
    current: &Path,
    prev_files: &HashMap<String, Value>,
    out: &mut BTreeMap<String, FileMeta>,
) -> Result<(), String> {
    let entries = match fs::read_dir(current) {
        Ok(e) => e,
        Err(_) => return Ok(()),
    };
    let mut dirs = Vec::new();
    let mut files = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            dirs.push(path);
        } else if meta.is_file() {
            files.push((path, meta));
        }
    }
    dirs.sort();
    files.sort_by(|a, b| a.0.cmp(&b.0));

    for (path, meta) in files {
        let rel = path
            .strip_prefix(root)
            .map_err(|e| e.to_string())?
            .to_string_lossy()
            .replace('\\', "/");
        let size = meta.len();
        let mtime_ns = file_mtime_ns(&meta);

        let reused_hash = prev_files.get(&rel).and_then(|prev| {
            let p_size = prev.get("size")?.as_u64()?;
            let p_mtime = prev.get("mtime_ns")?.as_i64().map(i128::from)?;
            let p_sha = prev.get("sha256")?.as_str()?;
            if p_size == size && p_mtime == mtime_ns {
                Some(p_sha.to_string())
            } else {
                None
            }
        });

        let sha256 = match reused_hash {
            Some(h) => h,
            None => sha256_file(&path)?,
        };
        out.insert(
            rel,
            FileMeta {
                size,
                mtime_ns,
                sha256,
            },
        );
    }

    for dir in dirs {
        walk_files_sorted(root, &dir, prev_files, out)?;
    }
    Ok(())
}

pub(crate) fn scan_uploads_dir_core(
    upload_root: &Path,
    prev_files_json: &str,
) -> Result<String, String> {
    let prev_files: HashMap<String, Value> =
        serde_json::from_str(prev_files_json).unwrap_or_default();
    let mut snapshot = BTreeMap::new();
    if upload_root.exists() {
        walk_files_sorted(upload_root, upload_root, &prev_files, &mut snapshot)?;
    }
    serde_json::to_string(&snapshot).map_err(|e| e.to_string())
}

fn append_bytes<W: Write>(
    tar: &mut Builder<W>,
    arcname: &str,
    payload: &[u8],
) -> Result<(), String> {
    let mut header = Header::new_gnu();
    header.set_size(payload.len() as u64);
    header.set_mode(0o644);
    header.set_cksum();
    tar.append_data(&mut header, arcname, payload)
        .map_err(|e| format!("写入归档条目 {arcname} 失败：{e}"))
}

pub(crate) fn create_archive_core(
    archive_path: &Path,
    manifest_bytes: &[u8],
    changed_tables: &[(String, Vec<u8>)],
    upload_root: &Path,
    files_changed: &[String],
) -> Result<u64, String> {
    let file = File::create(archive_path)
        .map_err(|e| format!("创建归档文件失败 {}: {e}", archive_path.display()))?;
    let gz = GzEncoder::new(file, Compression::new(6));
    let mut tar = Builder::new(gz);

    append_bytes(&mut tar, "manifest.json", manifest_bytes)?;

    for (tbl, raw_jsonl) in changed_tables {
        let mut gz_buf = Vec::new();
        {
            let mut enc = GzBuilder::new()
                .mtime(0)
                .write(&mut gz_buf, Compression::new(6));
            enc.write_all(raw_jsonl)
                .map_err(|e| format!("压缩表 {tbl} 失败：{e}"))?;
            enc.finish()
                .map_err(|e| format!("完成表 {tbl} 压缩失败：{e}"))?;
        }
        append_bytes(&mut tar, &format!("db/{tbl}.jsonl.gz"), &gz_buf)?;
    }

    for rel in files_changed {
        let safe_rel = safe_rel_path_core(rel)?;
        let src = upload_root.join(&safe_rel);
        let Ok(meta) = fs::symlink_metadata(&src) else {
            continue;
        };
        if meta.file_type().is_symlink() || !meta.is_file() {
            continue;
        }
        let mut fh = File::open(&src).map_err(|e| format!("打开文件 {safe_rel} 失败：{e}"))?;
        tar.append_file(format!("files/{safe_rel}"), &mut fh)
            .map_err(|e| format!("归档文件 {safe_rel} 失败：{e}"))?;
    }

    let gz_encoder = tar
        .into_inner()
        .map_err(|e| format!("写入归档尾失败：{e}"))?;
    gz_encoder
        .finish()
        .map_err(|e| format!("完成归档压缩失败：{e}"))?;

    let size = fs::metadata(archive_path)
        .map_err(|e| format!("读取归档大小失败：{e}"))?
        .len();
    Ok(size)
}

pub(crate) fn read_manifest_core(archive_path: &Path) -> Result<String, String> {
    let file = File::open(archive_path)
        .map_err(|e| format!("无法打开归档 {}: {e}", archive_path.display()))?;
    let mut archive = Archive::new(GzDecoder::new(file));
    let entries = archive
        .entries()
        .map_err(|e| format!("读取归档条目失败：{e}"))?;
    for entry_res in entries {
        let mut entry = entry_res.map_err(|e| format!("读取归档条目失败：{e}"))?;
        let path = entry
            .path()
            .map_err(|e| format!("读取归档路径失败：{e}"))?
            .to_string_lossy()
            .into_owned();
        if path == "manifest.json" {
            let mut raw = String::new();
            entry
                .read_to_string(&mut raw)
                .map_err(|_| "无法读取归档中的 manifest.json".to_string())?;
            let val: Value =
                serde_json::from_str(&raw).map_err(|_| "manifest.json 格式无效".to_string())?;
            if !val.is_object() || val.get("backup_id").is_none() {
                return Err("manifest.json 格式无效".to_string());
            }
            return Ok(raw);
        }
    }
    Err("归档缺少 manifest.json，非有效清辞备份包".to_string())
}

pub(crate) fn stage_tables_core(
    archive_paths: &[PathBuf],
    metadata_json: &str,
    existing_tables: &[String],
) -> Result<HashMap<String, String>, String> {
    let metadata: HashMap<String, TableMeta> =
        serde_json::from_str(metadata_json).map_err(|e| format!("invalid metadata_json: {e}"))?;
    let mut needed: HashSet<String> = existing_tables
        .iter()
        .filter(|t| metadata.contains_key(*t))
        .cloned()
        .collect();
    let mut staged: HashMap<String, String> = HashMap::new();

    for arc_path in archive_paths.iter().rev() {
        if needed.is_empty() {
            break;
        }
        let parent = arc_path.parent().unwrap_or_else(|| Path::new("."));
        let file = File::open(arc_path)
            .map_err(|e| format!("打开归档失败 {}: {e}", arc_path.display()))?;
        let mut archive = Archive::new(GzDecoder::new(file));
        let entries = archive
            .entries()
            .map_err(|e| format!("读取归档失败 {}: {e}", arc_path.display()))?;
        for entry_res in entries {
            let entry = entry_res.map_err(|e| format!("读取归档条目失败：{e}"))?;
            if !entry.header().entry_type().is_file() {
                continue;
            }
            let name = entry
                .path()
                .map_err(|e| format!("读取归档路径失败：{e}"))?
                .to_string_lossy()
                .into_owned();
            let Some(rest) = name.strip_prefix("db/") else {
                continue;
            };
            let Some(table) = rest.strip_suffix(".jsonl.gz") else {
                continue;
            };
            if !needed.contains(table) {
                continue;
            }
            let meta = &metadata[table];
            let dest_path = parent.join(format!("{table}.jsonl"));
            let mut dest =
                File::create(&dest_path).map_err(|e| format!("创建临时表文件失败 {table}: {e}"))?;
            let mut src = BufReader::new(GzDecoder::new(entry));
            let mut hasher = Sha256::new();
            let mut rows = 0usize;
            let mut line = Vec::new();
            loop {
                line.clear();
                let n = src
                    .read_until(b'\n', &mut line)
                    .map_err(|e| format!("解压表 {table} 失败：{e}"))?;
                if n == 0 {
                    break;
                }
                hasher.update(&line);
                dest.write_all(&line)
                    .map_err(|e| format!("写入表 {table} 失败：{e}"))?;
                rows += 1;
            }
            drop(dest);

            let digest = hex_encode(&hasher.finalize());
            if digest != meta.sha256 || rows != meta.rows {
                return Err(format!("表 {table} 校验失败，已停止恢复"));
            }
            staged.insert(table.to_string(), dest_path.to_string_lossy().into_owned());
            needed.remove(table);
            if needed.is_empty() {
                break;
            }
        }
    }

    if !needed.is_empty() || staged.is_empty() {
        return Err("归档缺少业务表数据，已停止恢复".to_string());
    }
    Ok(staged)
}

fn check_no_symlink_under(root: &Path, rel: &str) -> Result<(), String> {
    let mut cur = root.to_path_buf();
    for component in rel.split('/') {
        cur.push(component);
        if let Ok(meta) = fs::symlink_metadata(&cur) {
            if meta.file_type().is_symlink() {
                return Err("恢复路径包含符号链接".to_string());
            }
        }
    }
    Ok(())
}

pub(crate) fn stage_uploads_core(
    archive_paths: &[PathBuf],
    target_manifest_json: &str,
    staging_dir: &Path,
    upload_root: &Path,
) -> Result<Vec<String>, String> {
    let manifest: Value = serde_json::from_str(target_manifest_json)
        .map_err(|e| format!("invalid target_manifest_json: {e}"))?;
    if manifest.get("include_uploads").and_then(Value::as_bool) != Some(true) {
        return Err("此节点没有上传文件快照，请仅恢复数据库".to_string());
    }
    let Some(expected_files) = manifest.get("files").and_then(Value::as_object) else {
        return Err("此节点没有上传文件快照，请仅恢复数据库".to_string());
    };

    let mut needed: HashSet<String> = HashSet::with_capacity(expected_files.len());
    for key in expected_files.keys() {
        let safe = safe_rel_path_core(key).map_err(|_| "上传文件清单包含异常路径".to_string())?;
        if safe != *key {
            return Err("上传文件清单包含异常路径".to_string());
        }
        needed.insert(safe);
    }

    fs::create_dir_all(staging_dir).map_err(|e| format!("创建暂存目录失败：{e}"))?;
    let mut extracted: HashSet<String> = HashSet::with_capacity(needed.len());

    for arc_path in archive_paths.iter().rev() {
        if extracted.len() >= needed.len() {
            break;
        }
        let file = File::open(arc_path)
            .map_err(|e| format!("打开归档失败 {}: {e}", arc_path.display()))?;
        let mut archive = Archive::new(GzDecoder::new(file));
        let entries = archive
            .entries()
            .map_err(|e| format!("读取归档失败 {}: {e}", arc_path.display()))?;
        for entry_res in entries {
            let mut entry = entry_res.map_err(|e| format!("读取归档条目失败：{e}"))?;
            if !entry.header().entry_type().is_file() {
                continue;
            }
            let name = entry
                .path()
                .map_err(|e| format!("读取归档路径失败：{e}"))?
                .to_string_lossy()
                .into_owned();
            let Some(raw_rel) = name.strip_prefix("files/") else {
                continue;
            };
            let rel = safe_rel_path_core(raw_rel)?;
            if !needed.contains(&rel) || extracted.contains(&rel) {
                continue;
            }
            let dest = staging_dir.join(&rel);
            if let Some(parent) = dest.parent() {
                fs::create_dir_all(parent).map_err(|e| format!("创建暂存子目录失败：{e}"))?;
            }
            let mut out =
                File::create(&dest).map_err(|e| format!("写入暂存文件 {rel} 失败：{e}"))?;
            let mut hasher = Sha256::new();
            let mut buf = vec![0u8; HASH_CHUNK_SIZE];
            loop {
                let n = entry
                    .read(&mut buf)
                    .map_err(|e| format!("解压文件 {rel} 失败：{e}"))?;
                if n == 0 {
                    break;
                }
                hasher.update(&buf[..n]);
                out.write_all(&buf[..n])
                    .map_err(|e| format!("写入暂存文件 {rel} 失败：{e}"))?;
            }
            drop(out);

            let actual_sha = hex_encode(&hasher.finalize());
            let expected_sha = expected_files
                .get(&rel)
                .and_then(|m| m.get("sha256"))
                .and_then(Value::as_str);
            if expected_sha != Some(actual_sha.as_str()) {
                return Err(format!("文件 {rel} 校验失败，已停止恢复"));
            }
            extracted.insert(rel);
        }
    }

    if extracted != needed {
        return Err("备份链缺少上传文件，已停止恢复".to_string());
    }

    for rel in &needed {
        check_no_symlink_under(upload_root, rel)?;
    }

    let mut sorted: Vec<String> = needed.into_iter().collect();
    sorted.sort();
    Ok(sorted)
}

fn remove_extras_bottom_up(
    root: &Path,
    current: &Path,
    needed: &HashSet<String>,
) -> Result<usize, String> {
    let entries = match fs::read_dir(current) {
        Ok(e) => e,
        Err(_) => return Ok(0),
    };
    let mut removed = 0usize;
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            removed += remove_extras_bottom_up(root, &path, needed)?;
            let _ = fs::remove_dir(&path);
        } else if meta.is_file() {
            let rel = path
                .strip_prefix(root)
                .map_err(|e| e.to_string())?
                .to_string_lossy()
                .replace('\\', "/");
            if !needed.contains(&rel) {
                let _ = fs::remove_file(&path);
                removed += 1;
            }
        }
    }
    Ok(removed)
}

pub(crate) fn apply_uploads_core(
    staging_dir: &Path,
    upload_root: &Path,
    needed: &[String],
) -> Result<(usize, usize), String> {
    fs::create_dir_all(upload_root).map_err(|e| format!("创建上传目录失败：{e}"))?;
    let mut restored_files = 0usize;
    for rel in needed {
        let src = staging_dir.join(rel);
        let dst = upload_root.join(rel);
        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("创建上传子目录失败：{e}"))?;
        }
        let mut reader = File::open(&src).map_err(|e| format!("读取暂存文件 {rel} 失败：{e}"))?;
        let mut writer = File::create(&dst).map_err(|e| format!("写入上传文件 {rel} 失败：{e}"))?;
        io::copy(&mut reader, &mut writer).map_err(|e| format!("复制文件 {rel} 失败：{e}"))?;
        restored_files += 1;
    }
    let needed_set: HashSet<String> = needed.iter().cloned().collect();
    let removed_files = remove_extras_bottom_up(upload_root, upload_root, &needed_set)?;
    Ok((restored_files, removed_files))
}

#[pyfunction]
pub fn parse_propfind_xml(
    xml_bytes: &[u8],
    dir_url: &str,
) -> PyResult<Vec<(String, u64, Option<String>)>> {
    parse_propfind_xml_core(xml_bytes, dir_url).map_err(PyValueError::new_err)
}

#[pyfunction]
pub fn backup_safe_rel_path(rel_path: &str) -> PyResult<String> {
    safe_rel_path_core(rel_path).map_err(PyValueError::new_err)
}

#[pyfunction]
pub fn backup_scan_uploads_dir(
    py: Python<'_>,
    upload_root: &str,
    prev_files_json: &str,
) -> PyResult<String> {
    let root = PathBuf::from(upload_root);
    let prev = prev_files_json.to_string();
    py.detach(|| scan_uploads_dir_core(&root, &prev))
        .map_err(PyValueError::new_err)
}

#[pyfunction]
pub fn backup_create_archive(
    py: Python<'_>,
    archive_path: &str,
    manifest_bytes: &[u8],
    changed_tables: Vec<(String, Vec<u8>)>,
    upload_root: &str,
    files_changed: Vec<String>,
) -> PyResult<u64> {
    let arc = PathBuf::from(archive_path);
    let manifest = manifest_bytes.to_vec();
    let root = PathBuf::from(upload_root);
    py.detach(|| create_archive_core(&arc, &manifest, &changed_tables, &root, &files_changed))
        .map_err(PyValueError::new_err)
}

#[pyfunction]
pub fn backup_read_manifest(py: Python<'_>, archive_path: &str) -> PyResult<String> {
    let arc = PathBuf::from(archive_path);
    py.detach(|| read_manifest_core(&arc))
        .map_err(PyValueError::new_err)
}

#[pyfunction]
pub fn backup_stage_tables(
    py: Python<'_>,
    archive_paths: Vec<String>,
    metadata_json: &str,
    existing_tables: Vec<String>,
) -> PyResult<HashMap<String, String>> {
    let arcs: Vec<PathBuf> = archive_paths.into_iter().map(PathBuf::from).collect();
    let meta = metadata_json.to_string();
    py.detach(|| stage_tables_core(&arcs, &meta, &existing_tables))
        .map_err(PyValueError::new_err)
}

#[pyfunction]
pub fn backup_stage_uploads(
    py: Python<'_>,
    archive_paths: Vec<String>,
    target_manifest_json: &str,
    staging_dir: &str,
    upload_root: &str,
) -> PyResult<Vec<String>> {
    let arcs: Vec<PathBuf> = archive_paths.into_iter().map(PathBuf::from).collect();
    let manifest = target_manifest_json.to_string();
    let staging = PathBuf::from(staging_dir);
    let root = PathBuf::from(upload_root);
    py.detach(|| stage_uploads_core(&arcs, &manifest, &staging, &root))
        .map_err(PyValueError::new_err)
}

#[pyfunction]
pub fn backup_apply_uploads(
    py: Python<'_>,
    staging_dir: &str,
    upload_root: &str,
    needed: Vec<String>,
) -> PyResult<(usize, usize)> {
    let staging = PathBuf::from(staging_dir);
    let root = PathBuf::from(upload_root);
    py.detach(|| apply_uploads_core(&staging, &root, &needed))
        .map_err(PyValueError::new_err)
}
