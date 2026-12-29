//! WebSSH 网关模块（`GET /api/v1/shell/ws`）。
//!
//! 1. 校验 Origin 与并发会话上限；
//! 2. 校验登录会话并单次消费绑定该会话的 AES-256-GCM 票据；
//! 3. 使用纯 Rust `russh` 建立异步 SSH2 连接（支持 TOFU 主机指纹校验）；
//! 4. 二进制帧直通终端 I/O，JSON 文本帧传输控制消息。

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use axum::extract::ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade};
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use futures_util::{SinkExt, StreamExt};
use russh::keys::{decode_secret_key, HashAlg, PrivateKeyWithHashAlg, PublicKeyOrCertificate};
use russh::{client, ChannelId, ChannelMsg};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::sync::{mpsc, oneshot, Semaphore};
use tracing::{info, warn};

use crate::sftp::{spawn_sftp_worker, SftpCommand, SftpEntry};
use crate::AppState;
use crate::{
    auth::{session_active, AuthUser},
    identity::Client,
};

const TICKET_KEY_PURPOSE: &str = ":webssh-ticket-v1";
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
const AUTH_MSG_TIMEOUT: Duration = Duration::from_secs(15);

pub struct WebSshState {
    ticket_key: [u8; 32],
    allowed_origins: Vec<String>,
    session_semaphore: Arc<Semaphore>,
    pending_jtis: Mutex<HashMap<String, i64>>,
    idle_timeout: Duration,
}

