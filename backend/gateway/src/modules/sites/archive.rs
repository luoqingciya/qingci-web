//! Stream both supported formats into the same private tree. A single common
//! top-level directory can be activated directly, without decompressing tar twice.
use super::{internal, paths::sanitize_rel_path};
use crate::response::ApiError;
use flate2::read::GzDecoder;
use std::{
    fs,
    io::{BufReader, Read, Seek},
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

const MAX_UNPACKED_BYTES: u64 = 200 * 1024 * 1024;
const MAX_ARCHIVE_FILES: usize = 5000;

#[derive(Clone, Copy)]
pub(super) enum Format {
    Zip,
    TarGz,
}
impl Format {
    pub(super) fn from_name(name: &str) -> Result<Self, ApiError> {
        if name.ends_with(".zip") {
            Ok(Self::Zip)
        } else if name.ends_with(".tar.gz") || name.ends_with(".tgz") {
            Ok(Self::TarGz)
        } else {
            Err(ApiError::param_invalid(
                "仅支持 .zip、.tar.gz 或 .tgz 静态产物包",
            ))
        }
    }
}

#[derive(Default)]
pub(super) struct Extracted {
    pub(super) files: usize,
    pub(super) bytes: u64,
    pub(super) root: PathBuf,
}

impl Extracted {
    pub(super) fn unpack(
        mut archive: NamedTempFile,
        format: Format,
        dest: &Path,
        strip_root: bool,
    ) -> Result<Self, ApiError> {
        archive.rewind().map_err(internal)?;
        let reader = BufReader::new(archive);
        let mut output = Self {
            root: dest.to_path_buf(),
            ..Self::default()
        };
        match format {
            Format::Zip => output.zip(reader),
            Format::TarGz => output.tar_gz(reader),
        }
        .map_err(ApiError::param_invalid)?;
        if output.files == 0 {
            return Err(ApiError::param_invalid("压缩包没有可部署文件"));
        }
        if strip_root {
            output.root = publish_root(dest).map_err(internal)?;
        }
        Ok(output)
    }

    fn zip(&mut self, reader: impl Read + Seek) -> Result<(), String> {
        let mut archive =
            zip::ZipArchive::new(reader).map_err(|e| format!("无法解析 ZIP 包：{e}"))?;
        for i in 0..archive.len() {
            let mut entry = archive
                .by_index(i)
                .map_err(|e| format!("读取 ZIP 条目失败：{e}"))?;
            let raw = entry
                .name()
                .map_err(|_| "压缩包文件名无效")?
                .replace('\\', "/");
            if entry
                .unix_mode()
                .is_some_and(|mode| mode & 0o170000 == 0o120000)
            {
                return Err(format!("禁止压缩包包含符号链接：{raw}"));
            }
            if !entry.is_dir() && !raw.ends_with('/') {
                self.file(&raw, &mut entry)?;
            }
        }
        Ok(())
    }

    fn tar_gz(&mut self, reader: impl Read) -> Result<(), String> {
        let mut archive = tar::Archive::new(GzDecoder::new(reader));
        for entry in archive
            .entries()
            .map_err(|e| format!("无法解析 tar.gz：{e}"))?
        {
            let mut entry = entry.map_err(|e| e.to_string())?;
            let kind = entry.header().entry_type();
            if kind.is_symlink() || kind.is_hard_link() {
                return Err("禁止压缩包包含符号链接或硬链接".into());
            }
            if kind.is_file() {
                let path = entry.path().map_err(|e| e.to_string())?.into_owned();
                let raw = path.to_str().ok_or("压缩包文件名无效")?;
                self.file(raw, &mut entry)?;
            }
        }
        // tar stops at the first zero block. Finish the gzip member so that a
        // truncated trailer or failed CRC cannot activate a partial release.
        const MAX_PADDING: u64 = 1024 * 1024;
        let mut tail = archive.into_inner().take(MAX_PADDING + 1);
        let padding = std::io::copy(&mut tail, &mut std::io::sink())
            .map_err(|e| format!("tar.gz 完整性校验失败：{e}"))?;
        if padding > MAX_PADDING {
            return Err("tar.gz 结束标记后数据过大".into());
        }
        Ok(())
    }

    fn file(&mut self, raw: &str, reader: impl Read) -> Result<(), String> {
        let rel = sanitize_rel_path(raw).ok_or_else(|| format!("压缩包包含越界路径：{raw}"))?;
        self.files += 1;
        if self.files > MAX_ARCHIVE_FILES {
            return Err(format!("文件数量超过上限（{MAX_ARCHIVE_FILES}）"));
        }
        let target = self.root.join(rel);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let mut out = fs::File::create_new(target).map_err(|e| match e.kind() {
            std::io::ErrorKind::AlreadyExists => format!("压缩包包含重复路径：{raw}"),
            _ => e.to_string(),
        })?;
        let mut limited = reader.take(MAX_UNPACKED_BYTES - self.bytes + 1);
        self.bytes += std::io::copy(&mut limited, &mut out).map_err(|e| e.to_string())?;
        if self.bytes > MAX_UNPACKED_BYTES {
            return Err("解压总大小超过 200 MB 上限".into());
        }
        Ok(())
    }
}

fn publish_root(dir: &Path) -> std::io::Result<PathBuf> {
    let mut children = fs::read_dir(dir)?;
    if let Some(first) = children.next().transpose()? {
        if first.file_type()?.is_dir() && children.next().transpose()?.is_none() {
            return Ok(first.path());
        }
    }
    Ok(dir.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn truncated_gzip_trailer_cannot_publish_an_otherwise_complete_tar() {
        let mut tar = tar::Builder::new(flate2::write::GzEncoder::new(
            Vec::new(),
            flate2::Compression::fast(),
        ));
        let mut header = tar::Header::new_gnu();
        header.set_size(5);
        header.set_mode(0o644);
        header.set_cksum();
        tar.append_data(&mut header, "index.html", &b"hello"[..])
            .unwrap();
        let data = tar.into_inner().unwrap().finish().unwrap();
        for missing in [0, 1, 8] {
            let temp = tempfile::tempdir().unwrap();
            let mut out = Extracted {
                root: temp.path().to_owned(),
                ..Default::default()
            };
            assert_eq!(
                out.tar_gz(&data[..data.len() - missing]).is_ok(),
                missing == 0
            );
        }
    }

    #[test]
    fn root_is_stripped_once_only_for_a_single_directory() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        fs::create_dir_all(dir.join("dist/assets")).unwrap();
        assert_eq!(publish_root(dir).unwrap(), dir.join("dist"));
        fs::write(dir.join("index.html"), "").unwrap();
        assert_eq!(publish_root(dir).unwrap(), dir);
        fs::remove_dir_all(dir.join("dist")).unwrap();
        assert_eq!(publish_root(dir).unwrap(), dir);
    }

    #[test]
    fn both_formats_share_stream_limits_and_relative_path_checks() {
        let temp = tempfile::tempdir().unwrap();
        let mut out = Extracted {
            root: temp.path().to_owned(),
            ..Default::default()
        };
        assert!(out.file("dist/../index.html", &b"hello"[..]).is_err());
        out.file("dist\\index.html", &b"hello"[..]).unwrap();
        assert_eq!((out.files, out.bytes), (1, 5));
        assert!(out.file("./dist/index.html", &b"overwritten"[..]).is_err());
        assert_eq!(
            fs::read(temp.path().join("dist/index.html")).unwrap(),
            b"hello"
        );
        out.bytes = MAX_UNPACKED_BYTES - 1;
        assert!(out.file("last", &b"xx"[..]).is_err());
        out.files = MAX_ARCHIVE_FILES;
        assert!(out.file("too-many", &b""[..]).is_err());
        assert!(!temp.path().join("too-many").exists());
    }
}
