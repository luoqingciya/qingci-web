//! Rotate the files produced by the managed gateway and the all-in-one image.
//! Docker's stdout/stderr logs remain the responsibility of the logging driver.
use super::{env_num, fs, io, path, File, MetadataExt, Mode, OFlags};
use flate2::{write::GzEncoder, Compression};
use std::{
    io::Read,
    path::Path,
    time::{Duration, SystemTime},
};

const DAY: Duration = Duration::from_secs(86_400);
const MAX_ARCHIVES: usize = 14;
const FILES: [&str; 5] = [
    "app.log",
    "gateway.log",
    "meili.log",
    "nginx-access.log",
    "nginx-error.log",
];

#[derive(Clone, Copy)]
struct Policy {
    bytes: u64,
    copies: usize,
    lifetime: Duration,
}

pub(in crate::operations) fn start_rotation() {
    let policy = Policy {
        bytes: env_num("LOG_MAX_BYTES", 10 << 20).clamp(1 << 20, 256 << 20) as u64,
        copies: env_num("LOG_ARCHIVES", 3).clamp(1, MAX_ARCHIVES as i64) as usize,
        lifetime: DAY * env_num("LOG_RETAIN_DAYS", 7).clamp(1, 365) as u32,
    };
    tokio::spawn(async move {
        loop {
            let task = tokio::task::spawn_blocking(move || {
                for name in FILES {
                    if let Err(err) = rotate(&path(name), policy) {
                        tracing::warn!(name, %err, "log rotation failed");
                    }
                }
            });
            if let Err(err) = task.await {
                tracing::warn!(%err, "log rotation worker failed");
            }
            tokio::time::sleep(Duration::from_secs(60)).await;
        }
    });
}

// Never follow links, operate on a pipe, or truncate anything linked elsewhere.
fn regular(path: &Path) -> io::Result<Option<fs::Metadata>> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() && meta.nlink() == 1 => Ok(Some(meta)),
        Ok(_) => Err(io::Error::other("unexpected log file type")),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(err),
    }
}

fn expire(source: &Path, policy: Policy, now: SystemTime) -> io::Result<SystemTime> {
    let mut last = SystemTime::UNIX_EPOCH;
    // A previous image may have left a single uncompressed copy. Retire it by age.
    let legacy = source.with_added_extension("1");
    if let Some(old) = regular(&legacy)? {
        if now.duration_since(old.modified()?).unwrap_or_default() >= policy.lifetime {
            fs::remove_file(legacy)?;
        }
    }
    for index in 1..=MAX_ARCHIVES {
        let old = source.with_added_extension(format!("{index}.gz"));
        if let Some(meta) = regular(&old)? {
            let modified = meta.modified()?;
            if index > policy.copies
                || now.duration_since(modified).unwrap_or_default() >= policy.lifetime
            {
                fs::remove_file(old)?;
            } else {
                last = last.max(modified);
            }
        }
    }
    Ok(last)
}

fn rotate(source: &Path, policy: Policy) -> io::Result<()> {
    let dir = source.parent().ok_or(io::ErrorKind::InvalidInput)?;
    let now = SystemTime::now();
    let Some(meta) = regular(source)? else {
        // Disabled services may stop writing but still have archived copies.
        if dir.is_dir() {
            expire(source, policy, now)?;
        }
        return Ok(());
    };
    let flags = OFlags::RDWR | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK;
    let mut file = File::from(rustix::fs::open(source, flags, Mode::empty())?);
    let opened = file.metadata()?;
    if !opened.is_file()
        || opened.nlink() != 1
        || (meta.dev(), meta.ino()) != (opened.dev(), opened.ino())
    {
        return Err(io::Error::other("log replaced during open"));
    }
    file.try_lock()?;
    // A concurrent fork can keep another reference to the open file description
    // until exec. Explicitly unlock on success and on every early return.
    let result = rotate_locked(source, dir, policy, now, &opened, &mut file);
    file.unlock()?;
    result
}

