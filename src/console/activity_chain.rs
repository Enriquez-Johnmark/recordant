//! `activity:verify`: check the Activity log's hash chain (W5.1, D-161).
//!
//! For whoever operates the servers, with the app's own database login: one
//! company, named by its id, or all of them. It names the
//! first entry that does not fit and why, never what an entry says, leaves a
//! row in our Security log for each company whose chain is broken, and then
//! ends with 1. Running it every night, and the alert, are W5.2's.

use laravel::console::{Console, command};
use laravel::db;
use laravel::str::Ulid;

use crate::chain::{self, Checked};
use crate::security::{self, Event, Reason};

#[derive(db::FromRow)]
struct Company {
    id: Ulid,
    name: String,
}

/// Check that no Activity log entry was changed or removed since it was written.
#[command("activity:verify")]
pub async fn verify(
    /// The company's id; every company when left out.
    company: Option<String>,
    console: &mut Console,
) -> laravel::Result<u8> {
    let companies = db::query!(
        "SELECT id, name FROM console_companies()
         WHERE {company}::text IS NULL OR id = {company}
         ORDER BY lower(name), id"
    )
    .select_as::<Company>()
    .await?;
    if let (Some(company), true) = (&company, companies.is_empty()) {
        console.error(format!("No company has the id {company}."));
        return Ok(1);
    }

    let mut broken = 0;
    for Company { id, name } in &companies {
        let checked = chain::check(*id).await?;
        let Some(first) = checked.broken else {
            console.line(format!("{name} ({id}): {}", found(&checked)?));
            continue;
        };
        broken += 1;
        let which = match (first.entry, first.position) {
            (Some(entry), Some(position)) => format!("entry {position} ({entry})"),
            (Some(entry), None) => format!("entry {entry}"),
            (None, position) => format!("entry {}", position.unwrap_or_default()),
        };
        console.error(format!(
            "{name} ({id}): BROKEN at {which}: {}. Before it, {}",
            first.why.sentence(),
            found(&checked)?
        ));
        security::record(Event::ActivityChainBroken {
            company: *id,
            reason: Reason::Chain(first.why),
        })
        .await?;
    }
    if broken > 0 {
        console.error(format!(
            "{broken} of {} broken. Keep the database as it is and find out why.",
            many(companies.len(), "chain", "chains")
        ));
        return Ok(1);
    }
    console.success(format!(
        "{} checked: nothing is broken.",
        many(companies.len(), "chain", "chains")
    ));
    Ok(0)
}

/// A count with its word.
fn many<N: std::fmt::Display + PartialEq + From<u8>>(n: N, one: &str, more: &str) -> String {
    let word = if n == N::from(1) { one } else { more };
    format!("{n} {word}")
}

/// What holds, in words.
fn found(checked: &Checked) -> laravel::Result<String> {
    let mut found = format!("{} in order", many(checked.entries, "entry", "entries"));
    if checked.erased > 0 {
        found += &format!(", {} with erased details", checked.erased);
    }
    if let Some(began) = checked.began {
        let day = began.in_tz("Asia/Manila")?.date();
        found += &format!(
            "; {} of them from before the chain began on {day}",
            checked.from_before
        );
    }
    Ok(found + ".")
}
