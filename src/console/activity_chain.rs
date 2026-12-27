//! `activity:verify`: check the Activity log's hash chain (W5.1, D-161).
//!
//! For whoever operates the servers, with the app's own database login: one
//! company, named by its id, or all of them. It names the
//! first entry that does not fit and why, never what an entry says, leaves a
//! row in our Security log for each company whose chain is broken, and then
//! ends with 1.
//!
//! It also compares each chain with the digests kept outside the database.
//! Every night the scheduler runs it with `--keep`, which then keeps today's
//! and has us told of trouble (W5.2, D-197).

use laravel::config::Section;
use laravel::console::{Console, command};
use laravel::db;
use laravel::str::Ulid;

use crate::alerts::{self, Alerts};
use crate::chain::{self, Checked};
use crate::digests::{self, Digests};
use crate::security::{self, Event, Reason};
use crate::storage::Storage;

#[derive(db::FromRow)]
pub(super) struct Company {
    pub id: Ulid,
    pub name: String,
}

/// Check a company's chain, also with its digests where this process may
/// read them, and with `keep` add today's when all of it holds.
pub(super) async fn look(
    storage: &Storage,
    company: Ulid,
    keep: bool,
) -> laravel::Result<(Checked, Digests)> {
    let digests = if storage.digests().is_ok() {
        digests::of(storage, company).await?
    } else {
        Digests::default()
    };
    let checked = chain::check(company, &digests.kept).await?;
    if let (true, Some(now)) = (keep, checked.now()) {
        digests::keep(storage, company, &now).await?;
    }
    Ok((checked, digests))
}

/// Check that no Activity log entry was changed or removed since it was written.
#[command("activity:verify")]
pub async fn verify(
    /// The company's id; every company when left out.
    company: Option<String>,
    /// Then keep today's digest outside the database, and tell us of trouble.
    #[arg(long)]
    keep: bool,
    storage: Section<Storage>,
    to: Section<Alerts>,
    console: &mut Console,
) -> laravel::Result<u8> {
    let companies = db::query!(
        "SELECT id, name FROM console_companies()
         WHERE deleted_at IS NULL AND ({company}::text IS NULL OR id = {company})
         ORDER BY lower(name), id"
    )
    .select_as::<Company>()
    .await?;
    if let (Some(company), true) = (&company, companies.is_empty()) {
        console.error(format!("No company has the id {company}."));
        return Ok(1);
    }

    if storage.digests().is_err() {
        console.warn("This process has no keys for the digests outside the database, so the chains are not compared with them.");
    }
    let (mut broken, mut unfinished) = (0, 0);
    for Company { id, name } in &companies {
        let (checked, digests) = match look(&storage, *id, keep).await {
            Ok(looked) => looked,
            // One company's trouble keeps no other from its check.
            Err(error) => {
                unfinished += 1;
                console.error(format!("{name} ({id}): NOT FINISHED: {error:#}."));
                laravel::report(error);
                continue;
            }
        };
        let Some(first) = checked.broken else {
            console.line(format!("{name} ({id}): {}", found(&checked)?));
            if !digests.lost.is_empty() {
                console.line(format!(
                    "  {} of entries that went with a restore from backup.",
                    many(digests.lost.len(), "digest is", "digests are")
                ));
            }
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
    if keep && company.is_none() {
        alerts::look_at_activity_logs(&to.to, broken > 0, unfinished > 0).await?;
    }
    if unfinished > 0 {
        console.error(format!(
            "{unfinished} of {} not finished.",
            many(companies.len(), "check", "checks")
        ));
    }
    if broken > 0 {
        console.error(format!(
            "{broken} of {} broken. Keep the database as it is and find out why.",
            many(companies.len(), "chain", "chains")
        ));
    }
    if broken + unfinished > 0 {
        return Ok(1);
    }
    console.success(format!(
        "{} checked: nothing is broken.",
        many(companies.len(), "chain", "chains")
    ));
    Ok(0)
}

/// A count with its word.
pub(super) fn many<N: std::fmt::Display + PartialEq + From<u8>>(
    n: N,
    one: &str,
    more: &str,
) -> String {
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
