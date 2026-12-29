use super::*;
use crate::secrets;
use data_encoding::BASE32_NOPAD;
use hmac::{Hmac, Mac};
use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
use sha2::Sha256;
use totp_rs::{Algorithm, TOTP};

pub(super) async fn enabled(tx: &mut Tx<'_>, uid: i64) -> Result<bool> {
    let count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM totp_secrets WHERE user_id=? AND confirmed")
            .bind(uid)
            .fetch_one(&mut **tx)
            .await
            .map_err(db)?;
    Ok(count > 0)
}

fn timestep(ciphertext: &[u8], code: &str) -> Result<Option<i64>> {
    let invalid = || {
        err(10500,"TOTP 密钥无法解密。请改用 Passkey 或恢复码登录。如刚恢复过备份，请核对旧站的 FERNET_KEY。")
    };
    let plain = secrets::decrypt(std::str::from_utf8(ciphertext).map_err(|_| invalid())?)
        .map_err(|_| invalid())?;
    let key = BASE32_NOPAD
        .decode(plain.trim_end_matches('=').to_uppercase().as_bytes())
        .map_err(|_| invalid())?;
    let otp = TOTP::new(Algorithm::SHA1, 6, 1, 30, key).map_err(|_| invalid())?;
    let now = Utc::now().timestamp() / 30;
    Ok((now - 1..=now + 1).find(|i| {
        bool::from(
            otp.generate((*i * 30) as u64)
                .as_bytes()
                .ct_eq(code.trim().as_bytes()),
        )
    }))
}

pub(super) async fn check_totp(
    tx: &mut Tx<'_>,
    uid: i64,
    code: &str,
) -> Result<Option<&'static str>> {
    let record:Option<(i64,Vec<u8>)>=sqlx::query_as("SELECT id,secret_encrypted FROM totp_secrets WHERE user_id=? AND confirmed LIMIT 1 FOR UPDATE")
        .bind(uid).fetch_optional(&mut **tx).await.map_err(db)?;
    let Some((id, secret)) = record else {
        return Ok(Some("账号未绑定 TOTP"));
    };
    let Some(step) = timestep(&secret, code)? else {
        return Ok(Some("TOTP 验证失败"));
    };
    let claimed=sqlx::query("UPDATE totp_secrets SET last_used_timestep=? WHERE id=? AND confirmed AND (last_used_timestep IS NULL OR last_used_timestep<?)")
        .bind(step).bind(id).bind(step).execute(&mut **tx).await.map_err(db)?.rows_affected();
    Ok((claimed == 0).then_some("该动态码已被使用，请等待下一个"))
}

pub(super) async fn setup(State(state): App, actor: AuthUser, client: Client) -> Result {
    let mut tx = state.db.begin().await.map_err(db)?;
    let user = locked_user(&mut tx, Some((&actor, &client))).await?;
    if enabled(&mut tx, user.id).await? {
        return Err(err(20002, "TOTP 已绑定，如需重绑请先解绑"));
    }
    let mut random = [0u8; 20];
    OsRng.fill_bytes(&mut random);
    let secret = BASE32_NOPAD.encode(&random);
    let issuer = env("TOTP_ISSUER", "清辞");
    let issuer_url = utf8_percent_encode(&issuer, NON_ALPHANUMERIC);
    let uri = format!(
        "otpauth://totp/{issuer_url}:{}?secret={secret}&issuer={issuer_url}",
        user.username
    );
    sqlx::query("DELETE FROM totp_secrets WHERE user_id=? AND NOT confirmed")
        .bind(user.id)
        .execute(&mut *tx)
        .await
        .map_err(db)?;
    sqlx::query("INSERT INTO totp_secrets(user_id,secret_encrypted,confirmed,created_at) VALUES(?,?,0,UTC_TIMESTAMP())")
        .bind(user.id).bind(secrets::encrypt(&secret)?.as_bytes()).execute(&mut *tx).await.map_err(db)?;
    tx.commit().await.map_err(db)?;
    Ok(private_response(
        json!({"secret":secret,"issuer":issuer,"otpauth_uri":uri}),
    ))
}

#[derive(Deserialize)]
pub(super) struct Confirm {
    code: String,
}

