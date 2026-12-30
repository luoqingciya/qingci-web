//! WebAuthn challenge/response；仅服务端可信的来源、RP ID 和已存凭据参与验证。
use super::*;
use crate::crypto::{decrypt_text, encrypt_text};
use crate::edge::{Driver, EDGE};
use reqwest::Url;
use serde_cbor_2::Value as Cbor;
use webauthn_rs_core::{
    proto::{
        AuthenticationState, COSEKey, Credential, CredentialV3, PublicKeyCredential,
        RegisterPublicKeyCredential, RegistrationState, UserVerificationPolicy,
    },
    WebauthnCore,
};

fn bad() -> ApiError {
    err(20001, "Passkey 验证失败")
}
fn expired() -> ApiError {
    err(20001, "挑战已失效，请重新开始")
}

fn verifier(state: &AppState) -> Result<WebauthnCore> {
    let invalid = || err(10500, "Passkey 配置错误，请检查 RP_ID 和 RP_ORIGIN");
    let origin = Url::parse(&env("RP_ORIGIN", "")).map_err(|_| invalid())?;
    let rp = env("RP_ID", "").to_ascii_lowercase();
    let host = origin.host_str().ok_or_else(invalid)?;
    if rp.is_empty()
        || !matches!(origin.scheme(), "https" | "http")
        || !(host == rp || host.ends_with(&format!(".{rp}")))
        || !origin.username().is_empty()
        || origin.password().is_some()
        || origin.query().is_some()
        || origin.fragment().is_some()
        || origin.path() != "/"
    {
        return Err(invalid());
    }
    let mut origins = vec![origin.clone()];
    // 固定信任的来源主机，Nginx 开启 HTTPS 后仅升级协议且保留非默认端口。
    if origin.scheme() == "http"
        && (matches!(
            env("FORCE_HTTPS", "").to_ascii_lowercase().as_str(),
            "1" | "true" | "yes" | "on"
        ) || state.config.cert_dir.join(EDGE.runtime_file()).is_file())
    {
        let mut https = origin;
        https.set_scheme("https").map_err(|_| invalid())?;
        origins.push(https)
    }
    Ok(WebauthnCore::new_unsafe_experts_only(
        &env("RP_NAME", "清辞"),
        &rp,
        origins,
        std::time::Duration::from_secs(60),
        Some(false),
        Some(false),
    ))
}

// 挑战上下文在传给浏览器前以独立用途的密钥认证加密，MySQL 仅存摘要。
// 先原子消费摘要，再验证响应。验证失败也不能跨实例或重启后重复使用。
#[derive(Serialize, Deserialize)]
enum Challenge {
    Register {
        uid: i64,
        session: String,
        first: bool,
        state: RegistrationState,
    },
    Login {
        uid: i64,
        ids: Vec<Vec<u8>>,
        state: AuthenticationState,
    },
}
const PURPOSE: &str = "passkey-challenge-v1";
async fn issue(state: &AppState, mut tx: Tx<'_>, options: Value, challenge: Challenge) -> Result {
    let json = serde_json::to_string(&challenge)
        .map_err(|_| ApiError::internal("serialize passkey state"))?;
    let handle =
        encrypt_text(&state.config.secret_key, PURPOSE, &json).map_err(ApiError::internal)?;
    sqlx::query("DELETE FROM passkey_challenges WHERE expires_at<=UTC_TIMESTAMP()")
        .execute(&mut *tx)
        .await
        .map_err(db)?;
    sqlx::query("INSERT INTO passkey_challenges(challenge_hash,used,expires_at,created_at) VALUES (?,0,UTC_TIMESTAMP()+INTERVAL 300 SECOND,UTC_TIMESTAMP())")
        .bind(sha256_hex(&handle)).execute(&mut *tx).await.map_err(db)?;
    tx.commit().await.map_err(db)?;
    Ok(private_response(
        json!({"publicKey":options,"state":handle}),
    ))
}
async fn consume(state: &AppState, handle: &str) -> Result<Challenge> {
    let n=sqlx::query("UPDATE passkey_challenges SET used=1 WHERE challenge_hash=? AND NOT used AND expires_at>UTC_TIMESTAMP()")
        .bind(sha256_hex(handle)).execute(&state.db).await.map_err(db)?.rows_affected();
    if n != 1 {
        return Err(expired());
    }
    let json = decrypt_text(&state.config.secret_key, PURPOSE, handle).map_err(|_| expired())?;
    serde_json::from_str(&json).map_err(|_| expired())
}

