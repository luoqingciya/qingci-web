//! 与早期部署和恢复包共用同一份 Fernet 密钥。
use crate::response::ApiError;
use fernet::Fernet;
fn cipher() -> Result<Fernet, ApiError> {
    std::env::var("FERNET_KEY")
        .ok()
        .and_then(|key| Fernet::new(key.trim()))
        .ok_or_else(|| ApiError::internal("FERNET_KEY 缺失或无效"))
}
pub fn encrypt(text: &str) -> Result<String, ApiError> {
    Ok(cipher()?.encrypt(text.as_bytes()))
}
pub fn decrypt(text: &str) -> Result<String, ApiError> {
    cipher()?
        .decrypt(text)
        .ok()
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .ok_or_else(|| ApiError::internal("无法使用当前 FERNET_KEY 解密"))
}
