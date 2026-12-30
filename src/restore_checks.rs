//! Whether what comes back from a backup is whole (W7.5, D-085, D-255).
//!
//! Once a month AWS restores the newest copy of the database and of the
//! Original files beside the real ones. `restore:check` then looks at that
//! database, and the web server's `restore-check.py` at a sample of those
//! files, which [`sample`] chooses. AWS deletes both copies afterwards.
//!
//! What must be true of a restored database is asked of the copy alone and of
//! what is kept outside both: the digests of each Activity log
//! (`src/digests.rs`). An entry that was there on the day before the backup
//! and is not in the copy shows, and so does a company that is missing.
//!
//! We are told when a check fails, and also when none succeeded for 40 days:
//! backups fail by stopping, and nobody misses an email that never came.

use laravel::db;
use laravel::str::{self, Ulid};
use laravel::time::Timestamp;

use crate::chain::{self, Break};
use crate::console::database_login::{APP_ROLE, log_problems, login_problems};
use crate::digests;
use crate::storage::Storage;
use crate::tenancy;

const HOUR: i64 = 60 * 60;

/// How old the newest copy may be. One is made each day (D-079), and making
/// it, restoring it and looking at it takes some hours more.
const OLDEST: i64 = 36 * HOUR;

/// How long we may be without a check that succeeded: a month, and some days
/// to look at one that did not.
const LONGEST: i64 = 40 * 24 * HOUR;

/// A file younger than this may not be in the newest copy yet.
const IN_EVERY_COPY: i64 = 3 * 24 * HOUR;

/// What was restored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Of {
    Database,
    Files,
}

impl Of {
    pub const ALL: [Self; 2] = [Self::Database, Self::Files];

    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Database => "database",
            Self::Files => "files",
        }
    }
}

/// A company that has to be in every copy made since `since`.
#[derive(Clone, Debug, db::FromRow)]
pub struct Company {
    pub id: Ulid,
    pub name: String,
    pub since: i64,
}

/// The companies there are, as the real database has them.
///
/// # Errors
///
/// Returns the database's error.
pub async fn companies() -> laravel::Result<Vec<Company>> {
    db::query!(
        "SELECT id, name, extract(epoch FROM created_at)::bigint AS since
         FROM console_companies() WHERE deleted_at IS NULL ORDER BY lower(name), id"
    )
    .select_as::<Company>()
    .await
}

/// Which copy it should be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Age {
    /// The newest there is, as each month.
    Newest,
    /// Of a moment someone chose, as in a drill.
    Any,
}

/// What a look at a restored database found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Found {
    /// The moment it is from, to a few minutes.
    pub from: Option<Timestamp>,
    pub companies: usize,
    /// Entries of Activity logs that hold.
    pub entries: i64,
    /// What is wrong, in words for us; nothing when it is whole.
    pub wrong: Vec<String>,
}

/// Look at the restored database that queries go to now. `companies` are
/// those of the real one, and `age` says which copy it should be. It changes
/// nothing.
///
/// # Errors
///
/// Returns the database's or the storage's error.
pub async fn look(storage: &Storage, companies: &[Company], age: Age) -> laravel::Result<Found> {
    let mut found = Found::default();
    // The web server writes this every five minutes (W7.6), so it says until
    // when the copy knows anything.
    let from: Option<i64> = db::query!(
        "SELECT extract(epoch FROM reported_at)::bigint FROM server_reports WHERE server = 'web'"
    )
    .scalar()
    .await?;
    let Some(from) = from else {
        found
            .wrong
            .push("It is empty, or from before our servers wrote down how they are.".to_owned());
        return Ok(found);
    };
    let moment = Timestamp::from_second(from)?;
    found.from = Some(moment);
    if age == Age::Newest && laravel::now().timestamp().as_second() - from > OLDEST {
        found
            .wrong
            .push("It is older than 36 hours: there should be a newer copy.".to_owned());
    }
    guards(&mut found.wrong).await?;

    let there: Vec<Company> = self::companies().await?;
    for company in companies.iter().filter(|company| company.since < from) {
        let Company { id, name, .. } = company;
        if !there.iter().any(|one| one.id == *id) {
            found
                .wrong
                .push(format!("{name} ({id}) is not in it, and was there."));
            continue;
        }
        match log(storage, *id, moment).await? {
            Ok(entries) => {
                found.companies += 1;
                found.entries += entries;
            }
            Err(why) => found
                .wrong
                .push(format!("The Activity log of {name} ({id}): {why}.")),
        }
    }
    Ok(found)
}

