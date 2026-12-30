//! Only open paths relative to a configured directory descriptor. No symlink traversal.
use crate::{
    auth::AuthUser,
    response::{ok, private_response, ApiError},
    AppState,
};
use axum::{
    body::Body,
    extract::{DefaultBodyLimit, Multipart, Path, Query, State},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use rustix::fs::{open, openat, statat, AtFlags, Dir, FileType, Mode, OFlags};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{fs::File, os::unix::fs::MetadataExt, path::PathBuf, sync::Arc};
use tokio::io::AsyncReadExt;
use tokio_util::io::ReaderStream;
type StateRef = State<Arc<AppState>>;
pub fn router() -> Router<Arc<AppState>> {
    Router::new()
        .route("/platform/files", get(list))
        .route("/platform/files/content", get(content))
        .route(
            "/upload",
            post(upload).layer(DefaultBodyLimit::max(13 * 1024 * 1024)),
        )
}
pub(crate) fn public_router() -> Router<Arc<AppState>> {
    Router::new().route("/uploads/{*path}", get(public))
}
type Volume = (&'static str, &'static str, PathBuf);
fn roots(s: &AppState, include_host: bool) -> Vec<Volume> {
    let mut all = vec![
        ("uploads", "上传文件", s.config.upload_dir.clone()),
        ("sites", "托管站点", s.config.sites_dir.clone()),
    ];
    if !include_host {
        return all;
    }
    if let Ok(name) = std::env::var("FILE_BROWSER_HOST_DIR") {
        let path = PathBuf::from(name);
        if path.is_absolute()
            && path.parent().is_some()
            && path.is_dir()
            && path.canonicalize().is_ok_and(|p| p == path)
        {
            all.push(("host", "宿主机目录", path))
        }
    }
    all
}
#[derive(Deserialize, Default)]
struct Browse {
    #[serde(default)]
    root: String,
    #[serde(default)]
    path: String,
    #[serde(default)]
    preview: bool,
}
fn missing() -> ApiError {
    ApiError::not_found("文件不存在或目录不可访问")
}
fn allowed(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('.')
        && !name.contains(['/', '\\'])
        && !name.chars().any(char::is_control)
}
pub(crate) fn read_at(
    root: &std::path::Path,
    path: &str,
    is_dir: bool,
) -> Result<(File, u64), ApiError> {
    let flags = OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK;
    let mut fd = open(root, flags | OFlags::DIRECTORY, Mode::empty()).map_err(|_| missing())?;
    if !path.is_empty() {
        let mut parts = path.split('/').peekable();
        while let Some(seg) = parts.next() {
            if !allowed(seg) {
                return Err(missing());
            }
            let mode = if parts.peek().is_some() || is_dir {
                flags | OFlags::DIRECTORY
            } else {
                flags
            };
            fd = openat(&fd, seg, mode, Mode::empty()).map_err(|_| missing())?;
        }
    }
    let file = File::from(fd);
    let meta = file.metadata().map_err(|_| missing())?;
    if if is_dir {
        !meta.is_dir()
    } else {
        !meta.is_file() || meta.nlink() != 1
    } {
        return Err(missing());
    }
    Ok((file, meta.len()))
}
fn select<'a>(volumes: &'a [Volume], q: &Browse) -> Result<&'a std::path::Path, ApiError> {
    let id = if q.root.is_empty() {
        "uploads"
    } else {
        &q.root
    };
    if id == "uploads" && q.path.split('/').next() == Some("proctor") {
        return Err(missing());
    }
    volumes
        .iter()
        .find(|r| r.0 == id)
        .map(|r| r.2.as_path())
        .ok_or_else(missing)
}
async fn list(
    _: AuthUser,
    State(s): StateRef,
    Query(q): Query<Browse>,
) -> Result<Response, ApiError> {
    tokio::task::spawn_blocking(move || {
        let available = roots(&s, true);
        let (file, _) = read_at(select(&available, &q)?, &q.path, true)?;
        let volumes = available
            .into_iter()
            .map(|(id, name, _)| json!({"id":id,"name":name}))
            .collect::<Vec<_>>();
        let mut entries = vec![];
        let mut limited = false;
        for item in Dir::read_from(&file).map_err(|_| missing())? {
            let item = item.map_err(|_| missing())?;
            let Ok(name) = item.file_name().to_str() else {
                continue;
            };
            if !allowed(name)
                || (name == "proctor"
                    && q.path.is_empty()
                    && (q.root == "uploads" || q.root.is_empty()))
            {
                continue;
            }
            let Ok(m) = statat(&file, name, AtFlags::SYMLINK_NOFOLLOW) else {
                continue;
            };
            let dir = match FileType::from_raw_mode(m.st_mode) {
                FileType::Directory => true,
                FileType::RegularFile if m.st_nlink == 1 => false,
                _ => continue,
            };
            if entries.len() >= 10000 {
                limited = true;
                break;
            }
            entries.push(json!({"name":name,"dir":dir,"size":m.st_size,"modified":m.st_mtime}));
        }
        Ok(private_response(
            json!({"roots":volumes,"entries":entries,"limited":limited}),
        ))
    })
    .await
    .map_err(|_| ApiError::internal("读取目录失败"))?
}
async fn public(State(s): StateRef, Path(path): Path<String>) -> Result<Response, ApiError> {
    serve(
        s,
        Browse {
            path,
            ..Browse::default()
        },
        true,
    )
    .await
}
async fn content(
    _: AuthUser,
    State(s): StateRef,
    Query(q): Query<Browse>,
) -> Result<Response, ApiError> {
    serve(s, q, false).await
}
async fn serve(s: Arc<AppState>, q: Browse, public: bool) -> Result<Response, ApiError> {
    let preview = q.preview;
    let (file, size, path) = tokio::task::spawn_blocking(move || {
        let available = roots(&s, !public && q.root == "host");
        let (file, size) = read_at(select(&available, &q)?, &q.path, false)?;
        Ok::<_, ApiError>((file, size, q.path))
    })
    .await
    .map_err(|_| ApiError::internal("读取文件失败"))??;
    let name = path.rsplit('/').next().unwrap_or_default();
    let mime = mime_guess::from_path(name).first_or_octet_stream();
    let image = matches!(
        mime.essence_str(),
        "image/jpeg" | "image/png" | "image/webp" | "image/gif" | "image/x-icon"
    );
    let inline = public || preview;
    if preview && size > if image { 12 * 1024 * 1024 } else { 256 * 1024 } {
        return Err(ApiError::param_invalid("文件过大，请下载查看"));
    }
    // A file may grow after validation. Bound the stream to the checked length.
    let stream = tokio::fs::File::from_std(file).take(size);
    let capacity = size.clamp(4096, 64 * 1024) as usize;
    let mut res = Body::from_stream(ReaderStream::with_capacity(stream, capacity)).into_response();
    let h = res.headers_mut();
    let encoded = percent_encoding::utf8_percent_encode(name, percent_encoding::NON_ALPHANUMERIC);
    let disp = if inline { "inline" } else { "attachment" };
    h.insert(
        "content-disposition",
        format!("{disp}; filename*=UTF-8''{encoded}")
            .parse()
            .map_err(|_| missing())?,
    );
    h.insert("content-length", size.into());
    h.insert(
        "content-type",
        if image || public {
            mime.essence_str()
        } else if inline {
            "text/plain; charset=utf-8"
        } else {
            "application/octet-stream"
        }
        .parse()
        .map_err(|_| missing())?,
    );
    h.insert(
        "content-security-policy",
        "default-src 'none'; sandbox".parse().unwrap(),
    );
    h.insert("x-content-type-options", "nosniff".parse().unwrap());
    if !public {
        h.insert("cache-control", "private, no-store".parse().unwrap());
    }
    Ok(res)
}