impl WebSshState {
    pub fn new(
        secret_key: &str,
        allowed_origins: Vec<String>,
        max_sessions: usize,
        idle_timeout_secs: u64,
    ) -> Self {
        Self {
            ticket_key: derive_ticket_key(secret_key),
            allowed_origins,
            session_semaphore: Arc::new(Semaphore::new(max_sessions)),
            pending_jtis: Mutex::new(HashMap::new()),
            idle_timeout: Duration::from_secs(idle_timeout_secs),
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TicketPayload {
    jti: String,
    exp: i64,
    session_hash: String,
    host: String,
    port: u16,
    username: String,
    auth_type: String,
    password: Option<String>,
    private_key: Option<String>,
    passphrase: Option<String>,
    expected_fingerprint: Option<String>,
    host_id: Option<i64>,
    cols: u32,
    rows: u32,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum ClientControlMsg {
    Auth {
        ticket: String,
    },
    Resize {
        cols: u32,
        rows: u32,
    },
    Ping {
        #[serde(default)]
        ts: Option<i64>,
    },
    SftpList {
        req_id: String,
        path: String,
    },
    SftpMkdir {
        req_id: String,
        path: String,
    },
    SftpRename {
        req_id: String,
        old_path: String,
        new_path: String,
    },
    SftpRemove {
        req_id: String,
        path: String,
        #[serde(default)]
        is_dir: bool,
    },
    SftpDownload {
        req_id: String,
        path: String,
    },
    SftpUploadStart {
        req_id: String,
        path: String,
        total_size: u64,
    },
    SftpUploadChunk {
        req_id: String,
        offset: u64,
        data_b64: String,
        done: bool,
    },
    SftpReadText {
        req_id: String,
        path: String,
    },
    SftpWriteText {
        req_id: String,
        path: String,
        content: String,
    },
    SftpChmod {
        req_id: String,
        path: String,
        mode: u32,
    },
    SftpDownloadArchive {
        req_id: String,
        path: String,
    },
}

#[derive(Debug, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ServerControlMsg {
    Ready {
        target: String,
        fingerprint: String,
        host_id: Option<i64>,
        is_new_fingerprint: bool,
    },
    Error {
        message: String,
    },
    Closed {
        reason: String,
    },
    Pong {
        #[serde(skip_serializing_if = "Option::is_none")]
        ts: Option<i64>,
    },
    SftpListResult {
        req_id: String,
        path: String,
        entries: Vec<SftpEntry>,
    },
    SftpOpResult {
        req_id: String,
        ok: bool,
        message: String,
    },
    SftpDownloadChunk {
        req_id: String,
        path: String,
        name: String,
        total_size: u64,
        offset: u64,
        data_b64: String,
        done: bool,
    },
    SftpFileContent {
        req_id: String,
        path: String,
        content: String,
        size: u64,
        mode_octal: u32,
    },
    SftpError {
        req_id: String,
        message: String,
    },
}

pub struct SshClientHandler {
    expected_fingerprint: Option<String>,
    observed_tx: Option<oneshot::Sender<Result<(String, bool), String>>>,
}

impl client::Handler for SshClientHandler {
    type Error = russh::Error;

    async fn check_server_key(
        &mut self,
        server_public_key: &PublicKeyOrCertificate,
    ) -> Result<bool, Self::Error> {
        let fp = server_public_key
            .public_key()
            .fingerprint(HashAlg::Sha256)
            .to_string();
        if let Some(ref expected) = self.expected_fingerprint {
            if expected != &fp {
                let msg = format!(
                    "SSH 主机指纹不匹配（可能存在中间人攻击或主机已重装）！预期 {expected}，实际 {fp}"
                );
                if let Some(tx) = self.observed_tx.take() {
                    let _ = tx.send(Err(msg));
                }
                return Ok(false);
            }
            if let Some(tx) = self.observed_tx.take() {
                let _ = tx.send(Ok((fp, false)));
            }
            return Ok(true);
        }
        if let Some(tx) = self.observed_tx.take() {
            let _ = tx.send(Ok((fp, true)));
        }
        Ok(true)
    }
}

fn derive_ticket_key(secret_key: &str) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(secret_key.as_bytes());
    hasher.update(TICKET_KEY_PURPOSE.as_bytes());
    hasher.finalize().into()
}

fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn decrypt_ticket(key: &[u8; 32], token: &str) -> Result<TicketPayload, String> {
    let raw = URL_SAFE_NO_PAD
        .decode(token.trim())
        .map_err(|_| "连接票据格式无效".to_string())?;
    if raw.len() <= 12 {
        return Err("连接票据长度无效".to_string());
    }
    let (nonce_bytes, ciphertext) = raw.split_at(12);
    let cipher = Aes256Gcm::new_from_slice(key).map_err(|_| "密钥初始化失败".to_string())?;
    let plaintext = cipher
        .decrypt(Nonce::from_slice(nonce_bytes), ciphertext)
        .map_err(|_| "连接票据校验失败".to_string())?;
    let payload: TicketPayload =
        serde_json::from_slice(&plaintext).map_err(|_| "连接票据解析失败".to_string())?;
    if payload.exp <= now_unix() {
        return Err("连接票据已过期，请重新点击连接".to_string());
    }
    Ok(payload)
}

// 只接收本进程签发、未消费且仍属于当前会话的票据。重启后待用票据自动失效。
fn consume_ticket(state: &WebSshState, ticket: &TicketPayload, hash: &str) -> bool {
    ticket.session_hash == hash
        && ticket.exp > now_unix()
        && state
            .pending_jtis
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&ticket.jti)
            == Some(ticket.exp)
}

fn is_origin_allowed(headers: &HeaderMap, allowed_origins: &[String]) -> bool {
    let Some(origin_val) = headers.get("origin").and_then(|v| v.to_str().ok()) else {
        return true;
    };
    let origin = origin_val.trim_end_matches('/').to_ascii_lowercase();
    if allowed_origins.iter().any(|o| o == &origin) {
        return true;
    }
    let Some(host) = headers.get("host").and_then(|v| v.to_str().ok()) else {
        return false;
    };
    let proto = headers
        .get("x-forwarded-proto")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split(',').next())
        .map(|s| s.trim().to_ascii_lowercase())
        .unwrap_or_else(|| "http".to_string());
    origin == format!("{proto}://{host}").to_ascii_lowercase()
}

async fn send_control(tx: &mpsc::Sender<Message>, msg: ServerControlMsg) {
    if let Ok(text) = serde_json::to_string(&msg) {
        let _ = tx.send(Message::Text(text.into())).await;
    }
}