/// Whether the restored database keeps companies apart as the real one does.
async fn guards(wrong: &mut Vec<String>) -> laravel::Result<()> {
    for problem in login_problems(APP_ROLE, APP_ROLE).await? {
        wrong.push(format!("The app's login {problem}."));
    }
    for problem in log_problems().await? {
        wrong.push(format!("It {problem}."));
    }
    let open: Vec<String> = db::query!(
        "SELECT c.relname::text AS name FROM pg_class c
         JOIN pg_attribute a ON a.attrelid = c.oid AND a.attname = 'company_id' AND NOT a.attisdropped
         WHERE c.relnamespace = 'public'::regnamespace AND c.relkind IN ('r', 'p')
           AND NOT (c.relrowsecurity AND c.relforcerowsecurity
                    AND EXISTS (SELECT 1 FROM pg_policy p WHERE p.polrelid = c.oid))
         ORDER BY 1"
    )
    .select()
    .await?
    .iter()
    .map(|row| row.try_get("name"))
    .collect::<Result<_, _>>()?;
    if !open.is_empty() {
        wrong.push(format!(
            "It does not keep companies apart in: {}.",
            open.join(", ")
        ));
    }
    Ok(())
}

/// How many entries of a company's Activity log hold in a copy from `moment`,
/// or what is wrong with it. The digests kept since then go on past its end,
/// as they should; one from a day before may not.
async fn log(
    storage: &Storage,
    company: Ulid,
    moment: Timestamp,
) -> laravel::Result<Result<i64, &'static str>> {
    let digests = digests::of(storage, company).await?;
    let checked = chain::check(company, &digests.kept).await?;
    let day = moment.in_tz("Asia/Manila")?.date();
    let promised = digests.before(company, day);
    Ok(match checked.broken {
        Some(broken) if broken.why != Break::CutOff => Err(broken.why.sentence()),
        _ if promised > checked.entries => {
            Err("entries that were there before the day of the backup are not in it")
        }
        _ => Ok(checked.entries),
    })
}

/// Write down what a check found, once for each restore of AWS's.
///
/// # Errors
///
/// Returns the database's error.
pub async fn note(of: Of, whole: bool, job: Option<&str>) -> laravel::Result<()> {
    let (id, of, now) = (
        str::ulid(),
        of.name(),
        laravel::now().timestamp().as_second(),
    );
    db::query!(
        "INSERT INTO restore_checks (id, of_what, job, whole, checked_at)
         VALUES ({id}, {of}, {job}, {whole}, to_timestamp({now})) ON CONFLICT (job) DO NOTHING"
    )
    .insert()
    .await?;
    Ok(())
}

/// An Original file to look for in a restored copy.
#[derive(Clone, Debug, PartialEq, Eq, db::FromRow)]
pub struct Sampled {
    pub storage_key: String,
    pub sha256: String,
}

/// Some Original files of each company that have to be in every copy, chosen
/// at random, with the fingerprint each must have.
///
/// # Errors
///
/// Returns the database's error.
pub async fn sample(of_each: i64) -> laravel::Result<Vec<Sampled>> {
    let until = laravel::now().timestamp().as_second() - IN_EVERY_COPY;
    let mut sampled = Vec::new();
    for company in companies().await? {
        let files = tenancy::within(company.id, async |tx| {
            db::query!(
                tx,
                "SELECT storage_key, sha256 FROM original_files
                 WHERE created_at < to_timestamp({until}) AND file_is_sound(company_id, version_id)
                 ORDER BY random() LIMIT {of_each}"
            )
            .select_as::<Sampled>()
            .await
        })
        .await?;
        sampled.extend(files);
    }
    Ok(sampled)
}

/// Whether the last check of something `failed`, and whether something was
/// not checked with success for too `late`. Before the first check, the time
/// goes from the first company.
///
/// # Errors
///
/// Returns the database's error.
pub async fn trouble() -> laravel::Result<(bool, bool)> {
    let since = laravel::now().timestamp().as_second() - LONGEST;
    let (mut failed, mut late) = (false, false);
    for of in Of::ALL {
        let of = of.name();
        let row = db::query!(
            "SELECT coalesce((SELECT NOT whole FROM restore_checks WHERE of_what = {of}
                              ORDER BY checked_at DESC, id DESC LIMIT 1), false) AS failed,
                    coalesce(greatest((SELECT max(checked_at) FROM restore_checks WHERE of_what = {of} AND whole),
                                      (SELECT min(created_at) FROM console_companies()))
                             < to_timestamp({since}), false) AS late"
        )
        .select_one()
        .await?;
        if let Some(row) = row {
            failed |= row.try_get::<bool>("failed")?;
            late |= row.try_get::<bool>("late")?;
        }
    }
    Ok((failed, late))
}
