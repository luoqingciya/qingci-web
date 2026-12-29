//! Blocking tree operations. All paths are on the same volume; preserve the old
//! tree until the corresponding database update has succeeded.
use super::SiteStats;
use std::{
    fs, io,
    path::{Path, PathBuf},
};

pub(super) fn stats(root: &Path) -> io::Result<SiteStats> {
    let mut counts = SiteStats::default();
    let mut stack = vec![root.to_owned()];
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let meta = entry.metadata()?;
            if meta.is_dir() {
                stack.push(entry.path());
            } else if meta.is_file() {
                counts.files += 1;
                counts.bytes += meta.len() as i64;
            }
        }
    }
    Ok(counts)
}

pub(super) fn copy_tree(src: &Path, dst: &Path) -> io::Result<()> {
    let mut dirs = vec![(src.to_owned(), dst.to_owned())];
    while let Some((src, dst)) = dirs.pop() {
        for entry in fs::read_dir(src)? {
            let entry = entry?;
            let kind = entry.file_type()?;
            let target = dst.join(entry.file_name());
            if kind.is_dir() {
                fs::create_dir_all(&target)?;
                dirs.push((entry.path(), target));
            } else if kind.is_file() {
                fs::copy(entry.path(), target)?;
            } else {
                return Err(io::Error::other("站点含不支持的文件类型"));
            }
        }
    }
    Ok(())
}

pub(super) struct Switch {
    live: PathBuf,
    previous: Option<PathBuf>,
}

impl Switch {
    pub(super) fn undo(self) -> io::Result<()> {
        if let Some(previous) = self.previous {
            exchange(&self.live, &previous)?;
            fs::remove_dir_all(previous)
        } else {
            fs::remove_dir_all(self.live)
        }
    }

    pub(super) fn finish(self) {
        if let Some(previous) = self.previous {
            // The initially empty site directory is not a deployable version.
            if let Err(e) = fs::remove_dir(previous) {
                if e.kind() != io::ErrorKind::DirectoryNotEmpty {
                    tracing::warn!("清理空版本目录失败: {e}");
                }
            }
        }
    }
}

pub(super) fn switch_tree(ready: PathBuf, live: PathBuf, previous: PathBuf) -> io::Result<Switch> {
    if !live.try_exists()? {
        fs::rename(ready, &live)?;
        return Ok(Switch {
            live,
            previous: None,
        });
    }
    if !fs::symlink_metadata(&live)?.is_dir() || previous.try_exists()? {
        return Err(io::Error::other("站点目录或历史版本无效"));
    }
    fs::rename(ready.clone(), &previous)?;
    if let Err(e) = exchange(&live, &previous) {
        fs::rename(previous, ready)?;
        return Err(e);
    }
    Ok(Switch {
        live,
        previous: Some(previous),
    })
}

fn exchange(live: &Path, previous: &Path) -> io::Result<()> {
    #[cfg(target_os = "linux")]
    {
        use rustix::fs::{renameat_with, RenameFlags, CWD};
        use rustix::io::Errno;
        match renameat_with(CWD, live, CWD, previous, RenameFlags::EXCHANGE) {
            Ok(()) => return Ok(()),
            Err(Errno::NOSYS | Errno::INVAL | Errno::OPNOTSUPP) => {}
            Err(e) => return Err(e.into()),
        }
    }
    exchange_by_rename(live, previous)
}

fn exchange_by_rename(live: &Path, previous: &Path) -> io::Result<()> {
    // Fallback for filesystems without renameat2. Keep any unrecoverable data out of the temporary tree.
    let saved = previous.with_extension(format!("swap-{}", rand::random::<u64>()));
    fs::rename(live, &saved)?;
    if let Err(e) = fs::rename(previous, live) {
        fs::rename(saved, live)?;
        return Err(e);
    }
    if let Err(e) = fs::rename(&saved, previous) {
        fs::rename(live, previous)?;
        fs::rename(saved, live)?;
        return Err(e);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stats_failure_can_restore_every_file_in_the_previous_tree() {
        let tmp = tempfile::tempdir().unwrap();
        let live = tmp.path().join("live");
        let ready = tmp.path().join("ready");
        let old = tmp.path().join("old");
        fs::create_dir(&live).unwrap();
        fs::create_dir(&ready).unwrap();
        fs::write(live.join("index.html"), b"first").unwrap();
        fs::write(ready.join("index.html"), b"second").unwrap();
        let change = switch_tree(ready, live.clone(), old.clone()).unwrap();
        assert_eq!(fs::read(live.join("index.html")).unwrap(), b"second");
        change.undo().unwrap();
        assert_eq!(fs::read(live.join("index.html")).unwrap(), b"first");
        assert!(!old.exists());
    }

    #[test]
    fn fallback_keeps_live_site_when_source_disappears() {
        let tmp = tempfile::tempdir().unwrap();
        let live = tmp.path().join("live");
        fs::create_dir(&live).unwrap();
        fs::write(live.join("index.html"), b"stable").unwrap();
        assert!(exchange_by_rename(&live, &tmp.path().join("missing")).is_err());
        assert_eq!(fs::read(live.join("index.html")).unwrap(), b"stable");
    }
}