async fn authenticate_ssh(
    handle: &mut client::Handle<SshClientHandler>,
    label: &str,
    username: &str,
    auth_type: &str,
    password: Option<&str>,
    private_key: Option<&str>,
    passphrase: Option<&str>,
) -> Result<(), String> {
    let ok = if auth_type == "key" {
        let pem = private_key.ok_or_else(|| format!("{label}缺少 SSH 私钥"))?;
        let key_pair = decode_secret_key(pem, passphrase)
            .map_err(|_| format!("{label} SSH 私钥格式无效或口令错误"))?;
        let best_hash = handle
            .best_supported_rsa_hash()
            .await
            .ok()
            .flatten()
            .flatten();
        handle
            .authenticate_publickey(
                username,
                PrivateKeyWithHashAlg::new(Arc::new(key_pair), best_hash),
            )
            .await
            .map(|r| r.success())
            .unwrap_or(false)
    } else {
        let pw = password.unwrap_or("");
        let pw_ok = handle
            .authenticate_password(username, pw)
            .await
            .map(|r| r.success())
            .unwrap_or(false);
        if pw_ok {
            true
        } else {
            // PAM keyboard-interactive fallback (common on OpenSSH hardened hosts)
            let mut kbd_ok = false;
            if let Ok(mut resp) = handle
                .authenticate_keyboard_interactive_start(username, None)
                .await
            {
                for _ in 0..5 {
                    match resp {
                        client::KeyboardInteractiveAuthResponse::Success => {
                            kbd_ok = true;
                            break;
                        }
                        client::KeyboardInteractiveAuthResponse::Failure { .. } => break,
                        client::KeyboardInteractiveAuthResponse::InfoRequest {
                            prompts, ..
                        } => {
                            let answers: Vec<String> =
                                prompts.iter().map(|_| pw.to_string()).collect();
                            match handle
                                .authenticate_keyboard_interactive_respond(answers)
                                .await
                            {
                                Ok(next) => resp = next,
                                Err(_) => break,
                            }
                        }
                    }
                }
            }
            kbd_ok
        }
    };
    if ok {
        Ok(())
    } else {
        Err(format!("{label} SSH 认证失败，请检查用户名、密码或私钥"))
    }
}

pub(crate) async fn ws_handler(
    ws: WebSocketUpgrade,
    headers: HeaderMap,
    State(state): State<Arc<AppState>>,
    user: AuthUser,
    client: Client,
) -> impl IntoResponse {
    if !is_origin_allowed(&headers, &state.webssh.allowed_origins) {
        return (StatusCode::FORBIDDEN, "Origin not allowed").into_response();
    }
    let Ok(hash) = client.current_hash() else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    let hash = hash.to_owned();
    ws.max_message_size(4 * 1024 * 1024)
        .on_upgrade(move |socket| handle_socket(socket, state, user.id, hash))
}

