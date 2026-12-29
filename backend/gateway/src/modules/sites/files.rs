//! File edits retain a private undo copy until the site's metadata is persisted.
use super::{
    blocking, commit, internal, load_publishable_site, load_site,
    paths::{checked_path, sanitize_rel_path},
    site_lock,
    tree::stats,
    SiteStats, MAX_SITE_FILE_BYTES,
};
use crate::{
    auth::AuthUser,
    modules::upload,
    response::{ok, ApiError},
    AppState,
};
use axum::{
    extract::{Multipart, Path as AxumPath, Query, State},
    Json,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    fs, io,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    sync::Arc,
};
use tempfile::{NamedTempFile, TempDir};

#[derive(Debug, Deserialize, Default)]
pub(super) struct FilePathQuery {
    path: Option<String>,
}

#[derive(Serialize)]
struct FileEntry {
    name: String,
    path: String,
    is_dir: bool,
    size: u64,
}

pub(super) async fn list_site_files(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<i64>,
    Query(q): Query<FilePathQuery>,
) -> Result<Json<Value>, ApiError> {
    let row = load_site(&state, id).await?;
    let site_dir = state.config.sites_dir.join(&row.slug);
    let rel = match q
        .path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "/")
    {
        Some(p) => sanitize_rel_path(p).ok_or_else(|| ApiError::param_invalid("路径无效"))?,
        None => PathBuf::new(),
    };

    let items = blocking(move || {
        let target = checked_path(&site_dir, &rel)?;
        let mut entries = Vec::new();
        if target.try_exists().map_err(internal)? {
            for entry in fs::read_dir(&target).map_err(internal)? {
                let entry = entry.map_err(internal)?;
                let Ok(meta) = entry.metadata() else {
                    continue;
                };
                entries.push(FileEntry {
                    name: entry.file_name().to_string_lossy().into_owned(),
                    path: rel.join(entry.file_name()).to_string_lossy().into_owned(),
                    is_dir: meta.is_dir(),
                    size: if meta.is_dir() { 0 } else { meta.len() },
                });
            }
            entries.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then_with(|| a.name.cmp(&b.name)));
        }
        Ok(json!({"path":rel.to_string_lossy(),"entries":entries}))
    })
    .await?;
    Ok(ok(items))
}

pub(super) async fn upload_single_file(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<i64>,
    mut multipart: Multipart,
) -> Result<Json<Value>, ApiError> {
    load_publishable_site(&state, id).await?;
    let mut rel_dir = String::new();
    let mut file_name = String::new();
    let mut staged = None;

    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| ApiError::param_invalid(e.to_string()))?
    {
        match field.name().unwrap_or("") {
            "path" => rel_dir = upload::text(field).await?,
            "file" => {
                file_name = field.file_name().unwrap_or("").to_string();
                let (file, _) = upload::stage(
                    field,
                    &state.config.sites_dir,
                    MAX_SITE_FILE_BYTES,
                    "单个文件不能超过 50 MB",
                    |_| {},
                )
                .await?;
                staged = Some(file);
            }
            _ => {}
        }
    }
    let Some(file) = staged else {
        return Err(ApiError::param_invalid("请选择要上传的文件"));
    };
    let joined = if rel_dir.trim().is_empty() {
        file_name
    } else {
        format!("{}/{file_name}", rel_dir.trim().trim_matches('/'))
    };
    let rel = sanitize_rel_path(&joined).ok_or_else(|| ApiError::param_invalid("文件路径无效"))?;

    let stats = edit(state, id, rel.clone(), Edit::Upload(file)).await?;
    Ok(ok(
        json!({"path":rel.to_string_lossy(),"file_count":stats.files,"total_bytes":stats.bytes}),
    ))
}

pub(super) async fn delete_site_file(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<i64>,
    Query(q): Query<FilePathQuery>,
) -> Result<Json<Value>, ApiError> {
    let rel_str = q.path.unwrap_or_default();
    let rel = sanitize_rel_path(&rel_str).ok_or_else(|| ApiError::param_invalid("路径无效"))?;

    let stats = edit(state, id, rel, Edit::Delete).await?;
    Ok(ok(
        json!({"deleted":rel_str,"file_count":stats.files,"total_bytes":stats.bytes}),
    ))
}

