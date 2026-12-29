//! Archive and rollback handlers share a single switch-and-commit path.
use axum::{
    extract::{Multipart, Path as AxumPath, State},
    Json,
};
use chrono::Utc;
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};
use tempfile::TempDir;

use super::{
    archive::{Extracted, Format},
    blocking, commit, internal, load_publishable_site, load_site, release_dir, site_lock,
    site_to_json,
    tree::{copy_tree, stats, switch_tree},
    SiteRow, MAX_ARCHIVE_BYTES,
};
use crate::{
    auth::AuthUser,
    modules::upload,
    response::{ok, ApiError},
    AppState,
};

const RETAIN: usize = 5;

pub(super) async fn deploy_archive(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<i64>,
    mut multipart: Multipart,
) -> Result<Json<Value>, ApiError> {
    load_publishable_site(&state, id).await?;
    let mut filename = String::new();
    let mut archive = None;
    let mut merge = false;
    let mut strip_root = true;

    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| ApiError::param_invalid(format!("解析表单失败：{e}")))?
    {
        match field.name().unwrap_or("") {
            "file" => {
                filename = field.file_name().unwrap_or("site.zip").to_ascii_lowercase();
                let (file, _) = upload::stage(
                    field,
                    &state.config.sites_dir,
                    MAX_ARCHIVE_BYTES,
                    "压缩包不能超过 200 MB",
                    |_| {},
                )
                .await?;
                archive = Some(file);
            }
            "mode" => {
                let m = upload::text(field).await?.trim().to_string();
                if m == "merge" || m == "replace" {
                    merge = m == "merge";
                }
            }
            "strip_root" => {
                let v = upload::text(field).await?.trim().to_ascii_lowercase();
                strip_root = !matches!(v.as_str(), "0" | "false" | "no");
            }
            _ => {}
        }
    }

    let Some(archive) = archive else {
        return Err(ApiError::param_invalid(
            "请上传 .zip 或 .tar.gz 压缩包（字段名 file）",
        ));
    };

    let format = Format::from_name(&filename)?;
    let root = state.config.sites_dir.clone();
    let (stage, extracted) = blocking(move || {
        let stage = staging(&root)?;
        let extracted = Extracted::unpack(archive, format, &stage.path().join("site"), strip_root)?;
        Ok((stage, extracted))
    })
    .await?;
    // No lock during a potentially slow upload. Re-read settings when taking the write lock.
    let row = commit(async move {
        let _guard = site_lock(id).lock().await;
        let row = load_publishable_site(&state, id).await?;
        activate(&state, row, stage, extracted.root, merge).await
    })
    .await?;
    Ok(ok(
        json!({"site":site_to_json(row),"unpacked_files":extracted.files,"unpacked_bytes":extracted.bytes}),
    ))
}

fn versions(dir: &Path) -> std::io::Result<Vec<i64>> {
    let mut keys = Vec::new();
    if dir.try_exists()? {
        for entry in std::fs::read_dir(dir)? {
            let entry = entry?;
            if entry.file_type()?.is_dir() {
                if let Ok(key) = entry.file_name().to_string_lossy().parse::<i64>() {
                    keys.push(key);
                }
            }
        }
    }
    keys.sort_unstable_by(|a, b| b.cmp(a));
    Ok(keys)
}

pub(super) async fn list_releases(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<i64>,
) -> Result<Json<Value>, ApiError> {
    let _guard = site_lock(id).lock().await;
    let site = load_site(&state, id).await?;
    let dir = release_dir(&state, id);

    let items = blocking(move || {
        versions(&dir)
            .map_err(internal)?
            .into_iter()
            .take(RETAIN)
            .map(|key| {
                let stats = stats(&dir.join(key.to_string())).map_err(internal)?;
                Ok(json!({"version":key,"file_count":stats.files,"total_bytes":stats.bytes}))
            })
            .collect::<Result<Vec<_>, ApiError>>()
    })
    .await?;
    Ok(ok(json!({"site":site_to_json(site),"items":items})))
}

pub(super) async fn restore_release(
    _user: AuthUser,
    State(state): State<Arc<AppState>>,
    AxumPath((id, version)): AxumPath<(i64, i64)>,
) -> Result<Json<Value>, ApiError> {
    commit(async move {
        let _guard = site_lock(id).lock().await;
        let row = load_publishable_site(&state, id).await?;
        let source = release_dir(&state, id).join(version.to_string());
        let root = state.config.sites_dir.clone();
        let stage = blocking(move || {
            if version <= 0 || !source.is_dir() || source.is_symlink() {
                return Err(ApiError::not_found("此版本不存在或已清理"));
            }
            let stage = staging(&root)?;
            copy_tree(&source, &stage.path().join("site")).map_err(internal)?;
            Ok(stage)
        })
        .await?;
        let path = stage.path().join("site");
        let row = activate(&state, row, stage, path, false).await?;
        Ok(ok(site_to_json(row)))
    })
    .await
}

// Private parent is removed on cancellation. Only its regular, Nginx-readable child goes live.
fn staging(root: &Path) -> Result<TempDir, ApiError> {
    let stage = tempfile::Builder::new()
        .prefix(".staging-")
        .tempdir_in(root)
        .map_err(internal)?;
    fs::create_dir(stage.path().join("site")).map_err(internal)?;
    Ok(stage)
}

async fn activate(
    state: &AppState,
    mut row: SiteRow,
    stage: TempDir,
    incoming: PathBuf,
    merge: bool,
) -> Result<SiteRow, ApiError> {
    let live = state.config.sites_dir.join(&row.slug);
    let history = release_dir(state, row.id);
    let (change, counts) = blocking(move || {
        fs::create_dir_all(&history).map_err(internal)?;
        let ready = if merge && live.try_exists().map_err(internal)? {
            let merged = stage.path().join("merged");
            fs::create_dir(&merged).map_err(internal)?;
            copy_tree(&live, &merged).map_err(internal)?;
            copy_tree(&incoming, &merged).map_err(internal)?;
            merged
        } else {
            incoming
        };
        let counts = stats(&ready).map_err(internal)?;
        if counts.files == 0 {
            return Err(ApiError::param_invalid("不能发布空目录"));
        }
        // Keep monotonically increasing keys for back-to-back commits and clock adjustments.
        let newest = versions(&history)
            .map_err(internal)?
            .first()
            .copied()
            .unwrap_or_default();
        let version = Utc::now().timestamp_millis().max(
            newest
                .checked_add(1)
                .ok_or_else(|| ApiError::internal("版本号已满"))?,
        );
        let change =
            switch_tree(ready, live, history.join(version.to_string())).map_err(internal)?;
        drop(stage);
        Ok((change, counts))
    })
    .await?;
    if let Err(err) = row.save_stats(state, counts).await {
        blocking(move || change.undo().map_err(internal)).await?;
        return Err(err);
    }
    let history = release_dir(state, row.id);
    blocking(move || {
        change.finish();
        if let Err(e) = trim_versions(&history) {
            tracing::warn!("清理历史版本失败: {e}");
        }
        Ok(())
    })
    .await?;
    Ok(row)
}

fn trim_versions(history: &Path) -> std::io::Result<()> {
    for key in versions(history)?.into_iter().skip(RETAIN) {
        fs::remove_dir_all(history.join(key.to_string()))?;
    }
    Ok(())
}