async fn handle_socket(socket: WebSocket, app: Arc<AppState>, user_id: i64, hash: String) {
    let state = &app.webssh;
    let (mut ws_sink, mut ws_stream) = socket.split();
    let (out_tx, mut out_rx) = mpsc::channel::<Message>(128);

    let writer_task = tokio::spawn(async move {
        while let Some(msg) = out_rx.recv().await {
            if ws_sink.send(msg).await.is_err() {
                break;
            }
        }
        let _ = ws_sink.close().await;
    });

    let Ok(_permit) = state.session_semaphore.clone().try_acquire_owned() else {
        send_control(
            &out_tx,
            ServerControlMsg::Error {
                message: "当前并发 SSH 会话已达上限，请先关闭其他终端标签页".to_string(),
            },
        )
        .await;
        let _ = out_tx
            .send(Message::Close(Some(CloseFrame {
                code: 4429,
                reason: "Too many sessions".into(),
            })))
            .await;
        drop(out_tx);
        let _ = writer_task.await;
        return;
    };

    let auth_frame = tokio::time::timeout(AUTH_MSG_TIMEOUT, ws_stream.next()).await;
    let ticket_str = match auth_frame {
        Ok(Some(Ok(Message::Text(text)))) => {
            match serde_json::from_str::<ClientControlMsg>(&text) {
                Ok(ClientControlMsg::Auth { ticket }) => ticket,
                _ => {
                    send_control(
                        &out_tx,
                        ServerControlMsg::Error {
                            message: "首帧必须为 auth 票据消息".to_string(),
                        },
                    )
                    .await;
                    drop(out_tx);
                    let _ = writer_task.await;
                    return;
                }
            }
        }
        _ => {
            send_control(
                &out_tx,
                ServerControlMsg::Error {
                    message: "等待认证票据超时".to_string(),
                },
            )
            .await;
            drop(out_tx);
            let _ = writer_task.await;
            return;
        }
    };

    let params = match decrypt_ticket(&state.ticket_key, &ticket_str) {
        Ok(p) => p,
        Err(msg) => {
            send_control(&out_tx, ServerControlMsg::Error { message: msg }).await;
            drop(out_tx);
            let _ = writer_task.await;
            return;
        }
    };

    if !consume_ticket(state, &params, &hash) || !session_active(&app, user_id, &hash).await {
        send_control(
            &out_tx,
            ServerControlMsg::Error {
                message: "登录状态或连接票据已失效，请重新发起连接".to_string(),
            },
        )
        .await;
        drop(out_tx);
        let _ = writer_task.await;
        return;
    }

    let mut config = client::Config::default();
    config.keepalive_interval = Some(Duration::from_secs(30));
    config.keepalive_max = 3;
    let ssh_config = Arc::new(config);
    let (fp_tx, fp_rx) = oneshot::channel();
    let handler = SshClientHandler {
        expected_fingerprint: params.expected_fingerprint.clone(),
        observed_tx: Some(fp_tx),
    };

    let addr = format!("{}:{}", params.host, params.port);
    let mut handle = match tokio::time::timeout(
        CONNECT_TIMEOUT,
        client::connect(ssh_config, (params.host.as_str(), params.port), handler),
    )
    .await
    {
        Ok(Ok(h)) => h,
        Ok(Err(err)) => {
            let err_msg = match fp_rx.await {
                Ok(Err(fp_err)) => fp_err,
                _ => format!("无法连接到 {addr}：{err}"),
            };
            warn!("WebSSH connect failed ({}): {}", addr, err);
            send_control(&out_tx, ServerControlMsg::Error { message: err_msg }).await;
            drop(out_tx);
            let _ = writer_task.await;
            return;
        }
        Err(_) => {
            send_control(
                &out_tx,
                ServerControlMsg::Error {
                    message: format!("连接 {addr} 超时（15s）"),
                },
            )
            .await;
            drop(out_tx);
            let _ = writer_task.await;
            return;
        }
    };

    let (fingerprint, is_new_fp) = match fp_rx.await {
        Ok(Ok(pair)) => pair,
        Ok(Err(fp_err)) => {
            send_control(&out_tx, ServerControlMsg::Error { message: fp_err }).await;
            drop(out_tx);
            let _ = writer_task.await;
            return;
        }
        Err(_) => (String::new(), false),
    };

    if let Err(err_msg) = authenticate_ssh(
        &mut handle,
        "目标主机",
        &params.username,
        &params.auth_type,
        params.password.as_deref(),
        params.private_key.as_deref(),
        params.passphrase.as_deref(),
    )
    .await
    {
        let _ = handle
            .disconnect(russh::Disconnect::ByApplication, "", "en")
            .await;
        send_control(&out_tx, ServerControlMsg::Error { message: err_msg }).await;
        drop(out_tx);
        let _ = writer_task.await;
        return;
    }

    let mut channel = match handle.channel_open_session().await {
        Ok(ch) => ch,
        Err(err) => {
            send_control(
                &out_tx,
                ServerControlMsg::Error {
                    message: format!("打开 SSH 会话失败：{err}"),
                },
            )
            .await;
            drop(out_tx);
            let _ = writer_task.await;
            return;
        }
    };

    let cols = params.cols.clamp(20, 400);
    let rows = params.rows.clamp(5, 200);
    if let Err(err) = channel
        .request_pty(false, "xterm-256color", cols, rows, 0, 0, &[])
        .await
    {
        send_control(
            &out_tx,
            ServerControlMsg::Error {
                message: format!("申请 PTY 失败：{err}"),
            },
        )
        .await;
        drop(out_tx);
        let _ = writer_task.await;
        return;
    }

    let _ = channel.set_env(false, "COLORTERM", "truecolor").await;

    if let Err(err) = channel.request_shell(false).await {
        send_control(
            &out_tx,
            ServerControlMsg::Error {
                message: format!("启动远程 Shell 失败：{err}"),
            },
        )
        .await;
        drop(out_tx);
        let _ = writer_task.await;
        return;
    }

    let target = format!("{}@{}:{}", params.username, params.host, params.port);
    info!("WebSSH connected: {}", target);
    send_control(
        &out_tx,
        ServerControlMsg::Ready {
            target: target.clone(),
            fingerprint,
            host_id: params.host_id,
            is_new_fingerprint: is_new_fp,
        },
    )
    .await;

    let handle = Arc::new(handle);
    let (sftp_tx, sftp_rx) = mpsc::channel::<SftpCommand>(64);
    let sftp_task = spawn_sftp_worker(Arc::clone(&handle), sftp_rx, out_tx.clone());

    let mut last_activity = Instant::now();
    let mut idle_tick = tokio::time::interval(Duration::from_secs(15));
    idle_tick.tick().await;
    let _chan_id: ChannelId = channel.id();

    loop {
        tokio::select! {
            ssh_msg = channel.wait() => {
                match ssh_msg {
                    Some(ChannelMsg::Data { data }) => {
                        last_activity = Instant::now();
                        if out_tx.send(Message::Binary(data.to_vec().into())).await.is_err() {
                            break;
                        }
                    }
                    Some(ChannelMsg::ExtendedData { data, .. }) => {
                        last_activity = Instant::now();
                        if out_tx.send(Message::Binary(data.to_vec().into())).await.is_err() {
                            break;
                        }
                    }
                    Some(ChannelMsg::Eof) | Some(ChannelMsg::Close) | None => {
                        send_control(
                            &out_tx,
                            ServerControlMsg::Closed {
                                reason: "远程终端会话已结束".to_string(),
                            },
                        )
                        .await;
                        break;
                    }
                    Some(_) => {}
                }
            }
            ws_msg = ws_stream.next() => {
                match ws_msg {
                    Some(Ok(Message::Binary(bytes))) => {
                        last_activity = Instant::now();
                        if !bytes.is_empty() && channel.data(bytes.as_ref()).await.is_err() {
                            break;
                        }
                    }
                    Some(Ok(Message::Text(text))) => {
                        if let Ok(ctrl) = serde_json::from_str::<ClientControlMsg>(&text) {
                            match ctrl {
                                ClientControlMsg::Resize { cols, rows } => {
                                    last_activity = Instant::now();
                                    let _ = channel
                                        .window_change(cols.clamp(20, 400), rows.clamp(5, 200), 0, 0)
                                        .await;
                                }
                                ClientControlMsg::Ping { ts } => {
                                    send_control(&out_tx, ServerControlMsg::Pong { ts }).await;
                                }
                                ClientControlMsg::Auth { .. } => {}
                                ClientControlMsg::SftpList { req_id, path } => {
                                    last_activity = Instant::now();
                                    let _ = sftp_tx.try_send(SftpCommand::List { req_id, path });
                                }
                                ClientControlMsg::SftpMkdir { req_id, path } => {
                                    last_activity = Instant::now();
                                    let _ = sftp_tx.try_send(SftpCommand::Mkdir { req_id, path });
                                }
                                ClientControlMsg::SftpRename {
                                    req_id,
                                    old_path,
                                    new_path,
                                } => {
                                    last_activity = Instant::now();
                                    let _ = sftp_tx.try_send(SftpCommand::Rename {
                                        req_id,
                                        old_path,
                                        new_path,
                                    });
                                }
                                ClientControlMsg::SftpRemove {
                                    req_id,
                                    path,
                                    is_dir,
                                } => {
                                    last_activity = Instant::now();
                                    let _ = sftp_tx.try_send(SftpCommand::Remove {
                                        req_id,
                                        path,
                                        is_dir,
                                    });
                                }
                                ClientControlMsg::SftpDownload { req_id, path } => {
                                    last_activity = Instant::now();
                                    let _ = sftp_tx.try_send(SftpCommand::Download { req_id, path });
                                }
                                ClientControlMsg::SftpUploadStart {
                                    req_id,
                                    path,
                                    total_size,
                                } => {
                                    last_activity = Instant::now();
                                    let _ = sftp_tx.try_send(SftpCommand::UploadStart {
                                        req_id,
                                        path,
                                        total_size,
                                    });
                                }
                                ClientControlMsg::SftpUploadChunk {
                                    req_id,
                                    offset,
                                    data_b64,
                                    done,
                                } => {
                                    last_activity = Instant::now();
                                    let _ = sftp_tx.try_send(SftpCommand::UploadChunk {
                                        req_id,
                                        offset,
                                        data_b64,
                                        done,
                                    });
                                }
                                ClientControlMsg::SftpReadText { req_id, path } => {
                                    last_activity = Instant::now();
                                    let _ = sftp_tx.try_send(SftpCommand::ReadText { req_id, path });
                                }
                                ClientControlMsg::SftpWriteText {
                                    req_id,
                                    path,
                                    content,
                                } => {
                                    last_activity = Instant::now();
                                    let _ = sftp_tx.try_send(SftpCommand::WriteText {
                                        req_id,
                                        path,
                                        content,
                                    });
                                }
                                ClientControlMsg::SftpChmod { req_id, path, mode } => {
                                    last_activity = Instant::now();
                                    let _ = sftp_tx.try_send(SftpCommand::Chmod {
                                        req_id,
                                        path,
                                        mode,
                                    });
                                }
                                ClientControlMsg::SftpDownloadArchive { req_id, path } => {
                                    last_activity = Instant::now();
                                    let _ = sftp_tx
                                        .try_send(SftpCommand::DownloadArchive { req_id, path });
                                }
                            }
                        }
                    }
                    Some(Ok(Message::Close(_))) | Some(Err(_)) | None => {
                        break;
                    }
                    Some(Ok(Message::Ping(p))) => {
                        let _ = out_tx.send(Message::Pong(p)).await;
                    }
                    Some(Ok(Message::Pong(_))) => {}
                }
            }
            _ = idle_tick.tick() => {
                if !session_active(&app, user_id, &hash).await {
                    send_control(&out_tx, ServerControlMsg::Closed {
                        reason: "登录会话已失效，终端已断开".to_string(),
                    }).await;
                    break;
                }
                if last_activity.elapsed() >= state.idle_timeout {
                    info!("WebSSH idle timeout: {}", target);
                    send_control(
                        &out_tx,
                        ServerControlMsg::Closed {
                            reason: "终端长时间无操作，已自动断开连接".to_string(),
                        },
                    )
                    .await;
                    break;
                }
            }
        }
    }

    drop(sftp_tx);
    sftp_task.abort();
    let _ = sftp_task.await;
    let _ = channel.close().await;
    let _ = handle
        .disconnect(russh::Disconnect::ByApplication, "", "en")
        .await;
    drop(out_tx);
    let _ = writer_task.await;
    info!("WebSSH disconnected: {}", target);
}

