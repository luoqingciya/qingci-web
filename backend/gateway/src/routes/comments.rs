//! Public responses deliberately use a separate projection from the moderation queue.
use crate::{
    auth::AuthUser,
    identity::Client,
    modules::portal::try_read_modules,
    operations::{audit, kv, set_kv},
    response::{ok, page_response, to_iso8601, ApiError, PageParams, RawPageQuery},
    secrets, AppState,
};
use axum::{
    extract::{DefaultBodyLimit, Path, Query, State},
    routing::{get, patch, post},
    Json, Router,
};
use chrono::NaiveDateTime;
use hmac::{Hmac, Mac};
use regex::Regex;
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::Sha256;
use std::sync::{Arc, LazyLock};

type Shared = Arc<AppState>;
type Reply = Result<Json<Value>, ApiError>;
const RULES: &str = "comment_filter";
const PUBLISHED: &str =
    "SELECT id FROM posts WHERE id=? AND status=1 AND published_at<=UTC_TIMESTAMP()";
static LINK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)(?:https?\s*:|www\.|mailto:|[\w-]+(?:\.[\w-]+)*\.[a-z]{2,}\b|<[/!a-z]|\[url[=\]])",
    )
    .unwrap()
});

pub fn router() -> Router<Shared> {
    Router::new()
        .route("/blog/posts/{post_id}/comments", get(list))
        .route("/blog/comments", post(submit))
        .route("/blog/admin/comments", get(queue))
        .route("/blog/admin/comments/{id}", patch(review).delete(remove))
        .route("/blog/admin/comment-filter", get(get_rules).put(save_rules))
        .layer(DefaultBodyLimit::max(24 * 1024))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Submission {
    post_id: i64,
    nickname: String,
    email: String,
    body: String,
    #[serde(default)]
    website: String,
}

fn normalized(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_whitespace())
        .flat_map(char::to_lowercase)
        .collect()
}

fn validate(input: &Submission, words: &[String]) -> Result<(), ApiError> {
    let name = input.nickname.trim();
    let email = input.email.trim();
    let text = input.body.trim();
    if !input.website.is_empty() {
        return Err(ApiError::param_invalid("请检查留言内容"));
    }
    if !(1..=32).contains(&name.chars().count()) || name.contains(['\n', '\r', '@']) {
        return Err(ApiError::param_invalid(
            "昵称需为 1 至 32 个字符，请勿填写邮箱",
        ));
    }
    if email.len() > 254
        || email.parse::<lettre::Address>().is_err()
        || !email
            .rsplit_once('@')
            .is_some_and(|(_, domain)| domain.contains('.') && !domain.ends_with('.'))
    {
        return Err(ApiError::param_invalid("请填写有效的邮箱地址"));
    }
    if !(1..=1000).contains(&text.chars().count()) {
        return Err(ApiError::param_invalid("留言需为 1 至 1000 个字符"));
    }
    for part in [name, text] {
        if part.chars().any(|c|(c.is_control() && !matches!(c,'\n'|'\r'|'\t')) ||
            matches!(c,'\u{200b}'..='\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2060}'..='\u{206f}'|'\u{feff}')) ||
            LINK.is_match(part) {
            return Err(ApiError::param_invalid("留言和昵称仅支持纯文本，请移除链接、标签及隐藏字符"));
        }
        let plain = normalized(part);
        if words.iter().any(|word| plain.contains(&normalized(word))) {
            return Err(ApiError::param_invalid("内容未通过站点过滤，请修改后重试"));
        }
    }
    Ok(())
}

async fn rules(s: &AppState) -> Result<Vec<String>, ApiError> {
    let data = kv(s, RULES).await?;
    if data == json!({}) {
        return Ok(vec![]);
    }
    serde_json::from_value(data["words"].clone())
        .map_err(|_| ApiError::internal("留言过滤规则无效"))
}

async fn get_rules(_: AuthUser, State(s): State<Shared>) -> Reply {
    Ok(ok(json!({"words":rules(&s).await?})))
}

#[derive(Deserialize)]
struct Rules {
    words: Vec<String>,
}

