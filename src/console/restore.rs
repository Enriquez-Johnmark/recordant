//! `ledger:copy`: keep each permanent delete outside the database (W7.4,
//! D-199). The scheduler runs it every minute.
//!
//! `restore:finish`: what has to happen after the database was restored from
//! a backup and before anyone signs in, for whoever operates the servers.
//! For each company it checks the Activity log against the digests outside,
//! says in that log that there was a restore and what it lost, and deletes
//! again what was deleted since the backup. Running it again does no harm.
//! `docs/planning/RESTORE-PROCEDURE.md` has the steps around it.

use laravel::config::Section;
use laravel::console::{Console, command};
use laravel::db;
use laravel::time::{Timestamp, ToSpan};

use super::activity_chain::{Company, look, many};
use crate::alerts::{self, Alerts};
use crate::chain::{self, Break, Broken, Kept};
use crate::ledger::Item;
use crate::security::{self, Event};
use crate::storage::Storage;
use crate::trash::{self, Again};
use crate::{activity, ai, digests, leaving, ledger, personal_data, portal, sharing, upload_links};

/// Keep new permanent deletes in the ledger outside the database.
#[command("ledger:copy")]
pub async fn copy(
    storage: Section<Storage>,
    to: Section<Alerts>,
    console: &mut Console,
) -> laravel::Result<u8> {
    let copied = ledger::copy_outside(&storage).await;
    alerts::look_at_the_ledger(&to.to).await?;
    match copied {
        Ok(copied) => {
            console.line(format!("Permanent deletes kept in the ledger: {copied}."));
            Ok(0)
        }
        Err(error) => {
            console.error(format!("The ledger is not up to date: {error:#}."));
            laravel::report(error);
            Ok(1)
        }
    }
}

/// What finishing a restore did for one company.
struct Finished {
    /// How many entries of the log are known to be gone.
    lost: i64,
    /// People outside whose access was ended.
    outside: u64,
    /// Share links that were ended.
    links: u64,
    /// Upload links that were ended (W12.3).
    upload_links: u64,
    ai: bool,
    deleted: usize,
    /// What is there and could not be deleted again.
    stays: Vec<String>,
}

/// After a restore of the database: delete again what was deleted since the backup, and say so in each Activity log.
#[command("restore:finish")]
pub async fn finish(
    /// The moment of the backup, with its time zone: 2026-12-27T10:00:00+08:00.
    backup: String,
    /// Why there was a restore, in one line. The company's admins read it in their Activity log.
    reason: String,
    /// The ids of what our own fault deleted and may stay, with commas between them.
    #[arg(long)]
    leave: Option<String>,
    storage: Section<Storage>,
    console: &mut Console,
) -> laravel::Result<u8> {
    let Some(backup) = backup
        .parse::<Timestamp>()
        .ok()
        .filter(|backup| *backup <= laravel::now().timestamp())
    else {
        console.error("Give the moment of the backup with its time zone, such as 2026-12-27T10:00:00+08:00. It cannot be later than now.");
        return Ok(1);
    };
    let reason = reason.trim();
    if reason.is_empty() {
        console.error("Say why there was a restore: the companies' admins read it.");
        return Ok(1);
    }
    // Before anything is done, so that no company is done by halves.
    storage.digests()?;
    storage.ledger()?;
    let leave: Vec<&str> = leave
        .iter()
        .flat_map(|ids| ids.split(','))
        .map(str::trim)
        .collect();

    let companies = db::query!(
        "SELECT id, name FROM console_companies() WHERE deleted_at IS NULL ORDER BY lower(name), id"
    )
    .select_as::<Company>()
    .await?;
    let mut left = 0;
    for company in &companies {
        let Company { id, name } = company;
        match one(&storage, company, backup, reason, &leave).await {
            Ok(done) => {
                console.line(format!(
                    "{name} ({id}): {} deleted again; {} of its Activity log known to be lost; {} and {} ended; {} outside the company shut out{}.",
                    many(done.deleted, "item", "items"),
                    many(done.lost, "entry", "entries"),
                    many(done.links, "share link", "share links"),
                    many(done.upload_links, "upload link", "upload links"),
                    many(done.outside, "person", "people"),
                    if done.ai { "; AI help turned off" } else { "" },
                ));
                left += usize::from(!done.stays.is_empty());
                for item in done.stays {
                    console.error(format!("  {item} was deleted and is there again. It cannot be deleted as it is now: decide by hand."));
                }
            }
            // One company's trouble keeps no other from being finished.
            Err(error) => {
                left += 1;
                console.error(format!("{name} ({id}): NOT FINISHED: {error:#}."));
                laravel::report(error);
            }
        }
    }
    if left > 0 {
        console.error(format!(
            "{left} of {} not finished. Let nobody sign in yet.",
            many(companies.len(), "company", "companies")
        ));
        return Ok(1);
    }
    console.success("Every company is finished.");
    Ok(0)
}