fn rotate_locked(
    source: &Path,
    dir: &Path,
    policy: Policy,
    now: SystemTime,
    opened: &fs::Metadata,
    file: &mut File,
) -> io::Result<()> {
    let archive = |index| source.with_added_extension(format!("{index}.gz"));
    let previous = expire(source, policy, now)?;
    let last = opened.created().unwrap_or(opened.modified()?).max(previous);
    if opened.len() == 0
        || (opened.len() < policy.bytes && now.duration_since(last).unwrap_or_default() < DAY)
    {
        return Ok(());
    }

    // Keep append-mode writers on the same inode. Only truncate once a complete,
    // readable gzip stream has been committed in the same directory.
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    let mut out = GzEncoder::new(tmp.as_file_mut(), Compression::fast());
    // Continue through writes made while compressing, but never chase an
    // unbounded stream. A busy file that outruns the reader is left intact.
    let limit = opened.len().saturating_add(policy.bytes);
    let copied = io::copy(&mut file.by_ref().take(limit), &mut out)?;
    out.finish()?.sync_all()?;
    if copied < opened.len() || file.metadata()?.len() != copied {
        return Err(io::Error::other("log changed while archiving"));
    }
    for index in (1..policy.copies).rev() {
        if regular(&archive(index))?.is_some() {
            fs::rename(archive(index), archive(index + 1))?;
        }
    }
    tmp.persist(archive(1))?;
    if file.metadata()?.len() != copied {
        return Err(io::Error::other("log advanced before truncation"));
    }
    file.set_len(0)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::read::GzDecoder;
    use std::io::Write;

    const TEST: Policy = Policy {
        bytes: 8,
        copies: 2,
        lifetime: Duration::from_secs(2 * 86_400),
    };

    fn read(path: &Path) -> String {
        let mut out = String::new();
        GzDecoder::new(File::open(path).unwrap())
            .read_to_string(&mut out)
            .unwrap();
        out
    }

    #[test]
    fn concurrent_rotator_leaves_active_log_intact() {
        let root = tempfile::tempdir().unwrap();
        let log = root.path().join("app.log");
        fs::write(&log, b"active log").unwrap();
        let other = File::open(&log).unwrap();
        other.try_lock().unwrap();
        assert_eq!(
            rotate(&log, TEST).unwrap_err().kind(),
            io::ErrorKind::WouldBlock
        );
        assert_eq!(fs::read(&log).unwrap(), b"active log");
        other.unlock().unwrap();
        rotate(&log, TEST).unwrap();
        assert_eq!(read(&log.with_added_extension("1.gz")), "active log");
    }

    #[test]
    fn size_limit_keeps_append_descriptor_and_newest_copies() {
        let root = tempfile::tempdir().unwrap();
        let log = root.path().join("gateway.log");
        let mut writer = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&log)
            .unwrap();
        for i in 1..=3 {
            writeln!(writer, "record {i}").unwrap();
            rotate(&log, TEST).unwrap();
            assert_eq!(writer.metadata().unwrap().len(), 0);
        }
        assert_eq!(read(&log.with_added_extension("1.gz")), "record 3\n");
        assert_eq!(read(&log.with_added_extension("2.gz")), "record 2\n");
        assert!(!log.with_added_extension("3.gz").exists());
        writer.write_all(b"small").unwrap();
        rotate(&log, TEST).unwrap();
        assert_eq!(fs::read(&log).unwrap(), b"small");
    }

    #[test]
    fn old_copies_expire_even_when_idle() {
        let root = tempfile::tempdir().unwrap();
        let log = root.path().join("app.log");
        for suffix in ["1", "1.gz", "2.gz", "manual"] {
            let file = File::create(log.with_added_extension(suffix)).unwrap();
            file.set_modified(SystemTime::now() - DAY * 3).unwrap();
        }
        rotate(&log, TEST).unwrap();
        for suffix in ["1", "1.gz", "2.gz"] {
            assert!(!log.with_added_extension(suffix).exists());
        }
        assert!(log.with_added_extension("manual").exists());
    }

    #[test]
    fn refuses_unexpected_targets_without_truncation() {
        let root = tempfile::tempdir().unwrap();
        let log = root.path().join("app.log");
        let copy = log.with_added_extension("1.gz");
        fs::write(&log, b"important").unwrap();
        std::os::unix::fs::symlink(&log, &copy).unwrap();
        assert!(rotate(&log, TEST).is_err());
        fs::remove_file(&copy).unwrap();
        fs::hard_link(&log, &copy).unwrap();
        assert!(rotate(&log, TEST).is_err());
        assert_eq!(fs::read(log).unwrap(), b"important");
    }
}
