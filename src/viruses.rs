//! Viruses that became known after their file was stored (W16.8, D-257).
//!
//! A file is shown to the virus scanner when it arrives. New viruses become
//! known in the days after, so the worker shows it again a day later, then
//! after about twice as long each time, and at least every [`DAYS`] days
//! ([`crate::jobs::ScanStored`]). What the scanner last said stays in
//! `virus_checks`.
//!
//! A file with a virus is given out no more, and nothing more is made of it.
//! It is not deleted and not changed: it is a record. The scanner sees it
//! again every night, so one it was wrong about comes back by itself; nobody
//! can wave it through.

use laravel::db::{self, Transaction};
use laravel::mail;
use laravel::str::Ulid;

use crate::activity::{self, Event};
use crate::antivirus::Verdict;
use crate::confidential;
use crate::mail::VirusStored;
use crate::tenancy;

/// Every file is shown to the scanner again within this many days.
pub const DAYS: i64 = 90;

/// A file is due after this many at the latest: ten nights remain for one
/// that could not be read, or for a night with more than fits in it.
const DUE_AFTER: i64 = 80;

/// How many files are looked up at once.
const AT_ONCE: i64 = 50;

const HOUR: i64 = 60 * 60 * 1_000_000;
const DAY: i64 = 24 * HOUR;

/// What someone is told of a file with a virus.
pub const INFECTED: &str = "A virus was found in this file, so it can't be given out.";

/// The virus found in the file of `version`, while it was stored or when it
/// was unlocked (W14.7): then nobody is given that file.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn virus_in(
    tx: &mut Transaction<'_>,
    version: Ulid,
) -> laravel::Result<Option<String>> {
    let virus: Option<Option<String>> = db::query!(
        tx,
        "SELECT virus_in_file(company_id, version_id) FROM original_files WHERE version_id = {version}"
    )
    .scalar()
    .await?;
    Ok(virus.flatten())
}

/// A stored file to show to the scanner: an Original file, or the copy
/// without a password of one that is locked. Several Versions may name it
/// (W3.8).
#[derive(Clone, Debug, PartialEq, Eq, db::FromRow)]
pub struct File {
    pub storage_key: String,
    pub sha256: String,
    pub unlocked: bool,
}

/// The next files of the company to show again, for the run that began at
/// `since`, the one that waited longest first: those due, those with a virus,
/// or `every` one, as after signatures we were warned about. One nobody could
/// look into is left out (D-193), and one that is damaged (D-196). `skipped`
/// could not be read.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn next(
    tx: &mut Transaction<'_>,
    every: bool,
    since: i64,
    skipped: &[String],
) -> laravel::Result<Vec<File>> {
    let skipped = skipped.join(",");
    // A run is never at the same minute as the one before: with nine tenths of
    // the time that passed, a file waits for no second night.
    db::query!(
        tx,
        "SELECT storage_key, sha256, unlocked
         FROM (SELECT f.storage_key, f.sha256, f.unlocked, min(f.at) AS at, bool_or(f.virus IS NOT NULL) AS infected,
                      min(f.at + least({DUE_AFTER} * interval '1 day',
                                       greatest(interval '20 hours', (f.at - f.arrived) * 0.9))) AS due
               FROM (SELECT coalesce(d.storage_key, o.storage_key) AS storage_key,
                            coalesce(d.sha256, o.sha256) AS sha256,
                            d.id IS NOT NULL AS unlocked, c.virus,
                            coalesce(d.created_at, o.created_at) AS arrived,
                            greatest(c.checked_at, d.created_at, o.created_at) AS at
                     FROM original_files o
                     LEFT JOIN derived_files d
                         ON d.company_id = o.company_id AND d.version_id = o.version_id AND d.kind = 'unlocked'
                     LEFT JOIN virus_checks c ON c.company_id = o.company_id AND c.version_id = o.version_id
                     WHERE (o.unchecked IS NULL OR (o.unchecked = 'password' AND d.id IS NOT NULL))
                       AND file_is_sound(o.company_id, o.version_id)) f
               GROUP BY f.storage_key, f.sha256, f.unlocked) files
         WHERE at < 'epoch'::timestamptz + {since} * interval '1 microsecond'
           AND ({every} OR infected OR due < 'epoch'::timestamptz + {since} * interval '1 microsecond')
           AND storage_key <> ALL (string_to_array({skipped}, ','))
         ORDER BY infected DESC, at, storage_key
         LIMIT {AT_ONCE}"
    )
    .select_as::<File>()
    .await
}

#[derive(db::FromRow)]
struct Before {
    id: Ulid,
    number: i32,
    virus: Option<String>,
    /// Our staff let this content through although the scanner calls it by
    /// this very name (W3.3): it was wrong then, and is still.
    released: bool,
}

