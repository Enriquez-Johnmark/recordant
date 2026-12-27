//! Whether each stored file is still what was stored (W5.3, D-061, D-196).
//!
//! The worker reads every Original file again and compares it with the
//! fingerprint in its row: a new one in the night after it arrived, each one
//! within 90 days, and a few by chance every night
//! ([`crate::jobs::CheckFiles`]). What it found stays in `fixity_checks`.
//!
//! A file that does not match is never given out, never used for another
//! Version and never replaced by the app: `docs/planning/FIXITY-PROCEDURE.md`
//! says how we bring back the right one. Its Document's page and Activity log
//! say so, the company's admins get an email, and so do we.

use laravel::db::{self, Transaction};
use laravel::mail;
use laravel::str::Ulid;
use serde::Serialize;

use crate::activity::{self, Event};
use crate::confidential;
use crate::mail::FileNoLongerMatches;
use crate::tenancy;

/// Every file is checked again within this many days.
pub const DAYS: i64 = 90;

/// A file is due after this many: ten nights remain for one that could not
/// be read, or for a night with more than fits in it.
const DUE_AFTER: i64 = 80;

/// How many files that are not due are checked each night, by chance.
const BY_CHANCE: i64 = 20;

/// How many files are looked up at once.
const AT_ONCE: i64 = 50;

const DAY: i64 = 24 * 60 * 60 * 1_000_000;

/// Now, in microseconds: two checks of a file are never of the same moment.
#[must_use]
pub fn now() -> i64 {
    laravel::now().timestamp().as_microsecond()
}

/// What a check found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// It is what was stored.
    Sound,
    Changed,
    Missing,
}

impl Outcome {
    /// The stored name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Sound => "sound",
            Self::Changed => "changed",
            Self::Missing => "missing",
        }
    }
}

/// The last check of a Version's file, as its Document's page shows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Checked {
    /// When, in UTC.
    pub at: String,
    pub sound: bool,
}

/// A stored file to check. Several Versions may name it (W3.8).
#[derive(Clone, Debug, PartialEq, Eq, db::FromRow)]
pub struct File {
    pub storage_key: String,
    pub sha256: String,
}

/// Which files a run looks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Which {
    /// Those never checked, those due and those that did not match.
    Due,
    /// Every one, as after a restore of the storage.
    Every,
    /// A few of any, by chance.
    ByChance,
}

/// The next files of the company that the run which began at `since` has not
/// checked, the one that waited longest first. `skipped` could not be read.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn next(
    tx: &mut Transaction<'_>,
    which: Which,
    since: i64,
    skipped: &[String],
) -> laravel::Result<Vec<File>> {
    let due = since - DUE_AFTER * DAY;
    let (every, by_chance) = (which != Which::Due, which == Which::ByChance);
    let most = if by_chance { BY_CHANCE } else { AT_ONCE };
    let skipped = skipped.join(",");
    db::query!(
        tx,
        "SELECT storage_key, sha256
         FROM (SELECT o.storage_key, o.sha256, min(coalesce(f.checked_at, '-infinity')) AS at,
                      bool_or(coalesce(f.outcome, 'sound') <> 'sound') AS failed
               FROM original_files o
               LEFT JOIN LATERAL (
                   SELECT c.checked_at, c.outcome FROM fixity_checks c
                   WHERE c.company_id = o.company_id AND c.version_id = o.version_id
                   ORDER BY c.checked_at DESC LIMIT 1
               ) f ON true
               GROUP BY o.storage_key, o.sha256) files
         WHERE at < 'epoch'::timestamptz + {since} * interval '1 microsecond'
           AND ({every} OR failed OR at < 'epoch'::timestamptz + {due} * interval '1 microsecond')
           AND storage_key <> ALL (string_to_array({skipped}, ','))
         ORDER BY CASE WHEN {by_chance} THEN random() END, at, storage_key
         LIMIT {most}"
    )
    .select_as::<File>()
    .await
}

#[derive(db::FromRow)]
struct Before {
    id: Ulid,
    number: i32,
    sound: bool,
}

