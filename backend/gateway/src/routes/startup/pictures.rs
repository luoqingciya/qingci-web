//! One derived mobile background per site. No client-selected paths, sizes or URLs.
use super::*;
use image::{codecs::avif::AvifEncoder, ImageEncoder};
use std::io::{BufReader, Read};
pub(super) fn site_path(url: &str) -> Option<&str> {
    let path = url.strip_prefix("/uploads/")?;
    let mut parts = path.split('/');
    if parts.next()? != "site" {
        return None;
    }
    for digits in [4, 2] {
        let part = parts.next()?;
        if part.len() != digits || !part.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
    }
    let key = parts.next()?.strip_suffix(".webp")?;
    (parts.next().is_none()
        && key.len() == 32
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'))
    .then_some(path)
}
pub(super) struct Snapshot {
    path: String,
    epoch: u64,
    generated: Instant,
    output: Option<Variants>,
}
impl Snapshot {
    pub(super) fn bytes(&self) -> usize {
        self.output.as_ref().map_or(0, Variants::bytes)
    }
}
#[derive(Clone)]
pub(super) struct Variants {
    webp: Bytes,
    avif: Option<Bytes>,
}
impl Variants {
    pub(super) fn bytes(&self) -> usize {
        self.webp.len() + self.avif.as_ref().map_or(0, Bytes::len)
    }
    pub(super) fn select(&self, avif: bool) -> (&'static str, Bytes) {
        if let Some(data) = self
            .avif
            .as_ref()
            .filter(|a| avif && a.len() < self.webp.len())
        {
            return ("image/avif", data.clone());
        }
        ("image/webp", self.webp.clone())
    }
}
fn render(root: &std::path::Path, path: String) -> Option<Variants> {
    let (file, size) = crate::files::read_at(root, &path, false).ok()?;
    if size > 12 * 1024 * 1024 {
        return None;
    }
    let mut data = Vec::new();
    BufReader::new(file)
        .take(size)
        .read_to_end(&mut data)
        .ok()?;
    if data.get(12..16) == Some(b"VP8X") && data.get(20)? & 2 != 0 {
        return None;
    }
    let mut input =
        image::ImageReader::with_format(std::io::Cursor::new(&data), image::ImageFormat::WebP);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(96 * 1024 * 1024);
    input.limits(limits);
    let original = input.decode().ok()?;
    let small = if original.width().max(original.height()) > 960 {
        original.thumbnail(960, 960)
    } else {
        original
    };
    let rgba = small.into_rgba8();
    let mut webp = webp_bytes(&rgba)?;
    if data.len() < webp.len() {
        webp = data
    }
    let mut buf = Vec::new();
    let avif = AvifEncoder::new_with_speed_quality(&mut buf, 9, 60)
        .write_image(
            &rgba,
            rgba.width(),
            rgba.height(),
            image::ExtendedColorType::Rgba8,
        )
        .ok()
        .filter(|_| buf.len() < webp.len())
        .map(|_| Bytes::from(buf));
    if webp.len() > 2 * 1024 * 1024 {
        return None;
    }
    Some(Variants {
        webp: webp.into(),
        avif,
    })
}
fn webp_bytes(rgba: &image::RgbaImage) -> Option<Vec<u8>> {
    let data = webp::Encoder::from_rgba(rgba, rgba.width(), rgba.height())
        .encode_simple(false, 74.0)
        .ok()?;
    Some(data.to_vec())
}
pub(super) async fn prepare(
    s: &Arc<AppState>,
    path: &str,
    epoch: u64,
) -> Result<Variants, ApiError> {
    let mut slot = s.startup.pictures.clone().lock_owned().await;
    let unavailable = || ApiError::not_found("请使用原始背景图");
    if let Some(item) = slot.as_ref().filter(|i| {
        i.path == path
            && i.epoch == epoch
            && (i.output.is_some() || i.generated.elapsed() < Duration::from_secs(60))
    }) {
        return item.output.clone().ok_or_else(unavailable);
    }
    let root = s.config.upload_dir.clone();
    let key = path.to_owned();
    // The blocking job owns the lock so an aborted HTTP request cannot start another encoder.
    tokio::task::spawn_blocking(move || {
        let output = render(&root, key.clone());
        *slot = Some(Snapshot {
            path: key,
            epoch,
            generated: Instant::now(),
            output: output.clone(),
        });
        output
    })
    .await
    .ok()
    .flatten()
    .ok_or_else(unavailable)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn allow_only_managed_backgrounds() {
        let name = "x".repeat(32);
        assert!(site_path(&format!("/uploads/site/2026/12/{name}.webp")).is_some());
        for part in ["site/../../", "proctor/2026/12/", "site/2026/12/../"] {
            assert!(site_path(&format!("/uploads/{part}{name}.webp")).is_none());
        }
    }
}
