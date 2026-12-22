use std::collections::HashMap;
use std::net::Ipv4Addr;
use std::str::FromStr;
use std::sync::{Arc, Mutex, OnceLock};

use pyo3::prelude::*;

const HEADER_INFO_LENGTH: usize = 256;
const VECTOR_INDEX_COLS: usize = 256;
const VECTOR_INDEX_SIZE: usize = 8;
const IPV4_INDEX_SIZE: usize = 14;
const NONE_MARKERS: &[&str] = &["0", "", "内网IP", "保留IP", "Reserved"];

type FileCache = Mutex<HashMap<String, Option<Arc<Vec<u8>>>>>;

fn cache() -> &'static FileCache {
    static CACHE: OnceLock<FileCache> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn read_u16_le(buf: &[u8], offset: usize) -> Option<u16> {
    let bytes: [u8; 2] = buf.get(offset..offset + 2)?.try_into().ok()?;
    Some(u16::from_le_bytes(bytes))
}

fn read_u32_le(buf: &[u8], offset: usize) -> Option<u32> {
    let bytes: [u8; 4] = buf.get(offset..offset + 4)?.try_into().ok()?;
    Some(u32::from_le_bytes(bytes))
}

/// 在已加载的 IPv4 XDB content-buffer 中执行二分查找（兼容 v2 / v3 小端索引）。
pub(crate) fn search_xdb_buffer(buffer: &[u8], ip: &str) -> Option<String> {
    let addr = Ipv4Addr::from_str(ip.trim()).ok()?;
    let octets = addr.octets();
    let ip_u32 = u32::from_be_bytes(octets);

    let vec_offset = HEADER_INFO_LENGTH
        + (usize::from(octets[0]) * VECTOR_INDEX_COLS + usize::from(octets[1])) * VECTOR_INDEX_SIZE;
    let s_ptr = read_u32_le(buffer, vec_offset)? as usize;
    let e_ptr = read_u32_le(buffer, vec_offset + 4)? as usize;

    if s_ptr == 0
        || e_ptr == 0
        || e_ptr < s_ptr
        || e_ptr.checked_add(IPV4_INDEX_SIZE)? > buffer.len()
    {
        return None;
    }

    let mut low = 0usize;
    let mut high = (e_ptr - s_ptr) / IPV4_INDEX_SIZE;
    while low <= high {
        let mid = low + (high - low) / 2;
        let ptr = s_ptr + mid * IPV4_INDEX_SIZE;

        let start_ip = read_u32_le(buffer, ptr)?;
        let end_ip = read_u32_le(buffer, ptr + 4)?;

        if ip_u32 < start_ip {
            if mid == 0 {
                break;
            }
            high = mid - 1;
        } else if ip_u32 > end_ip {
            low = mid + 1;
        } else {
            let d_len = usize::from(read_u16_le(buffer, ptr + 8)?);
            let d_ptr = read_u32_le(buffer, ptr + 10)? as usize;
            if d_len == 0 {
                return None;
            }
            let raw = buffer.get(d_ptr..d_ptr.checked_add(d_len)?)?;
            return std::str::from_utf8(raw).ok().map(str::to_string);
        }
    }
    None
}

/// 从 `国家|省份|城市|区县|ISP` 字符串中提取首个有效省份/城市级归属地。
pub(crate) fn extract_province(raw: &str) -> Option<String> {
    for candidate in raw.split('|').skip(1).take(3) {
        if !candidate.is_empty() && !NONE_MARKERS.contains(&candidate) {
            return Some(candidate.to_string());
        }
    }
    None
}

pub(crate) fn resolve_region_buffer(buffer: &[u8], ip: &str) -> Option<String> {
    search_xdb_buffer(buffer, ip).and_then(|raw| extract_province(&raw))
}

pub(crate) fn resolve_region_from_file(path: &str, ip: &str) -> Option<String> {
    let cached = {
        let guard = cache().lock().ok()?;
        guard.get(path).cloned()
    };

    let buffer = match cached {
        Some(entry) => entry,
        None => {
            let loaded = std::fs::read(path).ok().map(Arc::new);
            if let Ok(mut guard) = cache().lock() {
                guard.insert(path.to_string(), loaded.clone());
            }
            loaded
        }
    }?;

    resolve_region_buffer(&buffer, ip)
}

#[pyfunction]
pub fn ip2region_resolve_buffer(buffer: &[u8], ip: &str) -> Option<String> {
    resolve_region_buffer(buffer, ip)
}

#[pyfunction]
pub fn ip2region_resolve_file(py: Python<'_>, path: &str, ip: &str) -> Option<String> {
    let path_owned = path.to_string();
    let ip_owned = ip.to_string();
    py.detach(|| resolve_region_from_file(&path_owned, &ip_owned))
}

#[pyfunction]
pub fn ip2region_clear_cache() {
    if let Ok(mut guard) = cache().lock() {
        guard.clear();
    }
}
