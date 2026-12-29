//! Public certificate projections. The server graph needs only expiry fields,
//! while individual actions should not scan other accounts or issuance logs.
use super::*;
use serde::Serialize;

const SELECT_CERTIFICATES: &str = "SELECT c.id,c.name,c.primary_domain,c.domains_json,c.source,
    c.key_type,c.status,c.dns_account_id,c.acme_account_id,c.auto_renew,c.renew_before_days,
    c.auto_deploy,c.deploy_subdir,c.trigger_reload,c.issuer,c.serial_number,c.fingerprint_sha256,
    c.not_before,c.not_after,c.last_issued_at,c.last_deployed_at,c.last_error,c.last_log,
    c.created_at,c.updated_at,
    IF(c.fullchain_pem IS NOT NULL AND c.privkey_encrypted IS NOT NULL,1,0) has_certificate,
    d.name dns_account_name,d.provider dns_provider,a.name acme_account_name
    FROM ssl_certificates c
    LEFT JOIN ssl_dns_accounts d ON d.id=c.dns_account_id
    LEFT JOIN ssl_acme_accounts a ON a.id=c.acme_account_id";

fn validity(
    status: &str,
    expires: Option<NaiveDateTime>,
    renew_days: i64,
    now: NaiveDateTime,
) -> (&str, Option<i64>) {
    let Some(expiry) = expires else {
        return (status, None);
    };
    let days = (expiry - now).num_seconds().div_euclid(86_400);
    let display = if status == "issuing" {
        status
    } else if expiry <= now {
        "expired"
    } else if days <= renew_days {
        "expiring"
    } else {
        "active"
    };
    (display, Some(days))
}

fn project(s: &AppState, r: &MySqlRow, now: NaiveDateTime) -> ResultValue {
    let mut v = row_json(r)?;
    v["domains"] = serde_json::from_str(val(&v["domains_json"]))
        .unwrap_or_else(|_| json!([v["primary_domain"]]));
    v.as_object_mut().unwrap().remove("domains_json");
    v["deploy_path"] = json!(s
        .config
        .cert_dir
        .join(subdir(val(&v["deploy_subdir"]), val(&v["primary_domain"]))?));
    v["has_certificate"] = json!(num(&v["has_certificate"]) == 1 || boolean(&v["has_certificate"]));
    let (status, days) = validity(
        r.try_get("status")?,
        r.try_get("not_after")?,
        num(&v["renew_before_days"]),
        now,
    );
    v["status"] = json!(status);
    v["days_remaining"] = json!(days);
    Ok(v)
}

pub(super) async fn list(s: &AppState) -> Result<Vec<Value>, ApiError> {
    let mut sql = sqlx::QueryBuilder::<sqlx::MySql>::new(SELECT_CERTIFICATES);
    let rows = sql
        .push(" ORDER BY c.id DESC")
        .build()
        .fetch_all(&s.db)
        .await?;
    let now = Utc::now().naive_utc();
    rows.iter().map(|r| project(s, r, now)).collect()
}

pub(super) async fn one(s: &AppState, id: i64) -> ResultValue {
    let mut sql = sqlx::QueryBuilder::<sqlx::MySql>::new(SELECT_CERTIFICATES);
    let row = sql
        .push(" WHERE c.id=")
        .push_bind(id)
        .build()
        .fetch_optional(&s.db)
        .await?
        .ok_or_else(missing)?;
    project(s, &row, Utc::now().naive_utc())
}

#[derive(Default, Serialize)]
struct Summary {
    total: usize,
    active: usize,
    expiring_soon: usize,
    expired: usize,
    failed: usize,
    pending: usize,
}

impl Summary {
    fn add(&mut self, status: &str) {
        self.total += 1;
        match status {
            "active" => self.active += 1,
            "expiring" => self.expiring_soon += 1,
            "expired" => self.expired += 1,
            "failed" => self.failed += 1,
            "pending" => self.pending += 1,
            _ => {}
        }
    }
}

pub(super) fn summary(items: &[Value]) -> Value {
    let mut counts = Summary::default();
    for item in items {
        counts.add(val(&item["status"]));
    }
    json!(counts)
}

pub(in crate::operations) async fn status_summary(s: &AppState) -> ResultValue {
    use futures_util::TryStreamExt;
    let mut rows = sqlx::query_as::<_, (String, Option<NaiveDateTime>, i32)>(
        "SELECT status,not_after,renew_before_days FROM ssl_certificates",
    )
    .fetch(&s.db);
    let now = Utc::now().naive_utc();
    let mut counts = Summary::default();
    while let Some((status, expires, days)) = rows.try_next().await? {
        counts.add(validity(&status, expires, i64::from(days), now).0);
    }
    Ok(json!(counts))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn expiry_is_shared_by_list_and_metrics() {
        let now = chrono::DateTime::from_timestamp(1700000000, 0)
            .unwrap()
            .naive_utc();
        let later = now + chrono::Duration::days(31);
        assert_eq!(validity("pending", None, 30, now), ("pending", None));
        assert_eq!(
            validity("issuing", Some(now), 30, now),
            ("issuing", Some(0))
        );
        assert_eq!(validity("active", Some(now), 30, now), ("expired", Some(0)));
        assert_eq!(
            validity("active", Some(now - chrono::Duration::seconds(1)), 30, now),
            ("expired", Some(-1))
        );
        assert_eq!(
            validity("active", Some(later), 30, now),
            ("active", Some(31))
        );
        assert_eq!(
            validity("active", Some(later), 31, now),
            ("expiring", Some(31))
        );
    }
}
