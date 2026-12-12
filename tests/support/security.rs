//! The Security log's rows (W1.10, D-148), read as the test's superuser:
//! the app itself cannot read them.

use laravel::db;
use laravel::str::Ulid;

/// A browser the sign-in tests come from, and how the log names it.
pub const CHROME_ON_WINDOWS: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 \
     (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

/// A row as stored, without its id and time.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Stored {
    pub event: String,
    pub actor: Option<i64>,
    pub subject_user: Option<i64>,
    pub company: Option<Ulid>,
    pub other_company: Option<Ulid>,
    pub reason: Option<String>,
    pub ip: Option<String>,
    pub device: Option<String>,
}

pub async fn rows() -> laravel::Result<Vec<Stored>> {
    let rows = db::query!(
        "SELECT event, actor_id, subject_user_id, company_id, other_company_id, reason,
                host(ip) AS ip, device
         FROM security_log"
    )
    .select()
    .await?;
    let mut stored = rows
        .iter()
        .map(|row| {
            Ok(Stored {
                event: row.try_get("event")?,
                actor: row.try_get("actor_id")?,
                subject_user: row.try_get("subject_user_id")?,
                company: row.try_get("company_id")?,
                other_company: row.try_get("other_company_id")?,
                reason: row.try_get("reason")?,
                ip: row.try_get("ip")?,
                device: row.try_get("device")?,
            })
        })
        .collect::<laravel::Result<Vec<_>>>()?;
    stored.sort();
    Ok(stored)
}

pub const CHROME: &str = "Chrome on Windows";