#[derive(sqlx::FromRow)]
struct Saved {
    credential_id: Vec<u8>,
    public_key: Vec<u8>,
    sign_count: i32,
    backup_eligible: bool,
    backup_state: bool,
    transports: Option<String>,
    name: String,
    created_at: NaiveDateTime,
    last_used_at: Option<NaiveDateTime>,
}
fn transports(raw: &Option<String>) -> Vec<&str> {
    raw.as_deref()
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .collect()
}
impl Saved {
    fn credential(&self) -> Result<Credential> {
        let cose: Cbor = serde_cbor_2::from_slice(&self.public_key).map_err(|_| bad())?;
        let key = COSEKey::try_from(&cose).map_err(|_| bad())?;
        let mut cred: Credential = CredentialV3 {
            cred_id: self.credential_id.clone(),
            cred: key,
            counter: self.sign_count.try_into().map_err(|_| bad())?,
            verified: true,
            registration_policy: UserVerificationPolicy::Required,
        }
        .into();
        cred.backup_eligible = self.backup_eligible;
        cred.backup_state = self.backup_state;
        cred.transports = Some(
            transports(&self.transports)
                .iter()
                .filter_map(|t| serde_json::from_value(json!(t)).ok())
                .collect(),
        );
        Ok(cred)
    }
}

async fn records(tx: &mut Tx<'_>, uid: i64) -> Result<Vec<Saved>> {
    sqlx::query_as("SELECT credential_id,public_key,sign_count,backup_eligible,backup_state,transports,name,created_at,last_used_at FROM passkey_credentials WHERE user_id=? ORDER BY id")
        .bind(uid).fetch_all(&mut **tx).await.map_err(db)
}
pub(super) async fn list(State(state): App, actor: AuthUser) -> Result {
    let mut tx = state.db.begin().await.map_err(db)?;
    let items:Vec<_>=records(&mut tx,actor.id).await?.into_iter().map(|s|json!({
        "credential_id":B64.encode(&s.credential_id),"name":s.name,"transports":transports(&s.transports),
        "backup_eligible":s.backup_eligible,"created_at":to_iso8601(s.created_at),"last_used_at":to_iso8601_opt(s.last_used_at)
    })).collect();
    Ok(private_response(json!(items)))
}
fn decode_id(id: &str) -> Result<Vec<u8>> {
    B64.decode(id)
        .ok()
        .filter(|v| (1..=255).contains(&v.len()))
        .ok_or_else(|| ApiError::param_invalid("无效的凭据 ID"))
}
#[derive(Deserialize)]
pub(super) struct Rename {
    name: String,
}
pub(super) async fn rename(
    State(state): App,
    actor: AuthUser,
    client: Client,
    Path(id): Path<String>,
    Json(body): Json<Rename>,
) -> Result {
    if body.name.trim().is_empty() || body.name.chars().count() > 64 {
        return Err(ApiError::param_invalid("请输入 1 到 64 个字符的设备名"));
    }
    let mut tx = state.db.begin().await.map_err(db)?;
    locked_user(&mut tx, Some((&actor, &client))).await?;
    sqlx::query("UPDATE passkey_credentials SET name=? WHERE user_id=? AND credential_id=?")
        .bind(body.name)
        .bind(actor.id)
        .bind(decode_id(&id)?)
        .execute(&mut *tx)
        .await
        .map_err(db)?;
    tx.commit().await.map_err(db)?;
    Ok(private_response(Value::Null))
}
pub(super) async fn remove(
    State(state): App,
    actor: AuthUser,
    client: Client,
    Path(id): Path<String>,
    body: Bytes,
) -> Result {
    let id = decode_id(&id)?;
    let mut tx = state.db.begin().await.map_err(db)?;
    let user = locked_user(&mut tx, Some((&actor, &client))).await?;
    let mut tx = step_up(tx, &user, Step::parse(body)?).await?;
    if records(&mut tx, user.id).await?.len() <= 1 {
        return Err(err(
            20011,
            "至少需要保留一枚 Passkey，请先注册新设备再删除当前设备",
        ));
    }
    sqlx::query("DELETE FROM passkey_credentials WHERE credential_id=? AND user_id=?")
        .bind(id)
        .bind(user.id)
        .execute(&mut *tx)
        .await
        .map_err(db)?;
    audit(
        &mut tx,
        &client,
        "passkey_remove",
        "warning",
        &user.username,
        "admin",
        "移除 Passkey",
    )
    .await?;
    tx.commit().await.map_err(db)?;
    Ok(private_response(Value::Null))
}

