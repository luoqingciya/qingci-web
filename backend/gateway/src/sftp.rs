//! Multiplexed SFTP worker for WebSSH sessions.
//!
//! Lazily opens an `sftp` subsystem channel over the already-authenticated
//! `russh::client::Handle` (automatically works through ProxyJump tunnels).

use std::collections::{HashMap, VecDeque};
use std::io::Write as _;
use std::sync::Arc;

use axum::extract::ws::Message;
use base64::engine::general_purpose::STANDARD as BASE64_STD;
use base64::Engine;
use flate2::write::GzEncoder;
use flate2::Compression;
use russh::client;
use russh_sftp::client::fs::File as SftpFile;
use russh_sftp::client::SftpSession;
use russh_sftp::protocol::FileAttributes;
use serde::Serialize;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::mpsc;

use crate::webssh::{ServerControlMsg, SshClientHandler};

pub const MAX_TRANSFER_BYTES: u64 = 100 * 1024 * 1024;
pub const MAX_EDIT_BYTES: u64 = 512 * 1024;
pub const MAX_ARCHIVE_FILES: usize = 1000;
pub const MAX_ARCHIVE_DEPTH: usize = 12;
pub const DOWNLOAD_CHUNK_SIZE: usize = 256 * 1024;

#[derive(Debug, Clone, Serialize)]
pub struct SftpEntry {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub is_symlink: bool,
    pub size: u64,
    pub permissions: String,
    pub mode_octal: u32,
    pub modified: Option<i64>,
}

#[derive(Debug)]
pub enum SftpCommand {
    List {
        req_id: String,
        path: String,
    },
    Mkdir {
        req_id: String,
        path: String,
    },
    Rename {
        req_id: String,
        old_path: String,
        new_path: String,
    },
    Remove {
        req_id: String,
        path: String,
        is_dir: bool,
    },
    Download {
        req_id: String,
        path: String,
    },
    UploadStart {
        req_id: String,
        path: String,
        total_size: u64,
    },
    UploadChunk {
        req_id: String,
        offset: u64,
        data_b64: String,
        done: bool,
    },
    ReadText {
        req_id: String,
        path: String,
    },
    WriteText {
        req_id: String,
        path: String,
        content: String,
    },
    Chmod {
        req_id: String,
        path: String,
        mode: u32,
    },
    DownloadArchive {
        req_id: String,
        path: String,
    },
}

struct ActiveUpload {
    path: String,
    total_size: u64,
    written: u64,
    file: SftpFile,
}

pub fn format_unix_mode(mode: u32, is_dir: bool, is_symlink: bool) -> String {
    let ftype = if is_symlink {
        'l'
    } else if is_dir {
        'd'
    } else {
        '-'
    };
    let bit = |mask: u32, ch: char| if mode & mask != 0 { ch } else { '-' };
    format!(
        "{ftype}{}{}{}{}{}{}{}{}{}",
        bit(0o400, 'r'),
        bit(0o200, 'w'),
        bit(0o100, 'x'),
        bit(0o040, 'r'),
        bit(0o020, 'w'),
        bit(0o010, 'x'),
        bit(0o004, 'r'),
        bit(0o002, 'w'),
        bit(0o001, 'x'),
    )
}

pub fn join_remote_path(base: &str, name: &str) -> String {
    let trimmed = base.trim_end_matches('/');
    if trimmed.is_empty() {
        format!("/{name}")
    } else {
        format!("{trimmed}/{name}")
    }
}

pub fn basename_remote(path: &str) -> String {
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() {
        return "download".to_string();
    }
    trimmed
        .rsplit('/')
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or("download")
        .to_string()
}

async fn send_ctrl(out_tx: &mpsc::Sender<Message>, msg: ServerControlMsg) {
    if let Ok(text) = serde_json::to_string(&msg) {
        let _ = out_tx.send(Message::Text(text.into())).await;
    }
}

async fn ensure_session<'a>(
    handle: &client::Handle<SshClientHandler>,
    slot: &'a mut Option<SftpSession>,
) -> Result<&'a SftpSession, String> {
    if slot.is_none() {
        let channel = handle
            .channel_open_session()
            .await
            .map_err(|e| format!("无法打开 SFTP 通道：{e}"))?;
        channel
            .request_subsystem(true, "sftp")
            .await
            .map_err(|e| format!("无法启动远程 SFTP 子系统：{e}"))?;
        let sftp = SftpSession::new(channel.into_stream())
            .await
            .map_err(|e| format!("SFTP 协议握手失败：{e}"))?;
        *slot = Some(sftp);
    }
    Ok(slot.as_ref().expect("sftp slot initialized"))
}