pub(crate) fn issue(
    state: &WebSshState,
    session_hash: &str,
    mut payload: serde_json::Value,
) -> Result<serde_json::Value, crate::response::ApiError> {
    use rand::RngCore;
    let mut nonce = [0u8; 12];
    rand::rngs::OsRng.fill_bytes(&mut nonce);
    let jti = crate::crypto::random_code(32);
    let now = now_unix();
    let exp = now + 60;
    payload["jti"] = serde_json::json!(jti);
    payload["exp"] = serde_json::json!(exp);
    payload["session_hash"] = serde_json::json!(session_hash);
    let cipher = Aes256Gcm::new_from_slice(&state.ticket_key)
        .map_err(|_| crate::response::ApiError::internal("ticket key"))?;
    let encrypted = cipher
        .encrypt(Nonce::from_slice(&nonce), payload.to_string().as_bytes())
        .map_err(|_| crate::response::ApiError::internal("ticket encryption"))?;
    let mut token = nonce.to_vec();
    token.extend(encrypted);
    let mut pending = state.pending_jtis.lock().unwrap_or_else(|e| e.into_inner());
    pending.retain(|_, expires| *expires > now);
    if pending.len() >= 1024 {
        return Err(crate::response::ApiError::new(
            StatusCode::TOO_MANY_REQUESTS,
            10004,
            "待用终端票据过多，请稍后重试",
        ));
    }
    pending.insert(jti, exp);
    Ok(
        serde_json::json!({"ticket":URL_SAFE_NO_PAD.encode(token),"expires_in":60,"ws_path":format!("{}/shell/ws",crate::API_V1)}),
    )
}

#[test]
fn ticket_is_single_use_and_bound_to_active_process_and_session() {
    let state = WebSshState::new("example-test-secret", vec![], 1, 600);
    let payload = serde_json::json!({
        "host": "localhost", "port": 22, "username": "local",
        "auth_type": "password", "cols": 100, "rows": 30
    });
    let ticket = issue(&state, "session-1", payload).unwrap();
    let ticket = decrypt_ticket(&state.ticket_key, ticket["ticket"].as_str().unwrap()).unwrap();
    assert!(!consume_ticket(&state, &ticket, "session-2"));
    assert!(consume_ticket(&state, &ticket, "session-1"));
    assert!(!consume_ticket(&state, &ticket, "session-1"));
    let restarted = WebSshState::new("example-test-secret", vec![], 1, 600);
    assert!(!consume_ticket(&restarted, &ticket, "session-1"));
}
