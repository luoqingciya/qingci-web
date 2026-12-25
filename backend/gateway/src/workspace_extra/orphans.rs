//! 仅管理上传服务生成的文件。不扫描宿主机挂载、监考抓拍、隐藏文件或符号链接。
use super::*;
use futures_util::TryStreamExt;
use regex::Regex;
use rustix::fs::{open, openat, statat, unlinkat, AtFlags, Dir, FileType, Mode, OFlags};
use sqlx::Row;
use std::{collections::HashSet, os::fd::OwnedFd, sync::LazyLock};

static REFERENCE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
    r"/uploads/((?:(?:blog|share|site)/[0-9]{4}/[0-9]{2}|site/icon|beian)/[a-zA-Z0-9]{32}(?:_thumb)?\.[a-zA-Z0-9]+)"
).unwrap()
});

fn protect(out: &mut HashSet<String>, value: &str) {
    let literal = value.replace(r"\/", "/");
    let decoded = percent_encoding::percent_decode_str(&literal).decode_utf8_lossy();
    for captures in REFERENCE.captures_iter(&decoded) {
        let name = &captures[1];
        out.insert(name.to_owned());
        if let Some(original) = name.strip_suffix("_thumb.webp") {
            out.insert(format!("{original}.webp"));
        } else if let Some(stem) = name.strip_suffix(".webp") {
            out.insert(format!("{stem}_thumb.webp"));
        }
    }
}

async fn collect(state: &AppState) -> Result<HashSet<String>> {
    let mut protected = HashSet::new();
    // 逐行、按列读取，避免将历史正文和快照一次拉入内存。任何读取失败均停止清理。
    for query in [
        "SELECT cover,content,summary FROM posts",
        "SELECT snapshot FROM post_revisions",
        "SELECT CAST(images AS CHAR CHARACTER SET utf8mb4),content FROM shares",
        "SELECT content FROM notes",
        "SELECT description FROM todos",
        "SELECT favicon,police_icon,about_content,CAST(hero_images AS CHAR CHARACTER SET utf8mb4),CAST(theme AS CHAR CHARACTER SET utf8mb4),CAST(social_links AS CHAR CHARACTER SET utf8mb4),footer_text FROM site_config",
        "SELECT stem,CAST(options AS CHAR CHARACTER SET utf8mb4),analysis,answer FROM exam_questions",
        "SELECT url,description FROM platform_portal_items",
    ]{
        let mut rows=sqlx::query(query).fetch(&state.db);
        while let Some(row)=rows.try_next().await?{
            for i in 0..row.len(){if let Some(text)=row.try_get::<Option<&str>,_>(i)?{protect(&mut protected,text)}}
        }
    }
    Ok(protected)
}

const CUTOFF_SECS: i64 = 86400;
struct Scan {
    cutoff: i64,
    protected: HashSet<String>,
    dry: bool,
    files: Vec<String>,
    removed: usize,
}
fn flags() -> OFlags {
    OFlags::DIRECTORY | OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW
}

impl Scan {
    fn walk(&mut self, folder: OwnedFd, prefix: &str, depth: u8) -> Result<()> {
        let failure = |_| ApiError::internal("无法读取上传目录");
        for item in Dir::read_from(&folder).map_err(failure)? {
            let item = item.map_err(failure)?;
            let Ok(name) = item.file_name().to_str() else {
                continue;
            };
            if name.starts_with('.') || name.contains(['\\', '/']) {
                continue;
            }
            let relative = format!("{prefix}{name}");
            let Ok(meta) = statat(&folder, name, AtFlags::SYMLINK_NOFOLLOW) else {
                continue;
            };
            match FileType::from_raw_mode(meta.st_mode) {
                FileType::Directory if depth < 3 => {
                    if depth == 0 && !matches!(name, "site" | "blog" | "share" | "beian") {
                        continue;
                    }
                    if let Ok(sub) = openat(&folder, name, flags(), Mode::empty()) {
                        self.walk(sub, &format!("{relative}/"), depth + 1)?;
                    }
                }
                FileType::RegularFile if meta.st_nlink == 1 && meta.st_mtime < self.cutoff => {
                    if self.protected.contains(&relative) {
                        continue;
                    }
                    let url = format!("/uploads/{relative}");
                    if !REFERENCE
                        .find(&url)
                        .is_some_and(|found| found.as_str() == url)
                    {
                        continue;
                    }
                    if !self.dry && unlinkat(&folder, name, AtFlags::empty()).is_ok() {
                        self.removed += 1;
                    }
                    self.files.push(relative)
                }
                _ => {}
            }
        }
        Ok(())
    }
}

pub async fn purge_orphans(state: &AppState, dry_run: bool) -> Result<Value> {
    let root = state.config.upload_dir.clone();
    let protected = collect(state).await?;
    tokio::task::spawn_blocking(move||{
        let mut scan=Scan{protected,dry:dry_run,cutoff:Utc::now().timestamp()-CUTOFF_SECS,files:vec![],removed:0};
        match open(&root,flags(),Mode::empty()){
            Ok(folder)=>scan.walk(folder,"",0)?,
            Err(rustix::io::Errno::NOENT)=>{},
            Err(_)=>return Err(ApiError::internal("无法访问上传目录")),
        }
        scan.files.sort();
        Ok(json!({"referenced":scan.protected.len(),"orphans":scan.files.len(),"removed":scan.removed,"dry_run":dry_run,"files":scan.files}))
    }).await.map_err(|_|ApiError::internal("孤儿文件巡检中断"))?
}

#[test]
fn references_include_background_and_historical_thumbnails() {
    let mut protected = HashSet::new();
    let stem = "site/2026/12/0123456789abcdef0123456789abcdef";
    protect(
        &mut protected,
        &format!("![img](/uploads/{stem}.webp?theme=1)"),
    );
    assert!(protected.contains(&format!("{stem}_thumb.webp")));
    protected.clear();
    protect(
        &mut protected,
        &format!("https://example.com/uploads/{stem}_thumb.webp"),
    );
    assert!(protected.contains(&format!("{stem}.webp")));
}

#[test]
fn never_follows_symlinks_or_deletes_unmanaged_files() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    std::fs::create_dir_all(root.join("site/icon")).unwrap();
    let name = "0123456789abcdef0123456789abcdef.png";
    let image = root.join("site/icon").join(name);
    std::fs::write(&image, b"icon").unwrap();
    std::fs::write(root.join("site/icon/keep.txt"), b"unmanaged").unwrap();
    let external = tempfile::tempdir().unwrap();
    std::fs::write(external.path().join(name), b"external").unwrap();
    std::os::unix::fs::symlink(external.path(), root.join("beian")).unwrap();
    let mut scan = Scan {
        protected: HashSet::new(),
        dry: false,
        cutoff: i64::MAX,
        files: vec![],
        removed: 0,
    };
    scan.walk(open(root, flags(), Mode::empty()).unwrap(), "", 0)
        .unwrap();
    assert_eq!(scan.removed, 1);
    assert!(!image.exists());
    assert!(external.path().join(name).exists());
    assert!(root.join("site/icon/keep.txt").exists());
}