pub(super) async fn begin_register(
    State(state): App,
    actor: AuthUser,
    client: Client,
    body: Bytes,
) -> Result {
    let mut tx = state.db.begin().await.map_err(db)?;
    let user = locked_user(&mut tx, Some((&actor, &client))).await?;
    let saved = records(&mut tx, user.id).await?;
    let first = saved.is_empty();
    if !first {
        tx = step_up(tx, &user, Step::parse(body)?).await?
    }
    let verifier = verifier(&state)?;
    let builder = verifier
        .new_challenge_register_builder(
            user.id.to_string().as_bytes(),
            &user.username,
            &user.display_name,
        )
        .map_err(|_| bad())?
        .user_verification_policy(UserVerificationPolicy::Required)
        .exclude_credentials(Some(saved.into_iter().map(|s| s.credential_id).collect()));
    let (options, ctx) = verifier
        .generate_challenge_register(builder)
        .map_err(|_| bad())?;
    issue(
        &state,
        tx,
        json!(options.public_key),
        Challenge::Register {
            uid: user.id,
            session: client.current_hash()?.to_owned(),
            first,
            state: ctx,
        },
    )
    .await
}

#[derive(Deserialize)]
pub(super) struct Finish {
    state: String,
    credential: Value,
    #[serde(default)]
    device_name: String,
}

// 保持原站点的 COSE CBOR 存储格式。只从已校验的 attestation 提取原始公钥，
// 再与验证库返回的公钥和凭据 ID 核对，以支持升级和回滚。
fn registration_data(raw: &[u8], credential: &Credential) -> Result<(Vec<u8>, Vec<u8>, String)> {
    let Cbor::Map(map) = serde_cbor_2::from_slice(raw).map_err(|_| bad())? else {
        return Err(bad());
    };
    let Some(Cbor::Bytes(data)) = map.get(&Cbor::Text("authData".into())) else {
        return Err(bad());
    };
    let Some(Cbor::Text(fmt)) = map.get(&Cbor::Text("fmt".into())) else {
        return Err(bad());
    };
    let end = 55 + credential.cred_id.len();
    if data.get(55..end) != Some(&credential.cred_id[..]) {
        return Err(bad());
    }
    let mut stream = serde_cbor_2::Deserializer::from_slice(&data[end..]);
    let cose = Cbor::deserialize(&mut stream).map_err(|_| bad())?;
    if COSEKey::try_from(&cose).map_err(|_| bad())? != credential.cred {
        return Err(bad());
    }
    Ok((
        serde_cbor_2::to_vec(&cose).map_err(|_| bad())?,
        data[37..53].to_vec(),
        fmt.clone(),
    ))
}