pub(super) async fn confirm(
    State(state): App,
    actor: AuthUser,
    client: Client,
    Json(body): Json<Confirm>,
) -> Result {
    let mut tx = state.db.begin().await.map_err(db)?;
    let user = locked_user(&mut tx, Some((&actor, &client))).await?;
    if enabled(&mut tx, user.id).await? {
        return Err(err(20002, "TOTP 已绑定，如需重绑请先解绑"));
    }
    let record:Option<(i64,Vec<u8>)>=sqlx::query_as("SELECT id,secret_encrypted FROM totp_secrets WHERE user_id=? AND NOT confirmed LIMIT 1 FOR UPDATE")
        .bind(user.id).fetch_optional(&mut *tx).await.map_err(db)?;
    let (id, secret) = record.ok_or_else(|| err(20002, "尚未开始绑定 TOTP"))?;
    if timestep(&secret, &body.code)?.is_none() {
        return Err(err(20002, "TOTP 验证失败"));
    }
    sqlx::query("UPDATE totp_secrets SET confirmed=1 WHERE id=?")
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(db)?;
    issue_codes(tx, user.id).await
}

pub(super) async fn disable(
    State(state): App,
    actor: AuthUser,
    client: Client,
    body: Bytes,
) -> Result {
    let mut tx = state.db.begin().await.map_err(db)?;
    let user = locked_user(&mut tx, Some((&actor, &client))).await?;
    let mut tx = step_up(tx, &user, Step::parse(body)?).await?;
    for table in ["totp_secrets", "recovery_codes", "pending_2fa_tokens"] {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "DELETE FROM {table} WHERE user_id=?"
        )))
        .bind(user.id)
        .execute(&mut *tx)
        .await
        .map_err(db)?;
    }
    tx.commit().await.map_err(db)?;
    Ok(private_response(Value::Null))
}

pub(super) async fn regenerate(
    State(state): App,
    actor: AuthUser,
    client: Client,
    body: Bytes,
) -> Result {
    let mut tx = state.db.begin().await.map_err(db)?;
    let user = locked_user(&mut tx, Some((&actor, &client))).await?;
    let mut tx = step_up(tx, &user, Step::parse(body)?).await?;
    if !enabled(&mut tx, user.id).await? {
        return Err(err(20002, "请先绑定 TOTP 再生成恢复码"));
    }
    issue_codes(tx, user.id).await
}

fn recovery_code() -> String {
    const CHARSET: &[u8; 32] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    let mut bytes = [0u8; 8];
    OsRng.fill_bytes(&mut bytes);
    let mut code: String = bytes
        .into_iter()
        .map(|b| CHARSET[usize::from(b % 32)] as char)
        .collect();
    code.insert(4, '-');
    code
}

async fn issue_codes(mut tx: Tx<'_>, uid: i64) -> Result {
    let (plain, hashes) = password::blocking(|| {
        let codes: Vec<_> = (0..8).map(|_| recovery_code()).collect();
        let hashes = codes
            .iter()
            .map(|code| bcrypt::hash(code, bcrypt::DEFAULT_COST))
            .collect::<std::result::Result<Vec<_>, _>>();
        (codes, hashes)
    })
    .await?;
    let hashes = hashes.map_err(|_| ApiError::internal("recovery code hashing failed"))?;
    sqlx::query("DELETE FROM recovery_codes WHERE user_id=?")
        .bind(uid)
        .execute(&mut *tx)
        .await
        .map_err(db)?;
    for hash in hashes {
        sqlx::query("INSERT INTO recovery_codes(user_id,code_hash,used,created_at) VALUES(?,?,0,UTC_TIMESTAMP())")
            .bind(uid).bind(hash).execute(&mut *tx).await.map_err(db)?;
    }
    tx.commit().await.map_err(db)?;
    Ok(private_response(
        json!({"recovery_codes":plain,"recovery_codes_notice":"恢复码仅显示这一次，请立即保存"}),
    ))
}

async fn use_recovery(tx: &mut Tx<'_>, uid: i64, code: &str) -> Result<bool> {
    let code = code.trim().to_ascii_uppercase();
    if !(4..=32).contains(&code.len()) {
        return Ok(false);
    }
    let codes:Vec<(i64,String)>=sqlx::query_as("SELECT id,code_hash FROM recovery_codes WHERE user_id=? AND NOT used ORDER BY id FOR UPDATE")
        .bind(uid).fetch_all(&mut **tx).await.map_err(db)?;
    let id = password::blocking(move || {
        codes
            .into_iter()
            .find(|(_, hash)| verify_password(&code, hash))
            .map(|(id, _)| id)
    })
    .await?;
    let Some(id) = id else { return Ok(false) };
    Ok(sqlx::query(
        "UPDATE recovery_codes SET used=1,used_at=UTC_TIMESTAMP() WHERE id=? AND NOT used",
    )
    .bind(id)
    .execute(&mut **tx)
    .await
    .map_err(db)?
    .rows_affected()
        == 1)
}

// 兼容旧版 HMAC 签名令牌。数据库摘要是额外的、跨实例共享的单次使用约束。
fn signer(secret: &str) -> Hmac<Sha256> {
    let key = crate::crypto::derive_key_32(secret, "pending-2fa");
    Hmac::<Sha256>::new_from_slice(hex::encode(key).as_bytes()).expect("HMAC key")
}