async fn one(
    storage: &Storage,
    company: &Company,
    backup: Timestamp,
    reason: &str,
    leave: &[&str],
) -> laravel::Result<Finished> {
    let id = company.id;
    // A delete is timed when it began, which may be before the backup when
    // it was saved after.
    let since = backup.checked_sub(1.hour())?;
    let deletions = ledger::since(storage, id, since).await?;
    // It had left: nothing of it stays, and there is no log to go on with.
    if deletions
        .iter()
        .any(|deletion| deletion.item == Item::Company(id))
    {
        let deleted = leaving::delete_again(id).await?;
        security::record(Event::RestoreFinished { company: id }).await?;
        return Ok(Finished {
            lost: 0,
            links: 0,
            upload_links: 0,
            ai: false,
            outside: 0,
            deleted: usize::from(deleted),
            stays: Vec::new(),
        });
    }

    let kept = digests::of(storage, id).await?.kept;
    let checked = chain::check(id, &kept).await?;
    // The digests from after the backup go on past the end of the log. In
    // any other way the log may not differ from them.
    let gone: Vec<&Kept> = match checked.broken {
        None => Vec::new(),
        Some(broken) if broken.why == Break::CutOff => kept
            .iter()
            .filter(|digest| digest.entries > checked.entries)
            .collect(),
        Some(broken) => {
            return Err(not_as_it_was(&broken));
        }
    };
    for digest in &gone {
        digests::lose(storage, id, digest).await?;
    }
    let lost = gone
        .iter()
        .map(|digest| digest.entries - checked.entries)
        .max()
        .unwrap_or(0);
    // The first thing after the gap.
    activity::mark_restored(id, backup, reason, (checked.entries, lost)).await?;

    // A link that was ended since the backup would open its Document again.
    let links = sharing::end_all(id, backup).await?;
    // One that was used since would take files again (W12.3).
    let upload_links = upload_links::end_all(id, backup).await?;
    // An admin may have turned AI off since (W14.1, D-259).
    let ai = ai::turn_off(id).await?;
    // And someone outside whose access was ended would be let in again.
    let outside = portal::end_all(id, backup).await?;

    let mut done = Finished {
        lost,
        links,
        upload_links,
        ai,
        outside,
        deleted: 0,
        stays: Vec::new(),
    };
    for deletion in deletions {
        let (kind, item) = deletion.item.parts();
        let item = item.to_string();
        if leave.contains(&item.as_str()) {
            continue;
        }
        let again = match deletion.item {
            Item::Contact(_) | Item::Entry(_) | Item::Fact(_) | Item::Comment(_) => {
                personal_data::erase_again(id, deletion.item).await?
            }
            _ => trash::delete_again(id, deletion.item, deletion.category).await?,
        };
        match again {
            Again::Deleted => done.deleted += 1,
            Again::Gone => {}
            Again::Stays => done.stays.push(format!("The {kind} {item}")),
        }
    }
    security::record(Event::RestoreFinished { company: id }).await?;

    // Nothing excuses more than that gap.
    let (now, ..) = look(storage, id, Some(None)).await?;
    now.broken
        .map_or(Ok(done), |broken| Err(not_as_it_was(&broken)))
}

fn not_as_it_was(broken: &Broken) -> laravel::Error {
    laravel::Error::msg(format!(
        "its Activity log is not as it was, apart from the restore: {}",
        broken.why.sentence()
    ))
}