async fn upload(
    _: AuthUser,
    State(s): StateRef,
    mut form: Multipart,
) -> Result<Json<Value>, ApiError> {
    let invalid = || ApiError::param_invalid("请检查上传场景、格式和文件大小");
    let (mut scene, mut ext, mut input) = (String::new(), String::new(), None);
    while let Some(field) = form.next_field().await.map_err(|_| invalid())? {
        match field.name() {
            Some("scene") => scene = crate::modules::upload::text(field).await?,
            Some("file") => {
                ext = field
                    .file_name()
                    .unwrap_or_default()
                    .rsplit_once('.')
                    .map(|v| v.1.to_lowercase())
                    .ok_or_else(invalid)?;
                if input.is_some() {
                    return Err(invalid());
                }
                input = Some(
                    crate::modules::upload::stage(
                        field,
                        &std::env::temp_dir(),
                        12 * 1024 * 1024,
                        "文件超出上传限制",
                        |_| {},
                    )
                    .await?,
                );
            }
            _ => {}
        }
    }
    let (file, size) = input.ok_or_else(invalid)?;
    let (folder, kb): (&str, usize) = match scene.as_str() {
        "blog_cover" => ("blog", 5120),
        "blog_image" => ("blog", 10240),
        "share_image" => ("share", 10240),
        "site_background" => ("site", 12288),
        "site_icon" => ("site/icon", 200),
        "beian_icon" => ("beian", 200),
        _ => return Err(invalid()),
    };
    let settings = crate::operations::runtime_values(&s).await?;
    let total_limit = settings["upload_max_size_mb"]
        .as_u64()
        .unwrap_or(12)
        .clamp(1, 200) as usize;
    let edge = settings["image_max_edge"]
        .as_u64()
        .unwrap_or(1920)
        .clamp(320, 4096) as u32;
    let quality = settings["image_quality"]
        .as_u64()
        .unwrap_or(80)
        .clamp(40, 95) as u8;
    if size == 0 || size > (kb * 1024).min(total_limit * 1024 * 1024) {
        return Err(invalid());
    }
    let raw = kb == 200;
    let dir = if raw {
        folder.to_owned()
    } else {
        format!("{folder}/{}", chrono::Utc::now().format("%Y/%m"))
    };
    // Hold the permit until decoding finishes, even if the client disconnects.
    static DECODERS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);
    let permit = DECODERS
        .acquire()
        .await
        .map_err(|_| ApiError::internal("图片处理服务不可用"))?;
    let (data, thumb, quality, ext) = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        let bytes =
            std::fs::read(file.path()).map_err(|_| ApiError::internal("无法读取上传文件"))?;
        if raw && ext == "svg" {
            return qingci_accel::svg::sanitize_svg_core(&bytes)
                .map(|v| (v, None, None, ext))
                .map_err(|_| invalid());
        }
        let fmt = image::guess_format(&bytes).map_err(|_| invalid())?;
        if !fmt.extensions_str().contains(&ext.as_str()) {
            return Err(invalid());
        }
        if raw {
            if ext != "png" && !(scene == "site_icon" && ext == "ico") {
                return Err(invalid());
            }
            let mut reader =
                image::ImageReader::with_format(std::io::Cursor::new(bytes.as_slice()), fmt);
            let mut limits = image::Limits::default();
            limits.max_alloc = Some(128 * 1024 * 1024);
            reader.limits(limits);
            reader.decode().map_err(|_| invalid())?;
            return Ok((bytes, None, None, ext));
        }
        if !(matches!(ext.as_str(), "jpg" | "jpeg" | "webp" | "png")
            || (scene == "blog_image" && ext == "gif"))
        {
            return Err(invalid());
        }
        let bg = folder == "site";
        let (edge, quality) = if bg { (2560, 82) } else { (edge, quality) };
        if let Some((data, thumb, q)) =
            qingci_accel::image_ops::process_animation(&bytes, edge, quality, !bg)
                .map_err(|_| invalid())?
        {
            return Ok((data, thumb, Some(q), String::from("webp")));
        }
        let (d, t, q) = qingci_accel::image_ops::process_static_image_core(
            &bytes,
            edge,
            &[quality],
            None,
            (!bg).then_some(400),
            64000000,
        )
        .map_err(|_| invalid())?;
        Ok((d, t, Some(q), String::from("webp")))
    })
    .await
    .map_err(|_| ApiError::internal("图片处理失败"))??;
    let name = crate::crypto::random_code(32);
    let path = s.config.upload_dir.join(&dir);
    let ioerr = |e: std::io::Error| ApiError::internal(e.to_string());
    tokio::fs::create_dir_all(&path).await.map_err(ioerr)?;
    let url = format!("/uploads/{dir}/{name}.{ext}");
    tokio::fs::write(path.join(format!("{name}.{ext}")), &data)
        .await
        .map_err(ioerr)?;
    let thumb_url = if let Some(buf) = thumb {
        let filename = format!("{name}_thumb.webp");
        tokio::fs::write(path.join(&filename), buf)
            .await
            .map_err(ioerr)?;
        Some(format!("/uploads/{dir}/{filename}"))
    } else {
        None
    };
    Ok(ok(
        json!({"url":url,"size":data.len(),"thumb_url":thumb_url,"quality":quality,"mime":mime_guess::from_ext(&ext).first_or_octet_stream().essence_str()}),
    ))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn confined() {
        let tmp = tempfile::tempdir().unwrap();
        let d = tmp.path();
        std::fs::create_dir(d.join("sub")).unwrap();
        std::fs::write(d.join("sub/a"), "abc").unwrap();
        std::os::unix::fs::symlink("sub", d.join("link")).unwrap();
        std::os::unix::fs::symlink("sub/a", d.join("file")).unwrap();
        assert!(read_at(d, "sub/a", false).is_ok());
        for p in [
            "..",
            "/",
            "sub/../sub/a",
            "file",
            "link/a",
            "sub//a",
            ".env",
            "sub\\a",
        ] {
            assert!(read_at(d, p, false).is_err())
        }
        assert!(read_at(d, "link", true).is_err());
    }
}
