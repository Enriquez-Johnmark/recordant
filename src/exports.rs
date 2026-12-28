//! The exports a company's admins make themselves (W9.6, D-212): every
//! record of the company, as `src/export.rs` writes them, in one ZIP file
//! that waits in storage for [`DAYS`] days.
//!
//! It holds what is in Confidential folders too, which the admin who asks may
//! not be able to open (D-152). So everyone who manages one of those is told
//! by email, and so are the company's other admins, and only the one who
//! asked can fetch the file, after typing their password again. Asking and
//! fetching are both in the Activity log.
//!
//! It is made on the web server, in a queue of its own: files are copied and
//! never opened, and the scan worker may not read the company's records
//! (D-189). When something in it is disposed of or erased, it is withdrawn
//! ([`withdraw`]), and the worker removes the file.

use bytes::Bytes;
use laravel::db::{self, Transaction};
use laravel::mail;
use laravel::prelude::*;
use laravel::str::{self, Ulid};
use laravel::stream::Stream;
use laravel::time::{Timestamp, ToSpan};
use laravel::validation::invalid;
use serde::Serialize;

use crate::activity::{self, Event, Origin};
use crate::confidential::{self, Recipient};
use crate::export::{self, safe_name};
use crate::jobs::{ClearExports, MakeExport};
use crate::mail::{ExportAsked, ExportOver, manila};
use crate::reentry::Reentered;
use crate::storage::{Folder, Storage};
use crate::{security, tenancy};

/// How long an export can be fetched, from when it was begun. Storage then
/// removes it by itself (`scripts/storage_layout.py`).
pub const DAYS: i64 = 7;

/// How many hours after a person's last export they can make the next.
const HOURS_BETWEEN: i64 = 24;

/// An export that did not end by then never will: its job is lost.
const LOST_AFTER_HOURS: i64 = 72;

/// How many the page shows.
const SHOWN: i64 = 10;

/// What someone is told when one is being made already.
pub const ONE_AT_A_TIME: &str =
    "An export is being made already. You can make another once it is ready.";

/// What someone is told when they had one less than a day ago.
pub const ONE_A_DAY: &str =
    "You made an export less than a day ago. Download that one, or make another tomorrow.";

/// What someone is told when the file cannot be fetched any more.
pub const GONE: &str = "This export can't be downloaded any more. Make a new one.";

/// An export, as the page shows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, db::FromRow)]
pub struct Shown {
    pub id: Ulid,
    /// Who asked for it.
    pub by: String,
    /// Whether the reader did, who alone can fetch it.
    pub mine: bool,
    pub asked_at: Timestamp,
    /// waiting, running, ready, over (its days have passed), failed or
    /// withdrawn.
    pub state: String,
    pub size_bytes: Option<i64>,
    pub documents: Option<i64>,
    pub files: Option<i64>,
    pub problems: Option<i64>,
    pub until: Option<Timestamp>,
}

/// The last exports of the company, for `reader`, newest first.
///
/// # Errors
///
/// Returns the database's error.
pub async fn latest(company: Ulid, reader: i64) -> laravel::Result<Vec<Shown>> {
    let now = laravel::now().timestamp().as_second();
    tenancy::within(company, async |tx| {
        db::query!(
            tx,
            "SELECT e.id, u.name AS by, e.asked_by = {reader} AS mine, e.asked_at,
                    CASE WHEN e.state = 'ready' AND e.until <= to_timestamp({now}) THEN 'over' ELSE e.state END AS state,
                    e.size_bytes, e.documents, e.files, e.problems, e.until
             FROM company_exports e JOIN users u ON u.id = e.asked_by
             ORDER BY e.asked_at DESC, e.id DESC LIMIT {SHOWN}"
        )
        .select_as::<Shown>()
        .await
    })
    .await
}

#[derive(db::FromRow)]
struct Other {
    state: String,
}

/// Have every record of `company` exported for its admin `admin`, who holds
/// `admin` and `export`: the handler has checked it.
///
/// # Errors
///
/// Returns a validation error on `export` when one is being made or this
/// admin had one less than a day ago; or the database's or the queue's
/// error, and then nothing is made.
pub async fn ask(_reentered: &Reentered, company: Ulid, admin: i64) -> laravel::Result<()> {
    let id = str::ulid();
    let now = laravel::now().timestamp().as_second();
    let (day, lost) = (now - HOURS_BETWEEN * 3600, now - LOST_AFTER_HOURS * 3600);
    let notices = tenancy::within(company, async |tx| {
        // Two admins at once: the second waits here and then finds the first's.
        db::query!(
            tx,
            "SELECT pg_advisory_xact_lock(hashtextextended('company_exports ' || {company}, 0))"
        )
        .select()
        .await?;
        db::query!(
            tx,
            "UPDATE company_exports SET state = 'failed'
             WHERE state IN ('waiting', 'running') AND asked_at < to_timestamp({lost})"
        )
        .update()
        .await?;
        let others = db::query!(
            tx,
            "SELECT state FROM company_exports
             WHERE state IN ('waiting', 'running')
                OR (state = 'ready' AND asked_by = {admin} AND asked_at > to_timestamp({day}))"
        )
        .select_as::<Other>()
        .await?;
        if others.iter().any(|other| other.state != "ready") {
            invalid!(export => ONE_AT_A_TIME);
        }
        if !others.is_empty() {
            invalid!(export => ONE_A_DAY);
        }
        db::query!(
            tx,
            "INSERT INTO company_exports (company_id, id, asked_by, asked_at)
             VALUES ({company}, {id}, {admin}, to_timestamp({now}))"
        )
        .insert()
        .await?;
        activity::record(tx, company, Some(admin), &Event::CompanyExportAsked).await?;
        notices(tx, admin).await
    })
    .await?;
    let sent = async {
        security::record(security::Event::CompanyExportAsked { admin, company }).await?;
        MakeExport {
            company_id: company,
            export: id,
        }
        .dispatch()
        .await?;
        laravel::Result::Ok(())
    };
    if let Err(error) = sent.await {
        failed(company, id).await?;
        return Err(error);
    }
    for (to, email) in notices {
        let queued = mail::to((to.email.as_str(), to.name.as_str()))
            .queue(email)
            .await;
        if let Err(error) = queued {
            laravel::report(error);
        }
    }
    Ok(())
}