fn sign(secret: &str, uid: i64) -> String {
    let payload =
        json!({"exp":Utc::now().timestamp()+300,"uid":uid,"scope":"totp","jti":random_token()})
            .to_string();
    let mut mac = signer(secret);
    mac.update(payload.as_bytes());
    format!(
        "{}.{}",
        B64.encode(payload),
        B64.encode(mac.finalize().into_bytes())
    )
}

fn parse(secret: &str, token: &str) -> Option<i64> {
    if token.len() > 1024 {
        return None;
    }
    let (payload, sig) = token.split_once('.')?;
    let bytes = B64.decode(payload).ok()?;
    let mut mac = signer(secret);
    mac.update(&bytes);
    mac.verify_slice(&B64.decode(sig).ok()?).ok()?;
    let claims: Value = serde_json::from_slice(&bytes).ok()?;
    if claims["scope"] != "totp" || claims["exp"].as_i64()? <= Utc::now().timestamp() {
        return None;
    }
    claims["uid"].as_i64()
}

pub(super) async fn pending(state: &AppState, mut tx: Tx<'_>, uid: i64) -> Result {
    let token = sign(&state.config.secret_key, uid);
    sqlx::query("DELETE FROM pending_2fa_tokens WHERE expires_at<=UTC_TIMESTAMP()")
        .execute(&mut *tx)
        .await
        .map_err(db)?;
    sqlx::query("INSERT INTO pending_2fa_tokens(user_id,token_hash,used,attempts,expires_at,created_at) VALUES(?,?,0,0,UTC_TIMESTAMP()+INTERVAL 300 SECOND,UTC_TIMESTAMP())")
        .bind(uid).bind(sha256_hex(&token)).execute(&mut *tx).await.map_err(db)?;
    tx.commit().await.map_err(db)?;
    Ok(private_response(
        json!({"status":"totp_required","pending_token":token,"methods":["totp","recovery_code"]}),
    ))
}

#[derive(Deserialize)]
pub(super) struct Verify {
    pending_token: String,
    code: String,
}

async fn verify_second(
    state: Arc<AppState>,
    client: Client,
    body: Verify,
    recovery: bool,
) -> Result {
    guard::limit(&state, &client, true).await?;
    let invalid = || err(20000, "第二因子令牌无效或已过期");
    let uid = parse(&state.config.secret_key, &body.pending_token).ok_or_else(invalid)?;
    let hash = sha256_hex(&body.pending_token);
    let mut tx = state.db.begin().await.map_err(db)?;
    let user = locked_user(&mut tx, None).await?;
    if user.id != uid {
        return Err(invalid());
    }
    let claimed=sqlx::query("UPDATE pending_2fa_tokens SET attempts=attempts+1 WHERE user_id=? AND token_hash=? AND NOT used AND attempts<5 AND expires_at>UTC_TIMESTAMP()")
        .bind(uid).bind(&hash).execute(&mut *tx).await.map_err(db)?.rows_affected();
    if claimed == 0 {
        return Err(invalid());
    }
    user.unlocked()?;
    let method = if recovery {
        if !use_recovery(&mut tx, uid, &body.code).await? {
            return Err(
                guard::failure(tx, &user, Some(&client), 20003, "恢复码无效或已使用").await,
            );
        }
        "恢复码"
    } else {
        if let Some(msg) = check_totp(&mut tx, uid, &body.code).await? {
            return Err(guard::failure(tx, &user, Some(&client), 20002, msg).await);
        }
        "密码 + TOTP"
    };
    let used=sqlx::query("UPDATE pending_2fa_tokens SET used=1 WHERE user_id=? AND token_hash=? AND NOT used AND expires_at>UTC_TIMESTAMP()")
        .bind(uid).bind(hash).execute(&mut *tx).await.map_err(db)?.rows_affected();
    if used != 1 {
        return Err(invalid());
    }
    sessions::issue(&state, tx, user, client, method).await
}
pub(super) async fn verify(State(state): App, client: Client, Json(input): Json<Verify>) -> Result {
    verify_second(state, client, input, false).await
}
pub(super) async fn recover(
    State(state): App,
    client: Client,
    Json(input): Json<Verify>,
) -> Result {
    verify_second(state, client, input, true).await
}

#[test]
fn pending_signatures_and_scope() {
    let token = sign("test", 17);
    assert_eq!(parse("test", &token), Some(17));
    assert_eq!(parse("different", &token), None);
    assert_eq!(parse("test", &format!("{token}A")), None);
    assert_eq!(recovery_code().len(), 9);
}