async fn save_rules(
    user: AuthUser,
    State(s): State<Shared>,
    client: Client,
    Json(input): Json<Rules>,
) -> Reply {
    let mut words = Vec::new();
    for raw in input.words {
        let word = normalized(&raw);
        if word.is_empty() || words.contains(&word) {
            continue;
        }
        if words.len() >= 100 || word.chars().count() > 32 {
            return Err(ApiError::param_invalid(
                "最多 100 条过滤词，每条不超过 32 个字符",
            ));
        }
        words.push(word)
    }
    let data = json!({"words":words});
    set_kv(&mut *s.db.acquire().await?, RULES, &data).await?;
    audit(
        &s,
        "blog",
        "comment_filter_update",
        &user.username,
        &client.ip,
        "",
        &format!("{} 条", words.len()),
    )
    .await;
    Ok(ok(data))
}

async fn require_blog(s: &AppState) -> Result<(), ApiError> {
    if !try_read_modules(s).await?.enable_blog {
        return Err(ApiError::post_not_found());
    }
    Ok(())
}

async fn submit(State(s): State<Shared>, Json(input): Json<Submission>) -> Reply {
    require_blog(&s).await?;
    validate(&input, &rules(&s).await?)?;
    let name = input.nickname.trim();
    let text = input.body.trim();
    let mut tx = s.db.begin().await?;
    sqlx::query_scalar::<_, i64>(
        "SELECT id FROM posts WHERE id=? AND status=1 AND published_at<=UTC_TIMESTAMP() FOR SHARE",
    )
    .bind(input.post_id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(ApiError::post_not_found)?;
    let mut mac = Hmac::<Sha256>::new_from_slice(s.config.secret_key.as_bytes()).expect("HMAC key");
    mac.update(
        format!(
            "comment:{}\0{}\0{}\0{}",
            input.post_id,
            normalized(name),
            input.email.trim().to_lowercase(),
            normalized(text)
        )
        .as_bytes(),
    );
    let result = sqlx::query(
        "INSERT INTO post_comments(post_id,nickname,email_encrypted,body,fingerprint,created_at)
         VALUES (?,?,?,?,?,UTC_TIMESTAMP())",
    )
    .bind(input.post_id)
    .bind(name)
    .bind(secrets::encrypt(input.email.trim())?)
    .bind(text)
    .bind(hex::encode(mac.finalize().into_bytes()))
    .execute(&mut *tx)
    .await;
    // Duplicate submissions get the same receipt, without revealing whether an address has posted.
    match result {
        Ok(_) => tx.commit().await?,
        Err(sqlx::Error::Database(e)) if e.is_unique_violation() => tx.rollback().await?,
        Err(e) => return Err(e.into()),
    }
    Ok(ok(json!({"received":true})))
}

#[derive(sqlx::FromRow)]
struct Comment {
    id: i64,
    nickname: String,
    body: String,
    created_at: NaiveDateTime,
}

impl Comment {
    fn public(self) -> Value {
        json!({
            "id": self.id, "nickname": self.nickname, "body": self.body,
            "created_at": to_iso8601(self.created_at),
        })
    }
}

async fn list(
    State(s): State<Shared>,
    Path(id): Path<i64>,
    Query(raw): Query<RawPageQuery>,
) -> Reply {
    require_blog(&s).await?;
    let params = PageParams::from_raw(&raw)?;
    let mut tx = s.db.begin().await?;
    sqlx::query_scalar::<_, i64>(PUBLISHED)
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(ApiError::post_not_found)?;
    let total =
        sqlx::query_scalar("SELECT COUNT(*) FROM post_comments WHERE post_id=? AND status=1")
            .bind(id)
            .fetch_one(&mut *tx)
            .await?;
    let rows = sqlx::query_as::<_, Comment>(
        "SELECT id,nickname,body,created_at FROM post_comments
         WHERE post_id=? AND status=1 ORDER BY id DESC LIMIT ? OFFSET ?",
    )
    .bind(id)
    .bind(params.limit())
    .bind(params.offset())
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(page_response(
        rows.into_iter().map(Comment::public).collect(),
        total,
        &params,
    ))
}

#[derive(Deserialize)]
struct Queue {
    status: i8,
    #[serde(flatten)]
    page: RawPageQuery,
}

#[derive(sqlx::FromRow)]
struct ReviewItem {
    #[sqlx(flatten)]
    comment: Comment,
    email_encrypted: String,
    title: String,
    slug: String,
    post_id: i64,
    visible: i64,
}

async fn queue(_: AuthUser, State(s): State<Shared>, Query(q): Query<Queue>) -> Reply {
    if !(0..=2).contains(&q.status) {
        return Err(ApiError::param_invalid("无效的审核状态"));
    }
    let params = PageParams::from_raw(&q.page)?;
    let total = sqlx::query_scalar("SELECT COUNT(*) FROM post_comments WHERE status=?")
        .bind(q.status)
        .fetch_one(&s.db)
        .await?;
    let rows = sqlx::query_as::<_, ReviewItem>(
        "SELECT c.id,c.nickname,c.body,c.created_at,c.email_encrypted,c.post_id,p.title,p.slug,
                CAST(IF(p.status=1 AND p.published_at<=UTC_TIMESTAMP(),1,0) AS SIGNED) AS visible
         FROM post_comments c JOIN posts p ON c.post_id=p.id
         WHERE c.status=? ORDER BY c.id DESC LIMIT ? OFFSET ?",
    )
    .bind(q.status)
    .bind(params.limit())
    .bind(params.offset())
    .fetch_all(&s.db)
    .await?;
    let items = rows
        .into_iter()
        .map(|r| {
            let mut item = r.comment.public();
            item["post_id"] = json!(r.post_id);
            item["title"] = json!(r.title);
            item["slug"] = json!(r.slug);
            item["visible"] = json!(r.visible != 0);
            item["email"] = json!(secrets::decrypt(&r.email_encrypted).ok());
            item
        })
        .collect();
    Ok(page_response(items, total, &params))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Decision {
    status: i8,
    previous: i8,
}

async fn review(
    user: AuthUser,
    State(s): State<Shared>,
    client: Client,
    Path(id): Path<i64>,
    Json(body): Json<Decision>,
) -> Reply {
    let action = match body.status {
        1 => "comment_approve",
        2 => "comment_reject",
        _ => return Err(ApiError::param_invalid("无效的审核状态")),
    };
    let changed = sqlx::query(
        "UPDATE post_comments SET status=?,reviewed_at=UTC_TIMESTAMP()
         WHERE id=? AND status=? AND status<>?",
    )
    .bind(body.status)
    .bind(id)
    .bind(body.previous)
    .bind(body.status)
    .execute(&s.db)
    .await?;
    if changed.rows_affected() != 1 {
        return Err(ApiError::conflict("留言已被处理，请刷新列表"));
    }
    audit(
        &s,
        "blog",
        action,
        &user.username,
        &client.ip,
        &id.to_string(),
        "",
    )
    .await;
    Ok(ok(Value::Null))
}

async fn remove(
    user: AuthUser,
    State(s): State<Shared>,
    client: Client,
    Path(id): Path<i64>,
) -> Reply {
    if sqlx::query("DELETE FROM post_comments WHERE id=?")
        .bind(id)
        .execute(&s.db)
        .await?
        .rows_affected()
        == 0
    {
        return Err(ApiError::not_found("留言不存在"));
    }
    audit(
        &s,
        "blog",
        "comment_delete",
        &user.username,
        &client.ip,
        &id.to_string(),
        "",
    )
    .await;
    Ok(ok(Value::Null))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_before_moderation() {
        let clean = || Submission {
            post_id: 1,
            nickname: "访客".into(),
            email: "reader@example.org".into(),
            body: "第一行\n第二行。".into(),
            website: String::new(),
        };
        let words = vec!["推广".to_string(), "spam".to_string()];
        assert!(validate(&clean(), &words).is_ok());
        for body in [
            "  ",
            "https://example.org",
            "www.example.org",
            "<b>标签</b>",
            "推 广",
            "SpAm",
            "隐\u{200b}藏",
        ] {
            assert!(validate(
                &Submission {
                    body: body.into(),
                    ..clean()
                },
                &words
            )
            .is_err());
        }
        for email in ["", "example", "a@b"] {
            assert!(validate(
                &Submission {
                    email: email.into(),
                    ..clean()
                },
                &words
            )
            .is_err());
        }
        for nickname in [" ", "推广", "foo@bar.com"] {
            assert!(validate(
                &Submission {
                    nickname: nickname.into(),
                    ..clean()
                },
                &words
            )
            .is_err());
        }
        assert!(validate(
            &Submission {
                website: "bot".into(),
                ..clean()
            },
            &words
        )
        .is_err());
        assert!(validate(
            &Submission {
                body: "长".repeat(1001),
                ..clean()
            },
            &words
        )
        .is_err());
    }
}
