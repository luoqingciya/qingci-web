//! All paths come from the private staging volume. No checkout, hooks, user Git
//! configuration, arbitrary commands, inherited environment secrets or remote fetches.
use super::*;
use sha2::{Digest, Sha256};
use std::process::Stdio;
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncSeekExt, AsyncWriteExt, BufWriter},
    process::{Child, Command},
};

const OUTPUT_LIMIT: u64 = 8 * 1024 * 1024;
const BUNDLE_LIMIT: u64 = 5 * 1024 * 1024 * 1024;
const COMMAND_TIMEOUT: Duration = Duration::from_secs(300);
pub(super) const MAX_BYTES: u64 = 512 * 1024 * 1024;
pub(super) const IO_BUFFER: usize = 64 * 1024;

fn spawn(dir: &FsPath, args: &[&str], stdin: Option<File>) -> Result<Child> {
    let mut cmd = Command::new("git");
    cmd.env_clear()
        .env("PATH", "/usr/local/bin:/usr/bin:/bin")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_ALLOW_PROTOCOL", "file")
        .current_dir(dir)
        .args([
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "gc.auto=0",
            "-c",
            "maintenance.auto=false",
            "-c",
            "pack.threads=1",
            "-c",
            "pack.windowMemory=32m",
            "-c",
            "pack.deltaCacheSize=16m",
            "-c",
            "receive.fsckObjects=true",
            "-c",
            "fetch.fsckObjects=true",
            "-c",
            "receive.maxInputSize=512m",
            "-c",
            "receive.hideRefs=refs/",
            "-c",
            "receive.hideRefs=!refs/heads/",
            "-c",
            "receive.hideRefs=!refs/tags/",
        ])
        .args(args)
        .kill_on_drop(true)
        .stdin(stdin.map(Stdio::from).unwrap_or_else(Stdio::null))
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    cmd.spawn().map_err(io)
}

async fn run(dir: &FsPath, args: &[&str], stdin: Option<File>) -> Result<Vec<u8>> {
    let mut child = spawn(dir, args, stdin)?;
    let mut out = vec![];
    tokio::time::timeout(COMMAND_TIMEOUT, async {
        child
            .stdout
            .take()
            .unwrap()
            .take(OUTPUT_LIMIT + 1)
            .read_to_end(&mut out)
            .await
            .map_err(io)?;
        if out.len() as u64 > OUTPUT_LIMIT {
            return Err(bad("Git 引用响应过大"));
        }
        if !child.wait().await.map_err(io)?.success() {
            return Err(bad(format!(
                "Git {} 失败，请检查仓库、文件格式和磁盘空间",
                args[0]
            )));
        }
        Ok(())
    })
    .await
    .map_err(|_| bad("Git 操作超时"))??;
    Ok(out)
}

async fn init(dir: &FsPath) -> Result<()> {
    run(
        dir,
        &[
            "init",
            "--bare",
            "--template=",
            "--initial-branch=main",
            ".",
        ],
        None,
    )
    .await?;
    Ok(())
}
pub(super) async fn mirror(dir: &FsPath) -> Result<PathBuf> {
    let path = dir.join("mirror.git");
    if !path.join("HEAD").is_file() {
        directory(&path)?;
        init(&path).await?;
    }
    Ok(path)
}
pub(super) async fn refs(repo: &FsPath) -> Result<Vec<u8>> {
    run(
        repo,
        &[
            "for-each-ref",
            "--format=%(objectname) %(refname)",
            "refs/heads",
            "refs/tags",
        ],
        None,
    )
    .await
}
pub(super) async fn advertise(repo: &FsPath) -> Result<Vec<u8>> {
    let mut packet = b"001f# service=git-receive-pack\n0000".to_vec();
    packet.extend(
        run(
            repo,
            &["receive-pack", "--stateless-rpc", "--advertise-refs", "."],
            None,
        )
        .await?,
    );
    Ok(packet)
}

pub(super) async fn receive(repo: &FsPath, body: NamedTempFile) -> Result<Vec<u8>> {
    run(
        repo,
        &["receive-pack", "--stateless-rpc", "."],
        Some(body.into_file()),
    )
    .await
}

fn absolute(path: &FsPath) -> Result<String> {
    path.canonicalize()
        .map_err(io)?
        .into_os_string()
        .into_string()
        .map_err(|_| bad("Git 数据目录需使用 UTF-8 路径"))
}
// Verify against an empty object database so an incremental bundle can never
// silently depend on another snapshot after the server is lost.
async fn verify(dir: &FsPath, path: &str) -> Result<()> {
    let empty = tempfile::tempdir_in(dir).map_err(io)?;
    init(empty.path()).await?;
    run(empty.path(), &["bundle", "verify", path], None).await?;
    Ok(())
}
pub(super) async fn import(repo: &FsPath, body: &NamedTempFile) -> Result<()> {
    let path = absolute(body.path())?;
    // Actions sends a full snapshot every time. Fetch into an isolated bare
    // repo so imports don't accumulate redundant full-history packs on disk.
    let stage =
        tempfile::tempdir_in(repo.parent().ok_or_else(|| bad("无效仓库路径"))?).map_err(io)?;
    init(stage.path()).await?;
    run(stage.path(), &["bundle", "verify", &path], None).await?;
    let fetch = [
        "fetch",
        "--atomic",
        "--prune",
        "--no-tags",
        "--no-write-fetch-head",
        "--no-recurse-submodules",
        &path,
        "+refs/heads/*:refs/heads/*",
        "+refs/tags/*:refs/tags/*",
    ];
    run(stage.path(), &fetch, None).await?;
    if refs(stage.path()).await?.is_empty() {
        return Err(bad("快照中没有分支或标签"));
    }
    #[cfg(target_os = "linux")]
    {
        use rustix::fs::{renameat_with, RenameFlags, CWD};
        use rustix::io::Errno;
        match renameat_with(CWD, stage.path(), CWD, repo, RenameFlags::EXCHANGE) {
            Ok(()) => {
                tokio::task::spawn_blocking(move || drop(stage))
                    .await
                    .map_err(io)?;
                return Ok(());
            }
            Err(Errno::NOSYS | Errno::INVAL | Errno::OPNOTSUPP) => {}
            Err(error) => return Err(io(error)),
        }
    }
    // Filesystems without atomic directory exchange can still update the
    // entire set of refs in one transaction after validation.
    run(repo, &fetch, None).await?;
    Ok(())
}