enum Edit {
    Upload(NamedTempFile),
    Delete,
}

async fn edit(
    state: Arc<AppState>,
    id: i64,
    rel: PathBuf,
    edit: Edit,
) -> Result<SiteStats, ApiError> {
    commit(async move {
        let _guard = site_lock(id).lock().await;
        let mut row = match edit {
            Edit::Upload(_) => load_publishable_site(&state, id).await?,
            Edit::Delete => load_site(&state, id).await?,
        };
        let root = state.config.sites_dir.clone();
        let site = root.join(&row.slug);
        let (pending, counts) = blocking(move || {
            let pending =
                PendingEdit::apply(edit, &root, checked_path(&site, &rel)?).map_err(internal)?;
            match stats(&site) {
                Ok(counts) => Ok((pending, counts)),
                Err(e) => {
                    pending.undo().map_err(internal)?;
                    Err(internal(e))
                }
            }
        })
        .await?;
        if let Err(err) = row.save_stats(&state, counts).await {
            blocking(move || pending.undo().map_err(internal)).await?;
            return Err(err);
        }
        // Deleting a directory can unlink thousands of files.
        blocking(move || {
            drop(pending);
            Ok(counts)
        })
        .await
    })
    .await
}

struct PendingEdit {
    staging: TempDir,
    target: PathBuf,
    new_file: bool,
}

impl PendingEdit {
    fn apply(edit: Edit, root: &Path, target: PathBuf) -> io::Result<Self> {
        let staging = tempfile::Builder::new().prefix(".edit-").tempdir_in(root)?;
        let backup = staging.path().join("old");
        let mut new_file = false;
        match edit {
            Edit::Upload(file) => {
                if let Some(parent) = target.parent() {
                    fs::create_dir_all(parent)?;
                }
                // Keep the original inode until persist atomically replaces the public file.
                let mode = match fs::symlink_metadata(&target) {
                    Ok(meta) if meta.is_file() => {
                        if fs::hard_link(&target, &backup).is_err() {
                            fs::copy(&target, &backup)?;
                        }
                        meta.permissions().mode() & 0o777
                    }
                    Ok(_) => return Err(io::Error::other("目标不是普通文件")),
                    Err(e) if e.kind() == io::ErrorKind::NotFound => {
                        new_file = true;
                        0o644
                    }
                    Err(e) => return Err(e),
                };
                file.as_file()
                    .set_permissions(fs::Permissions::from_mode(mode))?;
                file.persist(&target)?;
            }
            Edit::Delete => {
                if let Err(e) = fs::rename(&target, &backup) {
                    if e.kind() != io::ErrorKind::NotFound {
                        return Err(e);
                    }
                }
            }
        }
        Ok(Self {
            staging,
            target,
            new_file,
        })
    }

    fn undo(self) -> io::Result<()> {
        if self.new_file {
            return fs::remove_file(self.target);
        }
        let backup = self.staging.path().join("old");
        if let Err(e) = fs::rename(&backup, self.target) {
            // Only a repeat delete has no predecessor. Never discard an existing
            // backup if the destination directory disappeared during the edit.
            if e.kind() == io::ErrorKind::NotFound && matches!(backup.try_exists(), Ok(false)) {
                return Ok(());
            }
            let kept = self.staging.keep();
            tracing::error!("文件还原失败，保留临时目录 {}", kept.display());
            return Err(e);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn undo_handles_new_overwritten_and_deleted_entries() {
        let root = tempfile::tempdir().unwrap();
        let live = root.path().join("site");
        let path = live.join("assets/app.js");
        let stage = || {
            let file = NamedTempFile::new_in(root.path()).unwrap();
            fs::write(file.path(), b"next").unwrap();
            PendingEdit::apply(Edit::Upload(file), root.path(), path.clone()).unwrap()
        };
        let change = stage();
        assert_eq!(stats(&live).unwrap(), SiteStats { files: 1, bytes: 4 });
        change.undo().unwrap();
        assert!(!path.exists());
        fs::write(&path, b"old").unwrap();
        let change = stage();
        assert_eq!(fs::read(&path).unwrap(), b"next");
        change.undo().unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"old");
        let change = PendingEdit::apply(Edit::Delete, root.path(), live.join("assets")).unwrap();
        assert!(!path.exists());
        change.undo().unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"old");
    }
}