pub fn spawn_sftp_worker(
    handle: Arc<client::Handle<SshClientHandler>>,
    mut cmd_rx: mpsc::Receiver<SftpCommand>,
    out_tx: mpsc::Sender<Message>,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut sftp_opt: Option<SftpSession> = None;
        let mut uploads: HashMap<String, ActiveUpload> = HashMap::new();

        while let Some(cmd) = cmd_rx.recv().await {
            match cmd {
                SftpCommand::List { req_id, path } => {
                    let res = async {
                        let sftp = ensure_session(&handle, &mut sftp_opt).await?;
                        let target_raw = if path.trim().is_empty() {
                            ".".to_string()
                        } else {
                            path
                        };
                        let resolved = sftp
                            .canonicalize(&target_raw)
                            .await
                            .map_err(|e| format!("无法解析路径 {target_raw}：{e}"))?;
                        let read_dir = sftp
                            .read_dir(&resolved)
                            .await
                            .map_err(|e| format!("无法读取目录 {resolved}：{e}"))?;
                        let mut entries = Vec::new();
                        for entry in read_dir {
                            let name = entry.file_name();
                            if name == "." || name == ".." {
                                continue;
                            }
                            let meta = entry.metadata();
                            let mode = meta.permissions;
                            let is_dir = meta.is_dir();
                            let is_symlink = meta.is_symlink();
                            let full_path = join_remote_path(&resolved, &name);
                            entries.push(SftpEntry {
                                name,
                                path: full_path,
                                is_dir,
                                is_symlink,
                                size: meta.size.unwrap_or(0),
                                permissions: format_unix_mode(
                                    mode.unwrap_or(0),
                                    is_dir,
                                    is_symlink,
                                ),
                                mode_octal: mode.unwrap_or(0) & 0o7777,
                                modified: meta.mtime.map(i64::from),
                            });
                        }
                        entries.sort_by(|a, b| {
                            b.is_dir
                                .cmp(&a.is_dir)
                                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
                        });
                        Ok::<(String, Vec<SftpEntry>), String>((resolved, entries))
                    }
                    .await;

                    match res {
                        Ok((resolved, entries)) => {
                            send_ctrl(
                                &out_tx,
                                ServerControlMsg::SftpListResult {
                                    req_id,
                                    path: resolved,
                                    entries,
                                },
                            )
                            .await;
                        }
                        Err(message) => {
                            send_ctrl(&out_tx, ServerControlMsg::SftpError { req_id, message })
                                .await;
                        }
                    }
                }
                SftpCommand::Mkdir { req_id, path } => {
                    let res = async {
                        let sftp = ensure_session(&handle, &mut sftp_opt).await?;
                        sftp.create_dir(&path)
                            .await
                            .map_err(|e| format!("创建目录失败：{e}"))
                    }
                    .await;
                    match res {
                        Ok(()) => {
                            send_ctrl(
                                &out_tx,
                                ServerControlMsg::SftpOpResult {
                                    req_id,
                                    ok: true,
                                    message: "目录已创建".to_string(),
                                },
                            )
                            .await;
                        }
                        Err(message) => {
                            send_ctrl(&out_tx, ServerControlMsg::SftpError { req_id, message })
                                .await;
                        }
                    }
                }
                SftpCommand::Rename {
                    req_id,
                    old_path,
                    new_path,
                } => {
                    let res = async {
                        let sftp = ensure_session(&handle, &mut sftp_opt).await?;
                        sftp.rename(&old_path, &new_path)
                            .await
                            .map_err(|e| format!("重命名失败：{e}"))
                    }
                    .await;
                    match res {
                        Ok(()) => {
                            send_ctrl(
                                &out_tx,
                                ServerControlMsg::SftpOpResult {
                                    req_id,
                                    ok: true,
                                    message: "重命名成功".to_string(),
                                },
                            )
                            .await;
                        }
                        Err(message) => {
                            send_ctrl(&out_tx, ServerControlMsg::SftpError { req_id, message })
                                .await;
                        }
                    }
                }
                SftpCommand::Remove {
                    req_id,
                    path,
                    is_dir,
                } => {
                    let res = async {
                        let sftp = ensure_session(&handle, &mut sftp_opt).await?;
                        if is_dir {
                            sftp.remove_dir(&path)
                                .await
                                .map_err(|e| format!("删除目录失败（请先清空目录）：{e}"))
                        } else {
                            sftp.remove_file(&path)
                                .await
                                .map_err(|e| format!("删除文件失败：{e}"))
                        }
                    }
                    .await;
                    match res {
                        Ok(()) => {
                            send_ctrl(
                                &out_tx,
                                ServerControlMsg::SftpOpResult {
                                    req_id,
                                    ok: true,
                                    message: "已删除".to_string(),
                                },
                            )
                            .await;
                        }
                        Err(message) => {
                            send_ctrl(&out_tx, ServerControlMsg::SftpError { req_id, message })
                                .await;
                        }
                    }
                }
                SftpCommand::Download { req_id, path } => {
                    let res = async {
                        let sftp = ensure_session(&handle, &mut sftp_opt).await?;
                        let meta = sftp
                            .metadata(&path)
                            .await
                            .map_err(|e| format!("读取文件信息失败：{e}"))?;
                        if meta.is_dir() {
                            return Err("暂不支持直接下载目录".to_string());
                        }
                        let total_size = meta.size.unwrap_or(0);
                        if total_size > MAX_TRANSFER_BYTES {
                            return Err(format!(
                                "文件超过单次下载上限（{} MB）",
                                MAX_TRANSFER_BYTES / 1024 / 1024
                            ));
                        }
                        let mut file = sftp
                            .open(&path)
                            .await
                            .map_err(|e| format!("打开远程文件失败：{e}"))?;
                        let name = basename_remote(&path);
                        let mut buf = vec![0u8; DOWNLOAD_CHUNK_SIZE];
                        let mut offset = 0u64;
                        loop {
                            let n = file
                                .read(&mut buf)
                                .await
                                .map_err(|e| format!("读取远程文件失败：{e}"))?;
                            if n == 0 {
                                send_ctrl(
                                    &out_tx,
                                    ServerControlMsg::SftpDownloadChunk {
                                        req_id: req_id.clone(),
                                        path: path.clone(),
                                        name: name.clone(),
                                        total_size,
                                        offset,
                                        data_b64: String::new(),
                                        done: true,
                                    },
                                )
                                .await;
                                break;
                            }
                            let data_b64 = BASE64_STD.encode(&buf[..n]);
                            offset += n as u64;
                            let done = offset >= total_size && total_size > 0;
                            send_ctrl(
                                &out_tx,
                                ServerControlMsg::SftpDownloadChunk {
                                    req_id: req_id.clone(),
                                    path: path.clone(),
                                    name: name.clone(),
                                    total_size,
                                    offset,
                                    data_b64,
                                    done,
                                },
                            )
                            .await;
                            if done {
                                break;
                            }
                        }
                        Ok::<(), String>(())
                    }
                    .await;
                    if let Err(message) = res {
                        send_ctrl(&out_tx, ServerControlMsg::SftpError { req_id, message }).await;
                    }
                }
                SftpCommand::UploadStart {
                    req_id,
                    path,
                    total_size,
                } => {
                    if total_size > MAX_TRANSFER_BYTES {
                        send_ctrl(
                            &out_tx,
                            ServerControlMsg::SftpError {
                                req_id,
                                message: format!(
                                    "文件超过单次上传上限（{} MB）",
                                    MAX_TRANSFER_BYTES / 1024 / 1024
                                ),
                            },
                        )
                        .await;
                        continue;
                    }
                    let res = async {
                        let sftp = ensure_session(&handle, &mut sftp_opt).await?;
                        sftp.create(&path)
                            .await
                            .map_err(|e| format!("创建远程文件失败：{e}"))
                    }
                    .await;
                    match res {
                        Ok(file) => {
                            uploads.insert(
                                req_id.clone(),
                                ActiveUpload {
                                    path,
                                    total_size,
                                    written: 0,
                                    file,
                                },
                            );
                            send_ctrl(
                                &out_tx,
                                ServerControlMsg::SftpOpResult {
                                    req_id,
                                    ok: true,
                                    message: "ready".to_string(),
                                },
                            )
                            .await;
                        }
                        Err(message) => {
                            send_ctrl(&out_tx, ServerControlMsg::SftpError { req_id, message })
                                .await;
                        }
                    }
                }
                SftpCommand::UploadChunk {
                    req_id,
                    offset,
                    data_b64,
                    done,
                } => {
                    let Some(mut upload) = uploads.remove(&req_id) else {
                        send_ctrl(
                            &out_tx,
                            ServerControlMsg::SftpError {
                                req_id,
                                message: "上传任务不存在或已中断".to_string(),
                            },
                        )
                        .await;
                        continue;
                    };
                    if offset != upload.written {
                        send_ctrl(
                            &out_tx,
                            ServerControlMsg::SftpError {
                                req_id,
                                message: "上传分片偏移量不连续".to_string(),
                            },
                        )
                        .await;
                        continue;
                    }
                    let bytes = if data_b64.is_empty() {
                        Vec::new()
                    } else {
                        match BASE64_STD.decode(&data_b64) {
                            Ok(b) => b,
                            Err(_) => {
                                send_ctrl(
                                    &out_tx,
                                    ServerControlMsg::SftpError {
                                        req_id,
                                        message: "上传分片 Base64 无效".to_string(),
                                    },
                                )
                                .await;
                                continue;
                            }
                        }
                    };
                    let new_written = upload.written + bytes.len() as u64;
                    if new_written > MAX_TRANSFER_BYTES || new_written > upload.total_size {
                        send_ctrl(
                            &out_tx,
                            ServerControlMsg::SftpError {
                                req_id,
                                message: "上传数据超出声明大小上限".to_string(),
                            },
                        )
                        .await;
                        continue;
                    }
                    if !bytes.is_empty() {
                        if let Err(err) = upload.file.write_all(&bytes).await {
                            send_ctrl(
                                &out_tx,
                                ServerControlMsg::SftpError {
                                    req_id,
                                    message: format!("写入远程文件失败：{err}"),
                                },
                            )
                            .await;
                            continue;
                        }
                    }
                    upload.written = new_written;
                    if done {
                        let flush_res = upload.file.shutdown().await;
                        match flush_res {
                            Ok(()) => {
                                send_ctrl(
                                    &out_tx,
                                    ServerControlMsg::SftpOpResult {
                                        req_id,
                                        ok: true,
                                        message: format!("上传完成：{}", upload.path),
                                    },
                                )
                                .await;
                            }
                            Err(err) => {
                                send_ctrl(
                                    &out_tx,
                                    ServerControlMsg::SftpError {
                                        req_id,
                                        message: format!("关闭远程文件失败：{err}"),
                                    },
                                )
                                .await;
                            }
                        }
                    } else {
                        uploads.insert(req_id.clone(), upload);
                        send_ctrl(
                            &out_tx,
                            ServerControlMsg::SftpOpResult {
                                req_id,
                                ok: true,
                                message: "chunk_ok".to_string(),
                            },
                        )
                        .await;
                    }
                }
                SftpCommand::ReadText { req_id, path } => {
                    let res = async {
                        let sftp = ensure_session(&handle, &mut sftp_opt).await?;
                        let meta = sftp
                            .metadata(&path)
                            .await
                            .map_err(|e| format!("读取文件属性失败：{e}"))?;
                        if meta.is_dir() {
                            return Err("目录不支持文本编辑".to_string());
                        }
                        let size = meta.size.unwrap_or(0);
                        if size > MAX_EDIT_BYTES {
                            return Err(format!(
                                "文件过大（超过 {} KB），请下载后本地编辑",
                                MAX_EDIT_BYTES / 1024
                            ));
                        }
                        let mut file = sftp
                            .open(&path)
                            .await
                            .map_err(|e| format!("打开远程文件失败：{e}"))?;
                        let mut buf = Vec::with_capacity(size as usize);
                        file.read_to_end(&mut buf)
                            .await
                            .map_err(|e| format!("读取远程文件失败：{e}"))?;
                        if buf.len() as u64 > MAX_EDIT_BYTES {
                            return Err(format!(
                                "文件过大（超过 {} KB），请下载后本地编辑",
                                MAX_EDIT_BYTES / 1024
                            ));
                        }
                        if buf.contains(&0u8) {
                            return Err("检测到二进制文件，暂不支持在线文本编辑".to_string());
                        }
                        let content = String::from_utf8(buf)
                            .map_err(|_| "文件不是有效的 UTF-8 文本编码".to_string())?;
                        let mode_octal = meta.permissions.unwrap_or(0o644) & 0o7777;
                        Ok::<(String, u64, u32), String>((content, size, mode_octal))
                    }
                    .await;
                    match res {
                        Ok((content, size, mode_octal)) => {
                            send_ctrl(
                                &out_tx,
                                ServerControlMsg::SftpFileContent {
                                    req_id,
                                    path,
                                    content,
                                    size,
                                    mode_octal,
                                },
                            )
                            .await;
                        }
                        Err(message) => {
                            send_ctrl(&out_tx, ServerControlMsg::SftpError { req_id, message })
                                .await;
                        }
                    }
                }
                SftpCommand::WriteText {
                    req_id,
                    path,
                    content,
                } => {
                    let res = async {
                        let bytes = content.as_bytes();
                        if bytes.len() as u64 > MAX_EDIT_BYTES {
                            return Err(format!(
                                "保存内容超过在线编辑上限（{} KB）",
                                MAX_EDIT_BYTES / 1024
                            ));
                        }
                        let sftp = ensure_session(&handle, &mut sftp_opt).await?;
                        let mut file = sftp
                            .create(&path)
                            .await
                            .map_err(|e| format!("打开远程文件写入失败：{e}"))?;
                        file.write_all(bytes)
                            .await
                            .map_err(|e| format!("写入远程文件失败：{e}"))?;
                        file.shutdown()
                            .await
                            .map_err(|e| format!("保存远程文件失败：{e}"))?;
                        Ok::<(), String>(())
                    }
                    .await;
                    match res {
                        Ok(()) => {
                            send_ctrl(
                                &out_tx,
                                ServerControlMsg::SftpOpResult {
                                    req_id,
                                    ok: true,
                                    message: format!("已保存：{path}"),
                                },
                            )
                            .await;
                        }
                        Err(message) => {
                            send_ctrl(&out_tx, ServerControlMsg::SftpError { req_id, message })
                                .await;
                        }
                    }
                }
                SftpCommand::Chmod { req_id, path, mode } => {
                    let res = async {
                        if mode > 0o7777 {
                            return Err("权限模式无效（需为 0000–7777 八进制）".to_string());
                        }
                        let sftp = ensure_session(&handle, &mut sftp_opt).await?;
                        let attrs = FileAttributes {
                            permissions: Some(mode),
                            ..Default::default()
                        };
                        sftp.set_metadata(&path, attrs)
                            .await
                            .map_err(|e| format!("修改权限失败：{e}"))
                    }
                    .await;
                    match res {
                        Ok(()) => {
                            send_ctrl(
                                &out_tx,
                                ServerControlMsg::SftpOpResult {
                                    req_id,
                                    ok: true,
                                    message: format!("权限已更新为 {:04o}", mode),
                                },
                            )
                            .await;
                        }
                        Err(message) => {
                            send_ctrl(&out_tx, ServerControlMsg::SftpError { req_id, message })
                                .await;
                        }
                    }
                }
                SftpCommand::DownloadArchive { req_id, path } => {
                    let res = async {
                        let sftp = ensure_session(&handle, &mut sftp_opt).await?;
                        let root_meta = sftp
                            .metadata(&path)
                            .await
                            .map_err(|e| format!("读取目录属性失败：{e}"))?;
                        if !root_meta.is_dir() {
                            return Err("仅支持对目录打包下载".to_string());
                        }
                        let root_name = basename_remote(&path);
                        let archive_name = format!("{root_name}.tar.gz");

                        let mut gz_buf: Vec<u8> = Vec::new();
                        {
                            let encoder = GzEncoder::new(&mut gz_buf, Compression::fast());
                            let mut tar_builder = tar::Builder::new(encoder);

                            let mut queue: VecDeque<(String, String, usize)> = VecDeque::new();
                            queue.push_back((path.clone(), root_name.clone(), 0));
                            let mut file_count: usize = 0;
                            let mut raw_total: u64 = 0;

                            while let Some((remote_dir, rel_dir, depth)) = queue.pop_front() {
                                if depth > MAX_ARCHIVE_DEPTH {
                                    return Err(format!(
                                        "目录层级超过上限（最大 {} 层）",
                                        MAX_ARCHIVE_DEPTH
                                    ));
                                }
                                let read_dir = sftp
                                    .read_dir(&remote_dir)
                                    .await
                                    .map_err(|e| format!("读取目录 {remote_dir} 失败：{e}"))?;
                                for entry in read_dir {
                                    let name = entry.file_name();
                                    if name == "." || name == ".." {
                                        continue;
                                    }
                                    let meta = entry.metadata();
                                    if meta.is_symlink() {
                                        continue;
                                    }
                                    let child_remote = join_remote_path(&remote_dir, &name);
                                    let child_rel = format!("{rel_dir}/{name}");
                                    if meta.is_dir() {
                                        queue.push_back((child_remote, child_rel, depth + 1));
                                    } else {
                                        file_count += 1;
                                        if file_count > MAX_ARCHIVE_FILES {
                                            return Err(format!(
                                                "目录文件数超过打包上限（最多 {} 个）",
                                                MAX_ARCHIVE_FILES
                                            ));
                                        }
                                        let fsize = meta.size.unwrap_or(0);
                                        raw_total = raw_total.saturating_add(fsize);
                                        if raw_total > MAX_TRANSFER_BYTES {
                                            return Err(format!(
                                                "目录体积超过打包下载上限（{} MB）",
                                                MAX_TRANSFER_BYTES / 1024 / 1024
                                            ));
                                        }
                                        let mut rfile =
                                            sftp.open(&child_remote).await.map_err(|e| {
                                                format!("读取 {child_remote} 失败：{e}")
                                            })?;
                                        let mut content = Vec::with_capacity(fsize as usize);
                                        rfile.read_to_end(&mut content).await.map_err(|e| {
                                            format!("读取 {child_remote} 失败：{e}")
                                        })?;
                                        let mut header = tar::Header::new_gnu();
                                        header.set_size(content.len() as u64);
                                        header.set_mode(meta.permissions.unwrap_or(0o644) & 0o7777);
                                        header.set_mtime(meta.mtime.map(u64::from).unwrap_or(0));
                                        header.set_cksum();
                                        tar_builder
                                            .append_data(
                                                &mut header,
                                                &child_rel,
                                                content.as_slice(),
                                            )
                                            .map_err(|e| format!("打包 {child_rel} 失败：{e}"))?;
                                    }
                                }
                            }

                            let mut encoder = tar_builder
                                .into_inner()
                                .map_err(|e| format!("封装归档失败：{e}"))?;
                            encoder.flush().map_err(|e| format!("压缩归档失败：{e}"))?;
                            encoder.finish().map_err(|e| format!("结束压缩失败：{e}"))?;
                        }

                        let total_size = gz_buf.len() as u64;
                        let mut offset = 0usize;
                        if total_size == 0 {
                            send_ctrl(
                                &out_tx,
                                ServerControlMsg::SftpDownloadChunk {
                                    req_id: req_id.clone(),
                                    path: path.clone(),
                                    name: archive_name,
                                    total_size: 0,
                                    offset: 0,
                                    data_b64: String::new(),
                                    done: true,
                                },
                            )
                            .await;
                        } else {
                            while offset < gz_buf.len() {
                                let end = (offset + DOWNLOAD_CHUNK_SIZE).min(gz_buf.len());
                                let data_b64 = BASE64_STD.encode(&gz_buf[offset..end]);
                                offset = end;
                                let done = offset >= gz_buf.len();
                                send_ctrl(
                                    &out_tx,
                                    ServerControlMsg::SftpDownloadChunk {
                                        req_id: req_id.clone(),
                                        path: path.clone(),
                                        name: archive_name.clone(),
                                        total_size,
                                        offset: offset as u64,
                                        data_b64,
                                        done,
                                    },
                                )
                                .await;
                            }
                        }
                        Ok::<(), String>(())
                    }
                    .await;
                    if let Err(message) = res {
                        send_ctrl(&out_tx, ServerControlMsg::SftpError { req_id, message }).await;
                    }
                }
            }
        }

        if let Some(sftp) = sftp_opt {
            let _ = sftp.close().await;
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_unix_mode_covers_types_and_bits() {
        assert_eq!(format_unix_mode(0o755, true, false), "drwxr-xr-x");
        assert_eq!(format_unix_mode(0o644, false, false), "-rw-r--r--");
        assert_eq!(format_unix_mode(0o777, false, true), "lrwxrwxrwx");
        assert_eq!(format_unix_mode(0o600, false, false), "-rw-------");
    }

    #[test]
    fn path_helpers_handle_root_and_trailing_slashes() {
        assert_eq!(join_remote_path("/", "etc"), "/etc");
        assert_eq!(join_remote_path("/var/log/", "nginx"), "/var/log/nginx");
        assert_eq!(basename_remote("/etc/nginx/nginx.conf"), "nginx.conf");
        assert_eq!(basename_remote("/var/www/"), "www");
        assert_eq!(basename_remote("/"), "download");
    }
}
