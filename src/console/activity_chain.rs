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
//! and has us told of trouble (W5.2, D-197). An authority puts a time-stamp
//! on each, and the first one of a week goes to the company's admins by email
//! (W11.6, D-226).

use std::time::Duration;

use laravel::config::Section;
use laravel::console::{Console, command};
use laravel::db;
use laravel::str::Ulid;

use crate::alerts::{self, Alerts};
use crate::chain::{self, Checked};
use crate::digests::{self, Digests, Keeping};
use crate::security::{self, Event, Reason};
use crate::stamps::Stamps;
use crate::storage::Storage;

#[derive(db::FromRow)]
pub(super) struct Company {
    pub id: Ulid,
    pub name: String,
}

/// After as many digests in a row without a time-stamp the authority is not
/// asked again that night: each time it does not answer takes over a minute.
const MISSES: u8 = 3;

/// What the authority proposed in `.env.example` asks for: one request a
/// second and no more.
const BETWEEN_REQUESTS: Duration = Duration::from_millis(1100);

/// Check a company's chain, also with its digests where this process may
/// read them. With `keep` add today's when all of it holds, with a time-stamp
/// from the authority named there.
pub(super) async fn look(
    storage: &Storage,
    company: Ulid,
    keep: Option<Option<&str>>,
) -> laravel::Result<(Checked, Digests, Option<Keeping>)> {
    let digests = if storage.digests().is_ok() {
        digests::of(storage, company).await?
    } else {
        Digests::default()
    };
    let checked = chain::check(company, &digests.kept).await?;
    let keeping = match (keep, checked.now()) {
        (Some(stamps_at), Some(now)) => {
            let kept = digests::keep(storage, stamps_at, company, (&digests, &now)).await?;
            if kept.first_of_the_week {
                digests::tell(company, &now, kept.stamped).await?;
            }
            Some(kept)
        }
        _ => None,
    };
    Ok((checked, digests, keeping))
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
    stamps: Section<Stamps>,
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
    let (mut unstamped, mut misses, mut asked) = (0, 0, false);
    for Company { id, name } in &companies {
        let stamps_at = stamps.url.as_deref().filter(|_| misses < MISSES);
        if asked {
            tokio::time::sleep(BETWEEN_REQUESTS).await;
        }
        asked = keep && stamps_at.is_some();
        let (checked, digests, keeping) = match look(&storage, *id, keep.then_some(stamps_at)).await
        {
            Ok(looked) => looked,
            // One company's trouble keeps no other from its check.
            Err(error) => {
                unfinished += 1;
                console.error(format!("{name} ({id}): NOT FINISHED: {error:#}."));
                laravel::report(error);
                continue;
            }
        };
        match keeping {
            Some(kept) if kept.stamped => misses = 0,
            Some(_) if stamps.url.is_some() => {
                (unstamped, misses) = (unstamped + 1, misses + 1);
                console.warn(format!("{name} ({id}): its digest has no time-stamp."));
            }
            _ => {}
        }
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
        let wrong = [broken > 0, unfinished > 0, unstamped > 0];
        alerts::look_at_activity_logs(&to.to, wrong).await?;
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