/// Who is told that `admin` asked: the company's other admins, and whoever
/// manages a Confidential folder. The email names no Folder.
async fn notices(
    tx: &mut Transaction<'_>,
    admin: i64,
) -> laravel::Result<Vec<(Recipient, ExportAsked)>> {
    let mut told = confidential::admins(tx).await?;
    told.extend(confidential::every_manager(tx).await?);
    told.sort();
    told.dedup();
    told.retain(|person| person.id != admin);
    let (who, company) = names(tx, admin).await?;
    let at = manila(laravel::now().timestamp().as_second());
    Ok(told
        .into_iter()
        .map(|person| {
            let email = ExportAsked {
                name: person.name.clone(),
                admin: who.name.clone(),
                company: company.clone(),
                at: at.clone(),
                days: DAYS,
            };
            (person, email)
        })
        .collect())
}

/// The admin and the name of the company.
async fn names(tx: &mut Transaction<'_>, admin: i64) -> laravel::Result<(Recipient, String)> {
    let who = db::query!(tx, "SELECT id, name, email FROM users WHERE id = {admin}")
        .select_one_as::<Recipient>()
        .await?
        .ok_or_else(|| laravel::Error::msg("nobody asked for the export"))?;
    let company: Option<String> = db::query!(tx, "SELECT name FROM companies")
        .scalar()
        .await?;
    Ok((who, company.unwrap_or_default()))
}

/// Make the export `id`, for its job. One that is over already, or that was
/// withdrawn, is left as it is; one that was interrupted begins again.
///
/// # Errors
///
/// Returns the database's, the storage's or the disk's error.
pub async fn make(company: Ulid, id: Ulid, storage: &Storage) -> laravel::Result<()> {
    let begun = laravel::now().timestamp();
    let found = tenancy::within(company, async |tx| {
        let asked_by: Option<i64> = db::query!(
            tx,
            "UPDATE company_exports SET state = 'running'
             WHERE id = {id} AND state IN ('waiting', 'running') RETURNING asked_by"
        )
        .scalar()
        .await?;
        let Some(asked_by) = asked_by else {
            return Ok(None);
        };
        let key = Folder::of(tx, company).await?.new_export();
        Ok(Some((asked_by, key)))
    })
    .await?;
    let Some((asked_by, key)) = found else {
        return Ok(());
    };
    let mut out = storage.start_export(&key).await?;
    let made = match Box::pin(export::into_zip(company, asked_by, storage, &mut out)).await {
        Ok(made) => made,
        Err(error) => {
            out.give_up().await;
            return Err(error);
        }
    };
    let size = out.done().await?;
    let until = begun.checked_add((DAYS * 24).hours())?.as_second();
    let documents = made.documents;
    let files = i64::try_from(made.files)?;
    let problems = i64::try_from(made.problems.len())?;
    // Kept also when it was withdrawn meanwhile, so that it is removed.
    let state: Option<String> = tenancy::within(company, async |tx| {
        db::query!(
            tx,
            "UPDATE company_exports
             SET state = CASE state WHEN 'running' THEN 'ready' ELSE state END, storage_key = {key},
                 size_bytes = {size}, documents = {documents}, files = {files}, problems = {problems},
                 until = to_timestamp({until})
             WHERE id = {id} RETURNING state"
        )
        .scalar()
        .await
    })
    .await?;
    for problem in &made.problems {
        laravel::report(laravel::Error::msg(format!(
            "an export of company {company}: Version {}: {}",
            problem.version_id, problem.problem
        )));
    }
    if state.as_deref() == Some("ready") {
        return tell(company, asked_by, Some(until), made.problems.len()).await;
    }
    ClearExports {
        company_id: company,
    }
    .dispatch()
    .await?;
    tell(company, asked_by, None, 0).await
}

