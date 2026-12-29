//! Company A of a look-alike pair with Folders and people at each level
//! (W2.7), and the logs a Folder change writes, read as the test's
//! superuser.

use app::models::User;
use app::testing::fixtures;
use app::testing::look_alike::{self, Pair};
use laravel::db;
use laravel::str::Ulid;
use serde_json::{Value, json};

use super::security::rows;

/// Company A of the pair, with its people and Folders by name.
pub struct Office {
    pub pair: Pair,
    /// Staff; Contribute on Contracts (as Staff), Manage on Payroll.
    pub jose: User,
    /// Staff, with no grant of their own.
    pub pia: User,
    /// A Viewer.
    pub vera: User,
    pub general: Ulid,
    pub contracts: Ulid,
    /// Restricted, inside Contracts.
    pub payroll: Ulid,
    /// Confidential (W2.8), managed by Jose alone.
    pub personnel: Ulid,
}

pub async fn office() -> laravel::Result<Office> {
    let pair = look_alike::create().await?;
    let a = pair.a.company;
    let jose = User::with_email(pair.a.colleague_email)
        .await?
        .ok_or_else(|| laravel::Error::msg("no colleague"))?;
    let pia = fixtures::user("Pia Lim", "pia@delacruz.test").await?;
    fixtures::member(a, pia.id, "Staff").await?;
    let vera = fixtures::user("Vera Cruz", "vera@delacruz.test").await?;
    fixtures::member(a, vera.id, "Viewer").await?;
    let [general, contracts, payroll, personnel] = [
        pair.a.folders[0],
        pair.a.folders[1],
        pair.a.folders[2],
        pair.a.folders[3],
    ];
    Ok(Office {
        pair,
        jose,
        pia,
        vera,
        general,
        contracts,
        payroll,
        personnel,
    })
}

/// Working in company A.
pub fn in_a(office: &Office) -> Value {
    json!({ "company_id": office.pair.a.company.to_string() })
}

/// The company's Activity log entries of `action`, as (subject, actor,
/// payload), oldest first; an entry that needs no payload has an empty one.
pub async fn logged(company: Ulid, action: &str) -> laravel::Result<Vec<(Ulid, i64, Value)>> {
    let rows = db::query!(
        "SELECT l.subject_id, l.actor_id, coalesce(p.payload, '{{}}')::text AS payload
         FROM activity_log l
         LEFT JOIN activity_payloads p ON p.company_id = l.company_id AND p.entry_id = l.id
         WHERE l.company_id = {company} AND l.action = {action} ORDER BY l.id"
    )
    .select()
    .await?;
    rows.iter()
        .map(|row| {
            let subject: String = row.try_get("subject_id")?;
            let payload: String = row.try_get("payload")?;
            Ok((
                subject
                    .parse::<Ulid>()
                    .map_err(|e| laravel::Error::msg(e.to_string()))?,
                row.try_get("actor_id")?,
                serde_json::from_str(&payload).map_err(|e| laravel::Error::msg(e.to_string()))?,
            ))
        })
        .collect()
}

/// Those entries that say nobody did it: Recordant did by itself.
pub async fn by_itself(company: Ulid, action: &str) -> laravel::Result<Vec<(Ulid, Value)>> {
    db::query!(
        "SELECT l.subject_id, p.payload FROM activity_log l
         JOIN activity_payloads p ON p.company_id = l.company_id AND p.entry_id = l.id
         WHERE l.company_id = {company} AND l.action = {action} AND l.actor_id IS NULL ORDER BY l.id"
    )
    .select()
    .await?
    .iter()
    .map(|row| Ok((row.try_get("subject_id")?, row.try_get("payload")?)))
    .collect()
}

/// The Security log's refusals of `reason`, as (person, company).
pub async fn refused(reason: &str) -> laravel::Result<Vec<(Option<i64>, Option<Ulid>)>> {
    Ok(rows()
        .await?
        .into_iter()
        .filter(|row| row.event == "access.refused" && row.reason.as_deref() == Some(reason))
        .map(|row| (row.actor, row.company))
        .collect())
}

pub async fn folder_named(company: Ulid, name: &str) -> laravel::Result<Option<Ulid>> {
    db::query!("SELECT id FROM folders WHERE company_id = {company} AND name = {name}")
        .scalar()
        .await
}
