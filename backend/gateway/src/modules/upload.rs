use std::path::Path;

use axum::extract::multipart::Field;
use tempfile::NamedTempFile;
use tokio::io::AsyncWriteExt;

use crate::response::ApiError;

fn invalid(e: axum::extract::multipart::MultipartError) -> ApiError {
    ApiError::param_invalid(format!("读取表单失败：{e}"))
}

// 文件以外的字段也受整个上传请求的大小限制，不能直接把它们当作小字符串。
pub(crate) async fn text(mut field: Field<'_>) -> Result<String, ApiError> {
    let mut bytes = Vec::new();
    while let Some(chunk) = field.chunk().await.map_err(invalid)? {
        if bytes.len() + chunk.len() > 64 * 1024 {
            return Err(ApiError::param_invalid("表单文本字段过长"));
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

// 在目标卷上暂存，表单后续字段仍可决定最终路径。解析中断或请求取消时 TempPath 自动清理。
pub(crate) async fn stage(
    mut field: Field<'_>,
    dir: &Path,
    limit: usize,
    too_large: &str,
    mut on_chunk: impl FnMut(&[u8]),
) -> Result<(NamedTempFile, usize), ApiError> {
    let dir = dir.to_owned();
    let io = |e: std::io::Error| ApiError::internal(e.to_string());
    let temp = tokio::task::spawn_blocking(move || {
        std::fs::create_dir_all(&dir)?;
        NamedTempFile::new_in(dir)
    })
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?
    .map_err(io)?;
    let (file, path) = temp.into_parts();
    let mut file = tokio::fs::File::from_std(file);
    let mut size = 0;
    while let Some(chunk) = field.chunk().await.map_err(invalid)? {
        if chunk.len() > limit - size {
            return Err(ApiError::param_invalid(too_large));
        }
        on_chunk(&chunk);
        file.write_all(&chunk).await.map_err(io)?;
        size += chunk.len();
    }
    file.flush().await.map_err(io)?;
    Ok((NamedTempFile::from_parts(file.into_std().await, path), size))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        body::Body,
        extract::{FromRequest, Multipart, Request},
        http::header,
    };
    use futures_util::{stream, StreamExt};

    async fn input(body: Body) -> Multipart {
        let request = Request::builder()
            .header(header::CONTENT_TYPE, "multipart/form-data; boundary=q")
            .body(body)
            .unwrap();
        Multipart::from_request(request, &()).await.unwrap()
    }

    const PART: &str = "--q\r\nContent-Disposition: form-data; name=\"file\"\r\n\r\n0123456789";

    #[tokio::test]
    async fn exact_limit_and_oversized_files_leave_no_temporary_files() {
        let dir = tempfile::tempdir().unwrap();
        for limit in [10, 9] {
            let mut form = input(Body::from(format!("{PART}\r\n--q--\r\n"))).await;
            let field = form.next_field().await.unwrap().unwrap();
            let result = stage(field, dir.path(), limit, "too large", |_| {}).await;
            if limit == 10 {
                let (file, size) = result.unwrap();
                assert_eq!(size, 10);
                assert_eq!(std::fs::read(file.path()).unwrap(), b"0123456789");
            } else {
                assert!(result.is_err());
            }
            assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
        }
    }

    #[tokio::test]
    async fn dropping_an_incomplete_upload_cleans_up() {
        let dir = tempfile::tempdir().unwrap();
        let stream = stream::iter([Ok::<_, std::io::Error>(PART)]).chain(stream::pending());
        let mut form = input(Body::from_stream(stream)).await;
        let field = form.next_field().await.unwrap().unwrap();
        let seen = tokio::sync::Notify::new();
        let mut upload = Box::pin(stage(field, dir.path(), 1024, "too large", |_| {
            seen.notify_one()
        }));
        tokio::select! {
            _ = seen.notified() => {}
            _ = &mut upload => panic!("upload ended without the final boundary"),
            _ = tokio::time::sleep(std::time::Duration::from_secs(5)) => panic!("upload stalled"),
        }
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
        drop(upload);
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }
}
