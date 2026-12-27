use super::*;

pub fn verify_password(password: &str, hash: &str) -> bool {
    password.len() <= 72 && !password.is_empty() && bcrypt::verify(password, hash).unwrap_or(false)
}

static PASSWORD_SLOTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(4);

pub(super) async fn blocking<T, F>(work: F) -> Result<T>
where
    T: Send + 'static,
    F: FnOnce() -> T + Send + 'static,
{
    // 不为 bcrypt 建立无界等待队列。即使请求已取消，计算结束后才释放名额。
    let permit = PASSWORD_SLOTS
        .try_acquire()
        .map_err(|_| err(10004, "身份验证繁忙，请稍后重试"))?;
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        work()
    })
    .await
    .map_err(|_| ApiError::internal("password verifier unavailable"))
}

pub(super) async fn matches(user: &User, pw: String) -> Result<bool> {
    let hash = user
        .password_hash
        .clone()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| err(20010, "该账号尚未设置密码，请使用 Passkey 登录"))?;
    blocking(move || verify_password(&pw, &hash)).await
}

fn strength(pw: &str, name: &str) -> Result<()> {
    const COMMON: &[&str] = &[
        "password",
        "password1",
        "password123",
        "passw0rd",
        "p@ssw0rd",
        "1234567890",
        "12345678901",
        "123456789012",
        "qwertyuiop",
        "qwerty123456",
        "iloveyou",
        "admin123456",
        "administrator",
        "letmein123456",
        "welcome123456",
        "abc123456789",
        "a1234567890",
        "1qaz2wsx3edc",
        "qazwsxedc123",
        "asdfghjkl123",
        "zhangsan123",
        "wang123456789",
        "woaini1314520",
        "5201314520a",
        "adminadmin",
        "changeme123",
        "test1234567890",
        "qingci123456",
    ];
    let lower = pw.to_lowercase();
    let message = if pw.chars().count() < 10 {
        "密码至少需要 10 位"
    } else if pw.len() > 72 {
        "密码过长，UTF-8 编码后不能超过 72 字节"
    } else if pw.trim() != pw {
        "密码首尾不能有空白字符"
    } else if lower == name.to_lowercase() {
        "密码不能与用户名相同"
    } else if COMMON.contains(&lower.as_str()) {
        "这是常见弱口令，请换一个"
    } else if pw.chars().all(|c| pw.starts_with(c)) {
        "密码不能是同一个字符的重复"
    } else if [
        "0123456789",
        "abcdefghijklmnopqrstuvwxyz",
        "qwertyuiop",
        "asdfghjkl",
        "zxcvbnm",
    ]
    .iter()
    .any(|s| s.contains(&lower) || s.chars().rev().collect::<String>().contains(&lower))
    {
        "密码不能是连续的顺序字符"
    } else {
        return Ok(());
    };
    Err(err(20008, message))
}

async fn hash(pw: String) -> Result<String> {
    blocking(move || bcrypt::hash(pw, bcrypt::DEFAULT_COST))
        .await?
        .map_err(|_| ApiError::internal("password hashing failed"))
}

#[derive(Deserialize)]
pub(super) struct Setup {
    username: String,
    display_name: String,
    password: String,
    setup_token: Option<String>,
}