pub(super) async fn finish_register(
    State(state): App,
    actor: AuthUser,
    client: Client,
    Json(input): Json<Finish>,
) -> Result {
    let Challenge::Register {
        uid,
        session,
        first,
        state: ctx,
    } = consume(&state, &input.state).await?
    else {
        return Err(bad());
    };
    if uid != actor.id || session != client.current_hash()? {
        return Err(bad());
    }
    if input.device_name.chars().count() > 64 {
        return Err(ApiError::param_invalid("设备名最长 64 字符"));
    }
    let discoverable = input
        .credential
        .pointer("/clientExtensionResults/credProps/rk")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let rsp: RegisterPublicKeyCredential =
        serde_json::from_value(input.credential).map_err(|_| bad())?;
    if rsp.type_ != "public-key" || rsp.raw_id != decode_id(&rsp.id)? {
        return Err(bad());
    }
    let cred = verifier(&state)?
        .register_credential(&rsp, &ctx, None)
        .map_err(|_| bad())?;
    if !cred.user_verified || cred.cred_id != rsp.raw_id {
        return Err(bad());
    }
    let (key, aaguid, fmt) = registration_data(&rsp.response.attestation_object, &cred)?;
    let counter = i32::try_from(cred.counter).map_err(|_| bad())?;
    let transports: Vec<String> = rsp
        .response
        .transports
        .unwrap_or_default()
        .iter()
        .filter_map(|v| json!(v).as_str().map(String::from))
        .collect();
    let transport = transports.join(",");
    if transport.len() > 255 {
        return Err(bad());
    }
    let mut tx = state.db.begin().await.map_err(db)?;
    locked_user(&mut tx, Some((&actor, &client))).await?;
    if first && !records(&mut tx, uid).await?.is_empty() {
        return Err(expired());
    }
    sqlx::query("INSERT INTO passkey_credentials(user_id,credential_id,public_key,sign_count,transports,name,aaguid,backup_eligible,backup_state,is_discoverable,attestation_fmt,created_at)
                 VALUES(?,?,?,?,?,?,?,?,?,?,?,UTC_TIMESTAMP())")
        .bind(uid).bind(&cred.cred_id).bind(key).bind(counter).bind(transport).bind(&input.device_name).bind(aaguid)
        .bind(cred.backup_eligible).bind(cred.backup_state).bind(discoverable).bind(fmt).execute(&mut *tx).await
        .map_err(|e|if e.as_database_error().is_some_and(|e|e.is_unique_violation()){err(20001,"该 Passkey 已注册")}else{db(e)})?;
    audit(
        &mut tx,
        &client,
        "passkey_register",
        "info",
        &actor.username,
        "admin",
        "注册 Passkey",
    )
    .await?;
    tx.commit().await.map_err(db)?;
    Ok(private_response(
        json!({"credential_id":B64.encode(&cred.cred_id),"device_name":input.device_name,"transports":transports}),
    ))
}

pub(super) async fn begin_login(State(state): App, client: Client) -> Result {
    guard::limit(&state, &client, false).await?;
    let mut tx = state.db.begin().await.map_err(db)?;
    let user = locked_user(&mut tx, None).await?;
    let credentials: Vec<Credential> = records(&mut tx, user.id)
        .await?
        .iter()
        .filter_map(|c| c.credential().ok())
        .collect();
    if credentials.is_empty() {
        return Err(err(20001, "没有可用的 Passkey，请使用密码登录"));
    }
    let ids = credentials.iter().map(|c| c.cred_id.clone()).collect();
    let verifier = verifier(&state)?;
    let builder = verifier
        .new_challenge_authenticate_builder(credentials, Some(UserVerificationPolicy::Required))
        .map_err(|_| bad())?;
    let (options, mut ctx) = verifier
        .generate_challenge_authenticate(builder)
        .map_err(|_| bad())?;
    ctx.set_allowed_credentials(Vec::new());
    issue(
        &state,
        tx,
        json!(options.public_key),
        Challenge::Login {
            uid: user.id,
            ids,
            state: ctx,
        },
    )
    .await
}

pub(super) async fn finish_login(
    State(state): App,
    client: Client,
    Json(input): Json<Finish>,
) -> Result {
    guard::limit(&state, &client, false).await?;
    let Challenge::Login {
        uid,
        ids,
        state: mut ctx,
    } = consume(&state, &input.state).await?
    else {
        return Err(bad());
    };
    let rsp: PublicKeyCredential = serde_json::from_value(input.credential).map_err(|_| bad())?;
    if rsp.type_ != "public-key"
        || rsp.raw_id != decode_id(&rsp.id)?
        || !ids.contains(&rsp.raw_id)
        || rsp
            .get_user_unique_id()
            .is_some_and(|v| v != uid.to_string().as_bytes())
    {
        return Err(bad());
    }
    let mut tx = state.db.begin().await.map_err(db)?;
    let user = locked_user(&mut tx, None).await?;
    if user.id != uid {
        return Err(bad());
    }
    let row = records(&mut tx, uid)
        .await?
        .into_iter()
        .find(|c| c.credential_id == rsp.raw_id)
        .ok_or_else(bad)?;
    ctx.set_allowed_credentials(vec![row.credential()?]);
    let result = verifier(&state)?
        .authenticate_credential(&rsp, &ctx)
        .map_err(|_| bad())?;
    let count = i32::try_from(result.counter()).map_err(|_| bad())?;
    if !result.user_verified()
        || result.cred_id() != &rsp.raw_id
        || ((count > 0 || row.sign_count > 0) && count <= row.sign_count)
    {
        return Err(bad());
    }
    sqlx::query("UPDATE passkey_credentials SET sign_count=?,backup_state=?,last_used_at=UTC_TIMESTAMP() WHERE user_id=? AND credential_id=?")
        .bind(count).bind(result.backup_state()).bind(uid).bind(&rsp.raw_id).execute(&mut *tx).await.map_err(db)?;
    sessions::issue(&state, tx, user, client, "Passkey").await
}