/// The export `id` could not be made: say so, once.
///
/// # Errors
///
/// Returns the database's or the queue's error.
pub async fn give_up(company: Ulid, id: Ulid) -> laravel::Result<()> {
    match failed(company, id).await? {
        Some(asked_by) => tell(company, asked_by, None, 0).await,
        None => Ok(()),
    }
}

async fn failed(company: Ulid, id: Ulid) -> laravel::Result<Option<i64>> {
    tenancy::within(company, async |tx| {
        db::query!(
            tx,
            "UPDATE company_exports SET state = 'failed'
             WHERE id = {id} AND state IN ('waiting', 'running') RETURNING asked_by"
        )
        .scalar()
        .await
    })
    .await
}

/// Tell the admin who asked how it ended: until when they can fetch it, or
/// that there is none.
async fn tell(
    company: Ulid,
    asked_by: i64,
    until: Option<i64>,
    problems: usize,
) -> laravel::Result<()> {
    let (who, company) = tenancy::within(company, async |tx| names(tx, asked_by).await).await?;
    let email = ExportOver {
        subject: if until.is_some() {
            format!("Your export of {company} is ready")
        } else {
            format!("Your export of {company} could not be made")
        },
        name: who.name.clone(),
        company,
        until: until.map(manila),
        problems,
        url: format!("{}/company-export", laravel::config().app.url),
    };
    mail::to((who.email.as_str(), who.name.as_str()))
        .queue(email)
        .await?;
    Ok(())
}

/// Nobody gets an export any more that may hold what was just disposed of or
/// erased. Its files go once [`ClearExports`] is sent.
///
/// # Errors
///
/// Returns the database's error, so that nothing is erased without it.
pub async fn withdraw(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    db::query!(
        tx,
        "UPDATE company_exports SET state = 'withdrawn' WHERE state IN ('waiting', 'running', 'ready')"
    )
    .update()
    .await?;
    Ok(())
}

#[derive(db::FromRow)]
struct There {
    storage_key: String,
    size_bytes: i64,
    asked_at: Timestamp,
    name: String,
}

/// The export `id` if `reader` asked for it and can still fetch it; none when
/// it is over.
async fn there(company: Ulid, reader: i64, id: Ulid) -> laravel::Result<Option<There>> {
    let now = laravel::now().timestamp().as_second();
    tenancy::within(company, async |tx| {
        let state: Option<String> = db::query!(
            tx,
            "SELECT state FROM company_exports WHERE id = {id} AND asked_by = {reader}"
        )
        .scalar()
        .await?;
        if state.is_none() {
            laravel::abort!(404);
        }
        db::query!(
            tx,
            "SELECT e.storage_key, e.size_bytes, e.asked_at, c.name
             FROM company_exports e JOIN companies c ON c.id = e.company_id
             WHERE e.id = {id} AND e.asked_by = {reader} AND e.state = 'ready' AND e.until > to_timestamp({now})"
        )
        .select_one_as::<There>()
        .await
    })
    .await
}

const OPENED: &str = "company_export_opened";

/// Let this session fetch the export `id`, now that its owner typed their
/// password. It holds until they sign out, so that a download of many
/// gigabytes that breaks off can go on where it was.
///
/// # Errors
///
/// 404 for one that is not theirs; a validation error on `export` when it
/// can't be fetched any more; or the database's error.
pub async fn open(
    _reentered: &Reentered,
    session: &Session,
    company: Ulid,
    reader: i64,
    id: Ulid,
) -> laravel::Result<()> {
    if there(company, reader, id).await?.is_none() {
        invalid!(export => GONE);
    }
    session.put(OPENED, id);
    Ok(())
}

/// An export on its way to the admin who asked for it.
pub struct Given<S> {
    pub name: String,
    pub size: i64,
    /// From which byte on.
    pub start: i64,
    pub content: S,
}

/// The export `id`, from byte `start` on if it has that many.
///
/// # Errors
///
/// 404 for one that is not theirs or can't be fetched any more; 403 when
/// they did not type their password for it in this session; 503 when it
/// can't be logged or storage does not give it.
pub async fn fetch(
    storage: &Storage,
    session: &Session,
    (company, reader, id): (Ulid, i64, Ulid),
    start: i64,
    origin: &Origin,
) -> laravel::Result<Given<impl Stream<Item = laravel::Result<Bytes>> + Send + use<>>> {
    let Some(there) = there(company, reader, id).await? else {
        laravel::abort!(404);
    };
    if session.get::<Ulid>(OPENED) != Some(id) {
        laravel::abort!(403, "Download it from the Export page.");
    }
    let start = if start < there.size_bytes { start } else { 0 };
    let opened = match storage.open_export(&there.storage_key, start).await {
        Ok(opened) => opened,
        Err(error) => {
            laravel::report(error);
            laravel::abort!(503, crate::serving::NOT_NOW);
        }
    };
    let logged = activity::record_export_download(company, reader, origin).await?;
    let day = there
        .asked_at
        .in_tz("Asia/Manila")
        .map_err(|e| laravel::Error::msg(e.to_string()))?
        .strftime("%Y-%m-%d");
    Ok(Given {
        name: safe_name(&format!("{} export {day}.zip", there.name)),
        size: there.size_bytes,
        start,
        content: opened.give(logged),
    })
}