pub(super) async fn setup(State(state): App, client: Client, Json(input): Json<Setup>) -> Result {
    let existing: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users")
        .fetch_one(&state.db)
        .await
        .map_err(db)?;
    if existing != 0 {
        return Err(err(20004, "初始化已完成"));
    }
    let expected = env("SETUP_TOKEN", "");
    if !expected.is_empty()
        && !bool::from(
            expected
                .as_bytes()
                .ct_eq(input.setup_token.unwrap_or_default().as_bytes()),
        )
    {
        guard::limit(&state, &client, false).await?;
        return Err(ApiError::forbidden("引导口令不正确"));
    }
    if !(3..=64).contains(&input.username.len())
        || !input
            .username
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
        || input.display_name.trim().is_empty()
        || input.display_name.chars().count() > 64
    {
        return Err(ApiError::param_invalid("请检查用户名和显示名"));
    }
    strength(&input.password, &input.username)?;
    let hashed = hash(input.password).await?;
    let mut tx = state.db.begin().await.map_err(db)?;
    // 并发首次初始化交给 users.singleton 唯一索引裁决，避免空表间隙锁死锁。
    sqlx::query("INSERT INTO users(singleton,username,display_name,password_hash,password_changed_at,created_at)
                 VALUES(1,?,?,?,UTC_TIMESTAMP(),UTC_TIMESTAMP())")
        .bind(input.username).bind(input.display_name).bind(hashed)
        .execute(&mut *tx).await.map_err(|e|
            if e.as_database_error().is_some_and(|e|e.is_unique_violation()) {err(20004,"初始化已完成")}else{db(e)})?;
    let user = locked_user(&mut tx, None).await?;
    sessions::issue(&state, tx, user, client, "setup").await
}

#[derive(Deserialize)]
pub(super) struct Login {
    password: String,
}

fn recheck_login(snapshot: &User, current: &User) -> Result<()> {
    current.unlocked()?;
    if current.id != snapshot.id || current.password_hash != snapshot.password_hash {
        // 计算期间密码被更换，旧结果不能用于发放凭据或给新密码累计失败。
        return Err(err(20007, "账号或密码不正确"));
    }
    Ok(())
}

pub(super) async fn login(State(state): App, client: Client, Json(input): Json<Login>) -> Result {
    guard::limit(&state, &client, true).await?;
    // 读取快照后释放连接，避免 bcrypt 占用连接或阻塞其他认证操作的用户行锁。
    let snapshot: User = sqlx::query_as(
        "SELECT id,username,display_name,password_hash,locked_until,failed_login_count
         FROM users ORDER BY id LIMIT 1",
    )
    .fetch_optional(&state.db)
    .await
    .map_err(db)?
    .ok_or_else(ApiError::unauthenticated)?;
    snapshot.unlocked()?;
    let accepted = matches(&snapshot, input.password).await?;
    let mut tx = state.db.begin().await.map_err(db)?;
    let user = locked_user(&mut tx, None).await?;
    recheck_login(&snapshot, &user)?;
    guard::ensure_allowed(&mut *tx, &client).await?;
    if !accepted {
        return Err(guard::failure(tx, &user, Some(&client), 20007, "账号或密码不正确").await);
    }
    if second::enabled(&mut tx, user.id).await? {
        return second::pending(&state, tx, user.id).await;
    }
    sessions::issue(&state, tx, user, client, "密码").await
}

#[derive(Deserialize)]
pub(super) struct Change {
    new_password: String,
    current_password: Option<String>,
    totp_code: Option<String>,
}

pub(super) async fn change(
    State(state): App,
    actor: AuthUser,
    client: Client,
    Json(body): Json<Change>,
) -> Result {
    strength(&body.new_password, &actor.username)?;
    let mut tx = state.db.begin().await.map_err(db)?;
    let user = locked_user(&mut tx, Some((&actor, &client))).await?;
    if user.password_hash.as_deref().is_some_and(|s| !s.is_empty()) {
        if body.current_password.as_deref().is_none_or(str::is_empty)
            && body.totp_code.as_deref().is_none_or(str::is_empty)
        {
            return Err(err(20007, "请填写当前密码，或使用验证器动态码"));
        }
        tx = step_up(
            tx,
            &user,
            Step {
                password: body.current_password,
                totp_code: body.totp_code,
            },
        )
        .await?;
    }
    let password = hash(body.new_password).await?;
    sqlx::query("UPDATE users SET password_hash=?,password_changed_at=UTC_TIMESTAMP(),failed_login_count=0,locked_until=NULL WHERE id=?")
        .bind(password).bind(user.id).execute(&mut *tx).await.map_err(db)?;
    sqlx::query("DELETE FROM pending_2fa_tokens WHERE user_id=?")
        .bind(user.id)
        .execute(&mut *tx)
        .await
        .map_err(db)?;
    sqlx::query("DELETE FROM passkey_challenges")
        .execute(&mut *tx)
        .await
        .map_err(db)?;
    let revoked = sessions::delete_others(&mut tx, &client, user.id).await?;
    let new_token = random_token();
    let (created, expires): (NaiveDateTime, NaiveDateTime) = sqlx::query_as(
        "SELECT created_at,expires_at FROM sessions WHERE token_hash=? AND user_id=?",
    )
    .bind(client.current_hash()?)
    .bind(user.id)
    .fetch_one(&mut *tx)
    .await
    .map_err(db)?;
    let limit = created + Duration::days(state.config.session_max_age_days);
    let age = (expires.min(limit) - Utc::now().naive_utc()).num_seconds();
    if age <= 0 {
        return Err(ApiError::unauthenticated());
    }
    sqlx::query("UPDATE sessions SET token_hash=?,last_seen_at=UTC_TIMESTAMP() WHERE token_hash=? AND user_id=?")
        .bind(sha256_hex(&new_token)).bind(client.current_hash()?).bind(user.id).execute(&mut *tx).await.map_err(db)?;
    let mut response = private_response(json!({"sessions_revoked":revoked}));
    sessions::cookie(&state, &mut response, &new_token, age)?;
    audit(
        &mut tx,
        &client,
        "password_change",
        "warning",
        &user.username,
        "admin",
        "修改密码并轮换会话",
    )
    .await?;
    tx.commit().await.map_err(db)?;
    Ok(response)
}

#[test]
fn password_strength() {
    for s in [
        "admin123456",
        "不".repeat(25).as_str(),
        "abcdefghij",
        "password123",
        "xyz",
        "zzzzzzzzzz",
        " passwordphrase",
        "TESTACCOUNT",
    ] {
        assert!(strength(s, "testaccount").is_err());
    }
    assert!(strength("两行诗还是三行诗，今天呢。", "alice").is_ok());
}

#[test]
fn login_result_requires_the_same_unlocked_account_and_password() {
    use axum::response::IntoResponse;

    let account = || User {
        id: 1,
        username: "test".into(),
        display_name: "Test".into(),
        password_hash: Some("snapshot".into()),
        failed_login_count: 0,
        locked_until: None,
    };
    let snapshot = account();
    let mut current = account();
    current.failed_login_count = 2;
    assert!(recheck_login(&snapshot, &current).is_ok());
    current.password_hash = Some("rotated".into());
    assert!(recheck_login(&snapshot, &current).is_err());
    current.password_hash = None;
    assert!(recheck_login(&snapshot, &current).is_err());
    current = account();
    current.id += 1;
    assert!(recheck_login(&snapshot, &current).is_err());
    current = account();
    current.locked_until = Some(Utc::now().naive_utc() + Duration::minutes(1));
    let denied = recheck_login(&snapshot, &current).unwrap_err();
    assert_eq!(
        denied.into_response().status(),
        StatusCode::TOO_MANY_REQUESTS
    );
}

#[tokio::test]
async fn busy_password_workers_reject_extra_work_and_recover() {
    use axum::response::IntoResponse;

    let all = PASSWORD_SLOTS.try_acquire_many(4).unwrap();
    let busy = tokio::time::timeout(std::time::Duration::from_secs(1), blocking(|| ()))
        .await
        .expect("a saturated queue must not wait for a worker")
        .unwrap_err();
    assert_eq!(busy.into_response().status(), StatusCode::TOO_MANY_REQUESTS);
    drop(all);
    assert!(blocking(|| true).await.unwrap());
}

/// 本机运维 CLI 使用。与浏览器改密的区别是连当前会话也一并作废。
pub async fn reset_password(state: &AppState, password: String) -> Result<u64> {
    let mut tx = state.db.begin().await.map_err(db)?;
    let user = locked_user(&mut tx, None).await?;
    strength(&password, &user.username)?;
    let hash = hash(password).await?;
    sqlx::query("UPDATE users SET password_hash=?,password_changed_at=UTC_TIMESTAMP(),failed_login_count=0,locked_until=NULL WHERE id=?")
        .bind(hash).bind(user.id).execute(&mut *tx).await.map_err(db)?;
    let count = sqlx::query("DELETE FROM sessions WHERE user_id=?")
        .bind(user.id)
        .execute(&mut *tx)
        .await
        .map_err(db)?
        .rows_affected();
    sqlx::query("DELETE FROM pending_2fa_tokens WHERE user_id=?")
        .bind(user.id)
        .execute(&mut *tx)
        .await
        .map_err(db)?;
    sqlx::query("DELETE FROM passkey_challenges")
        .execute(&mut *tx)
        .await
        .map_err(db)?;
    tx.commit().await.map_err(db)?;
    Ok(count)
}
