use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use chrono::{DateTime, NaiveDateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

pub const MAX_PAGE_SIZE: i64 = 100;
pub const DEFAULT_PAGE_SIZE: i64 = 20;

pub fn ok<T: Serialize>(data: T) -> Json<Value> {
    Json(json!({
        "code": 0,
        "message": "ok",
        "data": data,
    }))
}

pub fn private_response(data: Value) -> Response {
    // 大文章的快照直接移入响应，避免再次复制整个 JSON 对象。
    let mut envelope = ok(Value::Null);
    envelope.0["data"] = data;
    (
        [(axum::http::header::CACHE_CONTROL, "private, no-store")],
        envelope,
    )
        .into_response()
}

#[derive(Debug)]
pub struct ApiError {
    status: StatusCode,
    code: i32,
    message: String,
    detail: Option<Value>,
}

impl ApiError {
    pub fn with_detail(mut self, detail: Value) -> Self {
        self.detail = Some(detail);
        self
    }
    pub fn new(status: StatusCode, code: i32, message: impl Into<String>) -> Self {
        Self {
            status,
            code,
            message: message.into(),
            detail: None,
        }
    }

    pub fn param_invalid(message: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, 10001, message)
    }

    pub fn unauthenticated() -> Self {
        Self::new(StatusCode::UNAUTHORIZED, 20000, "未登录或登录已过期")
    }

    pub fn forbidden(message: impl Into<String>) -> Self {
        Self::new(StatusCode::FORBIDDEN, 20005, message)
    }

    pub fn not_found(message: impl Into<String>) -> Self {
        Self::new(StatusCode::NOT_FOUND, 10404, message)
    }

    pub fn conflict(message: impl Into<String>) -> Self {
        Self::new(StatusCode::CONFLICT, 10409, message)
    }

    pub fn post_not_found() -> Self {
        Self::new(StatusCode::NOT_FOUND, 30001, "文章不存在")
    }

    pub fn category_not_found() -> Self {
        Self::new(StatusCode::NOT_FOUND, 30003, "分类不存在")
    }

    pub fn tag_not_found() -> Self {
        Self::new(StatusCode::NOT_FOUND, 30004, "标签不存在")
    }

    pub fn share_not_found() -> Self {
        Self::new(StatusCode::NOT_FOUND, 31001, "动态不存在")
    }

    pub fn internal(message: impl Into<String>) -> Self {
        tracing::error!("Gateway internal error: {}", message.into());
        Self::new(StatusCode::INTERNAL_SERVER_ERROR, 10500, "服务端错误")
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let mut body = serde_json::Map::new();
        body.insert("code".to_string(), json!(self.code));
        body.insert("message".to_string(), json!(self.message));
        body.insert("data".to_string(), Value::Null);
        if let Some(detail) = self.detail {
            body.insert("detail".to_string(), detail);
        }
        (self.status, Json(Value::Object(body))).into_response()
    }
}

#[derive(Debug, Deserialize, Default)]
pub struct RawPageQuery {
    pub page: Option<String>,
    pub page_size: Option<String>,
    pub sort_by: Option<String>,
    pub order: Option<String>,
    pub keyword: Option<String>,
}

#[derive(Debug, Clone)]
pub struct PageParams {
    pub page: i64,
    pub page_size: i64,
    pub sort_by: Option<String>,
    pub order_desc: bool,
    pub keyword: Option<String>,
}

impl PageParams {
    pub fn from_raw(raw: &RawPageQuery) -> Result<Self, ApiError> {
        let page = match raw.page.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            None => 1,
            Some(s) => s
                .parse::<i64>()
                .map_err(|_| ApiError::param_invalid("page 必须是整数"))?,
        };
        if page < 1 {
            return Err(ApiError::param_invalid("page 必须大于等于 1"));
        }

        let mut page_size = match raw
            .page_size
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            None => DEFAULT_PAGE_SIZE,
            Some(s) => s
                .parse::<i64>()
                .map_err(|_| ApiError::param_invalid("page_size 必须是整数"))?,
        };
        if page_size < 1 {
            return Err(ApiError::param_invalid("page_size 必须大于等于 1"));
        }
        if page_size > MAX_PAGE_SIZE {
            page_size = MAX_PAGE_SIZE;
        }

        if page > i64::MAX / page_size {
            return Err(ApiError::param_invalid("页码超出范围"));
        }
        let sort_by = raw.sort_by.as_deref().and_then(|s| {
            let trimmed = s.trim();
            if trimmed.is_empty() || trimmed.chars().count() > 64 {
                None
            } else {
                Some(trimmed.to_string())
            }
        });

        let order_desc = match raw.order.as_deref().unwrap_or("desc") {
            "desc" => true,
            "asc" => false,
            _ => return Err(ApiError::param_invalid("order 仅支持 asc 或 desc")),
        };

        let keyword = raw.keyword.as_deref().and_then(|s| {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                None
            } else if trimmed.chars().count() > 100 {
                Some(trimmed.chars().take(100).collect())
            } else {
                Some(trimmed.to_string())
            }
        });

        Ok(Self {
            page,
            page_size,
            sort_by,
            order_desc,
            keyword,
        })
    }

    pub fn offset(&self) -> i64 {
        (self.page - 1) * self.page_size
    }

    pub fn limit(&self) -> i64 {
        self.page_size
    }
}

pub fn page_response<T: Serialize>(items: Vec<T>, total: i64, params: &PageParams) -> Json<Value> {
    ok(json!({
        "items": items,
        "total": total,
        "page": params.page,
        "page_size": params.page_size,
    }))
}

pub fn to_iso8601(dt: NaiveDateTime) -> String {
    dt.format("%Y-%m-%dT%H:%M:%SZ").to_string()
}

pub fn to_iso8601_opt(dt: Option<NaiveDateTime>) -> Option<String> {
    dt.map(to_iso8601)
}

pub fn to_rfc822(dt: NaiveDateTime) -> String {
    DateTime::<Utc>::from_naive_utc_and_offset(dt, Utc).to_rfc2822()
}

impl From<sqlx::Error> for ApiError {
    fn from(err: sqlx::Error) -> Self {
        match err {
            sqlx::Error::RowNotFound => Self::not_found("记录不存在"),
            sqlx::Error::Database(e) if e.is_unique_violation() => Self::conflict("记录已存在"),
            sqlx::Error::Database(e) if e.is_foreign_key_violation() => {
                Self::conflict("请先检查关联记录")
            }
            other => Self::internal(other.to_string()),
        }
    }
}