/// Keep what a check of `file` found, for every Version that names it, and
/// write in the Activity log when that is not what the last one found. A
/// file whose Versions were deleted meanwhile leaves nothing.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn record(
    company: Ulid,
    file: &File,
    outcome: Outcome,
    at: i64,
) -> laravel::Result<()> {
    let (key, found) = (&file.storage_key, outcome.name());
    let sound = outcome == Outcome::Sound;
    tenancy::within_for_worker(company, async |tx| {
        let versions = db::query!(
            tx,
            "SELECT v.id, v.number, file_is_sound(v.company_id, v.id) AS sound
             FROM original_files o
             JOIN versions v ON v.company_id = o.company_id AND v.id = o.version_id
             WHERE o.storage_key = {key}
             ORDER BY v.id"
        )
        .select_as::<Before>()
        .await?;
        for version in versions {
            db::query!(
                tx,
                "INSERT INTO fixity_checks (company_id, version_id, checked_at, outcome)
                 SELECT company_id, version_id, 'epoch'::timestamptz + {at} * interval '1 microsecond', {found}
                 FROM original_files WHERE version_id = {version.id}"
            )
            .insert()
            .await?;
            if version.sound != sound {
                let event = Event::VersionFileChecked {
                    version: version.id,
                    number: version.number,
                    outcome,
                };
                activity::record(tx, company, None, &event).await?;
            }
        }
        Ok(())
    })
    .await
}

/// How the files of a company stand.
#[derive(Clone, Debug, PartialEq, Eq, db::FromRow)]
pub struct Report {
    /// Versions, each with its file.
    pub files: i64,
    /// Not checked yet, all of them new.
    pub waiting: i64,
    /// Without a check for more than [`DAYS`] days.
    pub late: i64,
    /// Whose last check did not find what was stored.
    pub failed: i64,
    /// The oldest of their last checks, a day in Manila.
    pub oldest: Option<String>,
}

/// How the files of `company` stand.
///
/// # Errors
///
/// Returns the database's error.
pub async fn report(company: Ulid) -> laravel::Result<Report> {
    let late = now() - DAYS * DAY;
    let report = tenancy::within(company, async |tx| {
        db::query!(
            tx,
            "SELECT count(*) AS files,
                    count(*) FILTER (WHERE f.checked_at IS NULL) AS waiting,
                    count(*) FILTER (WHERE coalesce(f.checked_at, o.created_at)
                                           < 'epoch'::timestamptz + {late} * interval '1 microsecond') AS late,
                    count(*) FILTER (WHERE f.outcome <> 'sound') AS failed,
                    to_char(min(f.checked_at) AT TIME ZONE 'Asia/Manila', 'YYYY-MM-DD') AS oldest
             FROM original_files o
             LEFT JOIN LATERAL (
                 SELECT c.checked_at, c.outcome FROM fixity_checks c
                 WHERE c.company_id = o.company_id AND c.version_id = o.version_id
                 ORDER BY c.checked_at DESC LIMIT 1
             ) f ON true"
        )
        .select_one_as::<Report>()
        .await
    })
    .await?;
    report.ok_or_else(|| laravel::Error::msg("a count gives one row"))
}

/// Tell the admins of `company` once when a file of theirs does not match,
/// and once when none is left. The email names no file and no Folder: an
/// admin may not know of it (D-152).
///
/// # Errors
///
/// Returns the database's or the queue's error. What could not be told is
/// told by the next run.
pub async fn tell(company: Ulid, failed: bool) -> laravel::Result<()> {
    let told: Option<bool> = tenancy::within(company, async |tx| {
        db::query!(tx, "SELECT EXISTS (SELECT 1 FROM fixity_notices)")
            .scalar()
            .await
    })
    .await?;
    if told == Some(failed) {
        return Ok(());
    }
    let (admins, name) = tenancy::within(company, async |tx| {
        let name: Option<String> = db::query!(tx, "SELECT name FROM companies")
            .scalar()
            .await?;
        Ok((confidential::admins(tx).await?, name.unwrap_or_default()))
    })
    .await?;
    for person in admins {
        let email = FileNoLongerMatches {
            subject: if failed {
                "A stored file is not as it was"
            } else {
                "Your stored files are as they were again"
            }
            .to_owned(),
            name: person.name.clone(),
            company: name.clone(),
            over: !failed,
        };
        mail::to((person.email.as_str(), person.name.as_str()))
            .queue(email)
            .await?;
    }
    let at = now();
    tenancy::within(company, async |tx| {
        if failed {
            db::query!(
                tx,
                "INSERT INTO fixity_notices (company_id, since)
                 VALUES ({company}, 'epoch'::timestamptz + {at} * interval '1 microsecond')
                 ON CONFLICT DO NOTHING"
            )
            .insert()
            .await
            .map(|_| ())
        } else {
            db::query!(tx, "DELETE FROM fixity_notices")
                .delete()
                .await
                .map(|_| ())
        }
    })
    .await
}