/// Keep what the scanner said of `file` for every Version that names it, and
/// write in the Activity log when a virus is found, or is no more. A file it
/// could not look at completely keeps what was known of it.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn record(
    company: Ulid,
    file: &File,
    said: &Verdict,
    at: i64,
) -> laravel::Result<()> {
    let key = &file.storage_key;
    let found = match said {
        Verdict::Infected(virus) => Some(virus.chars().take(200).collect::<String>()),
        Verdict::Clean | Verdict::Unfinished => None,
    };
    tenancy::within_for_worker(company, async |tx| {
        let versions = db::query!(
            tx,
            "SELECT v.id, v.number, c.virus,
                    EXISTS (SELECT 1 FROM uploads u
                            WHERE u.sha256 = o.sha256 AND u.released_at IS NOT NULL AND u.virus = {found}) AS released
             FROM original_files o
             JOIN versions v ON v.company_id = o.company_id AND v.id = o.version_id
             LEFT JOIN derived_files d
                 ON d.company_id = o.company_id AND d.version_id = o.version_id AND d.kind = 'unlocked'
             LEFT JOIN virus_checks c ON c.company_id = o.company_id AND c.version_id = o.version_id
             WHERE coalesce(d.storage_key, o.storage_key) = {key}
             ORDER BY v.id"
        )
        .select_as::<Before>()
        .await?;
        for version in versions {
            let virus = match said {
                Verdict::Unfinished => version.virus.clone(),
                _ => found.clone().filter(|_| !version.released),
            };
            db::query!(
                tx,
                "INSERT INTO virus_checks AS c (company_id, version_id, checked_at, virus, found_at)
                 SELECT o.company_id, o.version_id, t.at, {virus}, CASE WHEN {virus}::text IS NOT NULL THEN t.at END
                 FROM original_files o, (SELECT 'epoch'::timestamptz + {at} * interval '1 microsecond' AS at) t
                 WHERE o.version_id = {version.id}
                 ON CONFLICT (company_id, version_id) DO UPDATE
                 SET checked_at = excluded.checked_at, virus = excluded.virus,
                     found_at = CASE WHEN excluded.virus IS NOT NULL THEN coalesce(c.found_at, excluded.found_at) END,
                     told_at = CASE WHEN excluded.virus IS NOT NULL THEN c.told_at END"
            )
            .insert()
            .await?;
            let event = match (&version.virus, &virus) {
                (None, Some(virus)) => Event::VersionVirusStored {
                    version: version.id,
                    number: version.number,
                    virus,
                },
                (Some(virus), None) => Event::VersionVirusGone {
                    version: version.id,
                    number: version.number,
                    virus,
                },
                _ => continue,
            };
            activity::record(tx, company, None, &event).await?;
        }
        Ok(())
    })
    .await
}

/// How the files of a company stand.
#[derive(Clone, Debug, PartialEq, Eq, db::FromRow)]
pub struct Report {
    /// Versions with a virus that was found while they were stored.
    pub infected: i64,
    /// Not shown to the scanner for more than [`DAYS`] days, though it could
    /// look into them.
    pub late: i64,
}

/// How the files of `company` stand.
///
/// # Errors
///
/// Returns the database's error.
pub async fn report(company: Ulid) -> laravel::Result<Report> {
    let late = laravel::now().timestamp().as_microsecond() - DAYS * DAY;
    let report = tenancy::within(company, async |tx| {
        db::query!(
            tx,
            "SELECT count(*) FILTER (WHERE c.virus IS NOT NULL) AS infected,
                    count(*) FILTER (WHERE o.unchecked IS NULL AND file_is_sound(o.company_id, o.version_id)
                                       AND coalesce(c.checked_at, o.created_at)
                                           < 'epoch'::timestamptz + {late} * interval '1 microsecond') AS late
             FROM original_files o
             LEFT JOIN virus_checks c ON c.company_id = o.company_id AND c.version_id = o.version_id"
        )
        .select_one_as::<Report>()
        .await
    })
    .await?;
    report.ok_or_else(|| laravel::Error::msg("a count gives one row"))
}

/// Tell the admins of `company` of viruses found in stored files they were
/// not told of yet, in one email. It names no file and no Folder: an admin
/// may not know of it (D-152).
///
/// # Errors
///
/// Returns the database's or the queue's error. What could not be told is
/// told by the next run.
pub async fn tell(company: Ulid) -> laravel::Result<()> {
    let (untold, admins, name) = tenancy::within(company, async |tx| {
        let untold: Vec<Ulid> = db::query!(
            tx,
            "SELECT version_id FROM virus_checks WHERE virus IS NOT NULL AND told_at IS NULL ORDER BY version_id"
        )
        .select()
        .await?
        .iter()
        .map(|row| row.try_get("version_id"))
        .collect::<laravel::Result<_>>()?;
        if untold.is_empty() {
            return Ok((untold, Vec::new(), String::new()));
        }
        let name: Option<String> = db::query!(tx, "SELECT name FROM companies").scalar().await?;
        Ok((untold, confidential::admins(tx).await?, name.unwrap_or_default()))
    })
    .await?;
    if untold.is_empty() {
        return Ok(());
    }
    for person in admins {
        let email = VirusStored {
            name: person.name.clone(),
            company: name.clone(),
            files: untold.len(),
        };
        mail::to((person.email.as_str(), person.name.as_str()))
            .queue(email)
            .await?;
    }
    let told = serde_json::json!(untold);
    tenancy::within(company, async |tx| {
        db::query!(
            tx,
            "UPDATE virus_checks SET told_at = now()
             WHERE virus IS NOT NULL AND version_id = ANY (ARRAY(SELECT jsonb_array_elements_text({told}::jsonb)))"
        )
        .update()
        .await
    })
    .await?;
    Ok(())
}
