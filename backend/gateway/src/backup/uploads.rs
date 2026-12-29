//! Stage files on the uploads volume. Keep the old tree until the database
//! transaction commits, including when this directory is a Docker mount point.
use super::*;
use std::{
    fs,
    path::{Path, PathBuf},
};
use tempfile::TempDir;

const RESTORE_PREFIX: &str = ".qc-restore-";

// A stopped restore can leave both the old files and the incoming snapshot
// here. Do not archive that mixed tree or rotate away the last usable backup.
pub(super) fn ensure_ready(root: &Path) -> Result<()> {
    let entries = match fs::read_dir(root) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(io(e)),
    };
    for entry in entries {
        if entry
            .map_err(io)?
            .file_name()
            .to_string_lossy()
            .starts_with(RESTORE_PREFIX)
        {
            return Err(bad("发现上次未清理的恢复目录，请检查后重试"));
        }
    }
    Ok(())
}

pub(super) struct Replacement {
    root: PathBuf,
    scratch: Option<TempDir>,
    moves: Vec<(PathBuf, PathBuf)>,
    counts: (usize, usize),
}
fn entries(dir: &Path) -> Result<Vec<PathBuf>> {
    fs::read_dir(dir)
        .map_err(io)?
        .map(|e| e.map(|e| e.path()).map_err(io))
        .collect()
}
fn count_extras(path: &Path, root: &Path, needed: &[String]) -> Result<usize> {
    let meta = path.symlink_metadata().map_err(io)?;
    if meta.is_file() {
        let name = path.strip_prefix(root).map_err(io)?.to_string_lossy();
        return Ok(usize::from(
            needed.binary_search_by(|n| n.as_str().cmp(&name)).is_err(),
        ));
    }
    if !meta.is_dir() {
        return Err(bad("上传目录包含符号链接或特殊文件，已停止恢复"));
    }
    let mut count = 0;
    for child in entries(path)? {
        count += count_extras(&child, root, needed)?;
    }
    Ok(count)
}
impl Replacement {
    pub fn stage(root: PathBuf, archives: &[PathBuf], manifest: &str) -> Result<Self> {
        fs::create_dir_all(&root).map_err(io)?;
        if !root.symlink_metadata().map_err(io)?.is_dir() {
            return Err(bad("上传目录无效"));
        }
        let root = root.canonicalize().map_err(io)?;
        if root.parent().is_none() {
            return Err(bad("上传目录无效"));
        }
        ensure_ready(&root)?;
        let scratch = tempfile::Builder::new()
            .prefix(RESTORE_PREFIX)
            .tempdir_in(&root)
            .map_err(io)?;
        let incoming = scratch.path().join("incoming");
        let needed = qingci_accel::backup::stage_uploads_core(archives, manifest, &incoming, &root)
            .map_err(bad)?;
        if needed.iter().any(|path| path.starts_with(RESTORE_PREFIX)) {
            return Err(bad("上传文件清单包含恢复暂存目录，请检查备份"));
        }
        let mut removed = 0;
        for child in entries(&root)? {
            if child == scratch.path() {
                continue;
            }
            removed += count_extras(&child, &root, &needed)?;
        }
        Ok(Self {
            root,
            scratch: Some(scratch),
            moves: vec![],
            counts: (needed.len(), removed),
        })
    }
    pub fn apply(&mut self) -> Result<()> {
        let work = self.scratch.as_ref().unwrap().path();
        let old = work.join("old");
        fs::create_dir(&old).map_err(io)?;
        for (src, dest) in [(&self.root, &old), (&work.join("incoming"), &self.root)] {
            for from in entries(src)? {
                if from == work {
                    continue;
                }
                let to = dest.join(from.file_name().ok_or_else(|| bad("恢复路径无效"))?);
                if to.try_exists().map_err(io)? {
                    return Err(bad("上传目录发生变化，请重新恢复"));
                }
                fs::rename(&from, &to).map_err(io)?;
                self.moves.push((from, to));
            }
        }
        Ok(())
    }
    pub fn accept(mut self) -> (usize, usize) {
        self.moves.clear();
        self.counts
    }
}
impl Drop for Replacement {
    fn drop(&mut self) {
        for (from, to) in self.moves.drain(..).rev() {
            if let Err(err) = fs::rename(&to, &from) {
                if let Some(temp) = self.scratch.take() {
                    tracing::error!(
                        "恢复回滚未完成，保留暂存目录 {}: {err}",
                        temp.keep().display()
                    );
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn interrupted_restore_preserves_rescue_tree_and_blocks_new_snapshots() {
        let root = tempfile::tempdir().unwrap();
        ensure_ready(root.path()).unwrap();
        let rescue = root.path().join(".qc-restore-crash/old");
        fs::create_dir_all(&rescue).unwrap();
        fs::write(rescue.join("old.txt"), "saved").unwrap();
        assert!(ensure_ready(root.path()).is_err());
        assert!(Replacement::stage(
            root.path().into(),
            &[],
            r#"{"include_uploads":true,"files":{}}"#,
        )
        .is_err());
        assert_eq!(fs::read(rescue.join("old.txt")).unwrap(), b"saved");
    }

    #[test]
    fn uncommitted_swap_restores_the_previous_tree() {
        let root = tempfile::tempdir().unwrap();
        let txt = root.path().join("demo.txt");
        fs::write(&txt, "before").unwrap();
        let mut files = Replacement::stage(
            root.path().into(),
            &[],
            r#"{"include_uploads":true,"files":{}}"#,
        )
        .unwrap();
        let incoming = files.scratch.as_ref().unwrap().path().join("incoming");
        fs::write(incoming.join("demo.txt"), "after").unwrap();
        files.apply().unwrap();
        assert_eq!(fs::read_to_string(&txt).unwrap(), "after");
        drop(files);
        assert_eq!(fs::read_to_string(&txt).unwrap(), "before");
        assert_eq!(entries(root.path()).unwrap().len(), 1);
    }
}