pub(super) struct Bundle {
    pub file: tokio::fs::File,
    pub bytes: u64,
    pub digest: String,
}

// Compute the S3 payload digest as Git produces the archive. The same private
// file descriptor is rewound and streamed to S3 once Git has verified it.
async fn spool(mut source: impl AsyncRead + Unpin, path: &FsPath, limit: u64) -> Result<Bundle> {
    let file = tokio::fs::OpenOptions::new()
        .create_new(true)
        .mode(0o600)
        .read(true)
        .write(true)
        .open(path)
        .await
        .map_err(io)?;
    let mut writer = BufWriter::with_capacity(IO_BUFFER, file);
    let mut hash = Sha256::new();
    let mut bytes = 0u64;
    let mut buf = vec![0; IO_BUFFER];
    loop {
        let n = source.read(&mut buf).await.map_err(io)?;
        if n == 0 {
            break;
        }
        bytes += n as u64;
        if bytes > limit {
            return Err(bad("归档超过 5 GiB，超出单次对象上传限制"));
        }
        writer.write_all(&buf[..n]).await.map_err(io)?;
        hash.update(&buf[..n]);
    }
    writer.flush().await.map_err(io)?;
    let mut file = writer.into_inner();
    file.rewind().await.map_err(io)?;
    Ok(Bundle {
        file,
        bytes,
        digest: hex::encode(hash.finalize()),
    })
}

pub(super) async fn bundle(dir: &FsPath, output: &FsPath) -> Result<Bundle> {
    let path = output.join("backup.bundle");
    let mut child = spawn(
        &dir.join("mirror.git"),
        &["bundle", "create", "-", "--branches", "--tags"],
        None,
    )?;
    let archive = tokio::time::timeout(COMMAND_TIMEOUT, async {
        let archive = spool(child.stdout.take().unwrap(), &path, BUNDLE_LIMIT).await?;
        if !child.wait().await.map_err(io)?.success() {
            return Err(bad("生成 Git 归档失败，请检查仓库和可用空间"));
        }
        Ok(archive)
    })
    .await
    .map_err(|_| bad("Git 操作超时"))??;
    verify(output, &absolute(&path)?).await?;
    Ok(archive)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn spool_checks_size_before_write_and_returns_signed_stream_at_start() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("archive");
        let data = vec![0x5a; IO_BUFFER * 3 + 7];
        let limit = data.len() as u64;
        let mut out = spool(&data[..], &path, limit).await.unwrap();
        assert_eq!(out.bytes, limit);
        assert_eq!(out.digest, hex::encode(openssl::sha::sha256(&data)));
        let mut read = Vec::new();
        out.file.read_to_end(&mut read).await.unwrap();
        assert_eq!(read, data);
        let extra = tmp.path().join("oversize");
        assert!(spool(&data[..], &extra, limit - 1).await.is_err());
        assert!(fs::metadata(extra).unwrap().len() < limit);
    }

    #[tokio::test]
    async fn actions_snapshot_prunes_old_refs_and_can_be_restored_in_isolation() {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("source");
        directory(&source).unwrap();
        let git = async |args: &[&str]| run(&source, args, None).await.unwrap();
        git(&["init", "--template=", "-b", "main"]).await;
        let commit = [
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
            "commit",
            "--allow-empty",
            "-m",
            "test",
        ];
        git(&commit).await;
        git(&["branch", "extra"]).await;
        git(&["tag", "first"]).await;
        let dir = temp.path().join("stage");
        let mirror = mirror(&dir).await.unwrap();
        let incoming = NamedTempFile::new_in(&dir).unwrap();
        let path = incoming.path().to_str().unwrap();
        let full = ["bundle", "create", path, "--branches", "--tags"];
        git(&full).await;
        import(&mirror, &incoming).await.unwrap();
        let original = refs(&mirror).await.unwrap();
        assert_eq!(original, refs(&source).await.unwrap());

        git(&commit).await;
        git(&["bundle", "create", path, "main", "^first"]).await;
        assert!(import(&mirror, &incoming).await.is_err());
        fs::write(path, "bad data").unwrap();
        assert!(import(&mirror, &incoming).await.is_err());
        assert_eq!(original, refs(&mirror).await.unwrap());

        git(&["branch", "-D", "extra"]).await;
        git(&["tag", "-d", "first"]).await;
        git(&["tag", "latest"]).await;
        git(&full).await;
        import(&mirror, &incoming).await.unwrap();
        let latest = refs(&source).await.unwrap();
        assert_eq!(refs(&mirror).await.unwrap(), latest);
        bundle(&dir, temp.path()).await.unwrap();
        drop(incoming);
        fs::remove_dir_all(&dir).unwrap();
        fs::remove_dir_all(&source).unwrap();
        run(
            temp.path(),
            &["clone", "--mirror", "./backup.bundle", "restored.git"],
            None,
        )
        .await
        .unwrap();
        let restored = temp.path().join("restored.git");
        run(&restored, &["fsck", "--full"], None).await.unwrap();
        assert_eq!(refs(&restored).await.unwrap(), latest);
    }
}
