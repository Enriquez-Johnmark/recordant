//! When a company leaves (W7.3, D-083, D-200).
//!
//! From the end of its contract, which our staff set in the console, a
//! company's records are read-only for [`DAYS`] days: its people sign in,
//! read and download, and the database refuses any change by the web app.
//! Then [`delete`] removes every row and every file of it, for good, and
//! [`certificate`] says what was deleted and what stays until when. The
//! company's own row stays, with its name and the dates.
//!
//! The deletes themselves are the database's `delete_this_company()`, which
//! runs as the purge role, refuses before the 30 days are over, and stops
//! everything when a table still holds something of the company.

use laravel::db::{self, Transaction};
use laravel::hash::{self, PasswordHash};
use laravel::str::{self, Ulid};
use laravel::time::{Timestamp, ToSpan};
use serde::Deserialize;

use crate::ledger::{self, Item};
use crate::mail::manila;
use crate::security::{self, Event};
use crate::storage::{Folder, Storage};
use crate::trash::Category;
use crate::{holds, tenancy};

/// How long the records can be read and exported after the contract ended.
pub const DAYS: i64 = 30;

/// When it should have been deleted, so late that we are told: 2 days before
/// the 7 we promise are over.
const OVERDUE_DAYS: i64 = DAYS + 5;

/// How long the last backup that holds something is kept (D-081).
pub(crate) const BACKUP_DAYS: i64 = 120;

const READ_ONLY: &str = "Your company is leaving Recordant, so its records can be read and downloaded, but not changed.";

/// What a company that is leaving is told when someone tries to change
/// something.
#[must_use]
pub const fn read_only() -> &'static str {
    READ_ONLY
}

/// Until when the records of this company, whose contract ended at
/// `leaving_at`, can be read for certain.
///
/// # Errors
///
/// Returns an error for a moment too far away to count from.
pub fn last_day(leaving_at: Timestamp) -> laravel::Result<Timestamp> {
    after(leaving_at, DAYS)
}

pub(crate) fn after(moment: Timestamp, days: i64) -> laravel::Result<Timestamp> {
    Ok(moment.checked_add((days * 24).hours())?)
}

/// When the contract of `company` ended; none while it goes on.
///
/// # Errors
///
/// Returns the database's error.
pub async fn since(tx: &mut Transaction<'_>, company: Ulid) -> laravel::Result<Option<Timestamp>> {
    let ended: Option<Option<Timestamp>> =
        db::query!(tx, "SELECT leaving_at FROM companies WHERE id = {company}")
            .scalar()
            .await?;
    Ok(ended.flatten())
}

/// End the contract of `company` now, or with `false` take that back. False
/// when there is no such company, or its records are deleted already.
///
/// # Errors
///
/// Returns the database's error.
pub async fn set(company: Ulid, leaving: bool) -> laravel::Result<bool> {
    let at = leaving.then(|| laravel::now().timestamp());
    let found: Option<bool> = db::query!("SELECT console_set_leaving({company}, {at})")
        .scalar()
        .await?;
    Ok(found == Some(true))
}

/// Whether the records of a company should have been deleted by now.
///
/// # Errors
///
/// Returns the database's error.
pub async fn one_is_overdue() -> laravel::Result<bool> {
    let since = after(laravel::now().timestamp(), -OVERDUE_DAYS)?;
    let overdue: Option<bool> = db::query!(
        "SELECT EXISTS (SELECT 1 FROM console_companies()
                        WHERE deleted_at IS NULL AND leaving_at < {since})"
    )
    .scalar()
    .await?;
    Ok(overdue == Some(true))
}

/// Why a company was not deleted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// Its contract goes on, as far as we know.
    NotLeaving,
    /// Its people can still read it until this moment.
    TooSoon(Timestamp),
    /// Nobody made an export since its contract ended.
    NotExported,
    /// These legal holds were never released (W11.2, D-235).
    OnHold(Vec<String>),
}

/// What the company was asked about, and wants all the same.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Confirmed {
    /// It does not want an export.
    pub without_export: bool,
    /// It knows that what is on legal hold goes too.
    pub despite_holds: bool,
}

impl Refusal {
    #[must_use]
    pub fn sentence(self) -> String {
        match self {
            Self::NotLeaving => {
                "Its contract has not ended: that is set in the staff console first.".to_owned()
            }
            Self::TooSoon(until) => format!(
                "Its people can read and download its records until {}.",
                manila(until.as_second())
            ),
            Self::OnHold(names) => format!(
                "It has legal holds that were never released: {}. Ask the company whether its records may still be deleted, and add --despite-holds when it says so in writing.",
                names.join("; ")
            ),
            Self::NotExported => "No export was made since its contract ended. Run company:export and hand it over, or add --without-export when the company does not want one.".to_owned(),
        }
    }
}

/// What a company was, once it is deleted.
#[derive(Debug, PartialEq, Eq)]
pub struct Deleted {
    pub company: Ulid,
    pub name: String,
    pub legal_name: Option<String>,
    pub leaving_at: Timestamp,
    pub deleted_at: Timestamp,
    pub counts: Counts,
}

/// How much of it there was.
#[derive(Debug, Default, Deserialize, PartialEq, Eq)]
pub struct Counts {
    pub documents: i64,
    pub versions: i64,
    pub contacts: i64,
    pub projects: i64,
    pub people: i64,
    pub log_entries: i64,
}

/// Delete everything of `company`, for good: its rows in one transaction,
/// then its files. One whose rows are gone already goes on with its files,
/// so running this again finishes what was interrupted.
///
/// # Errors
///
/// Returns the database's or the storage's error; nothing says that the
/// company is deleted before all of it is.
pub async fn delete(
    company: Ulid,
    storage: &Storage,
    confirmed: Confirmed,
) -> laravel::Result<Result<Deleted, Refusal>> {
    // Asked before anything goes: without its keys the files would stay.
    storage.originals()?;
    storage.quarantine()?;
    storage.exports()?;
    if of(company).await?.is_none() {
        let refusal =
            tenancy::within(company, async |tx| refusal(tx, company, confirmed).await).await?;
        if let Some(refusal) = refusal {
            return Ok(Err(refusal));
        }
        remove_rows(company, false).await?;
    }
    finish(company, storage).await.map(Ok)
}

/// The same once more, after a restore from backup brought it back (W7.4,
/// D-199). False when nothing of it was there.
///
/// # Errors
///
/// As [`delete`]. The files, which no restore of the database brings back,
/// are left to [`delete`], which says so when some are there.
pub async fn delete_again(company: Ulid) -> laravel::Result<bool> {
    if of(company).await?.is_some() {
        return Ok(false);
    }
    remove_rows(company, true).await?;
    Ok(true)
}

async fn refusal(
    tx: &mut Transaction<'_>,
    company: Ulid,
    confirmed: Confirmed,
) -> laravel::Result<Option<Refusal>> {
    let Some(ended) = since(tx, company).await? else {
        return Ok(Some(Refusal::NotLeaving));
    };
    let until = last_day(ended)?;
    if laravel::now().timestamp() < until {
        return Ok(Some(Refusal::TooSoon(until)));
    }
    let exported: Option<bool> = db::query!(
        tx,
        "SELECT EXISTS (SELECT 1 FROM activity_log
                        WHERE company_id = {company} AND action IN ('company.exported', 'company.export_downloaded') AND occurred_at >= {ended})"
    )
    .scalar()
    .await?;
    if !confirmed.without_export && exported != Some(true) {
        return Ok(Some(Refusal::NotExported));
    }
    let holds = holds::names_in_force(tx).await?;
    Ok((!confirmed.despite_holds && !holds.is_empty()).then_some(Refusal::OnHold(holds)))
}

async fn remove_rows(company: Ulid, again: bool) -> laravel::Result<()> {
    // Nobody can sign in with it: it is the hash of something nobody knows.
    let unknown = hash::make(str::random(48)).await?;
    // Inside the company the accounts of people who only have its client
    // portal are not to be seen, so accounts are emptied before (D-261).
    let accounts = async |tx: &mut Transaction<'_>| empty_accounts(tx, company, &unknown).await;
    tenancy::before_joining(company, accounts, async |tx, ()| {
        if again {
            tenancy::while_restoring(tx).await?;
        }
        ledger::note(tx, company, Item::Company(company), Category::Disposal).await?;
        db::query!(tx, "SELECT delete_this_company()")
            .select()
            .await?;
        Ok(())
    })
    .await?;
    security::record(Event::CompanyDeleted { company }).await
}

/// Take the name, the address and every way to sign in from whoever belonged
/// to `company` alone. Whoever belongs to another company too, to work there
/// or through its client portal, keeps their account.
async fn empty_accounts(
    tx: &mut Transaction<'_>,
    company: Ulid,
    unknown: &PasswordHash,
) -> laravel::Result<()> {
    // An email that could not be sent waits here with its address.
    let id = company.to_string();
    db::query!(
        tx,
        "DELETE FROM failed_jobs f
         WHERE strpos(f.payload, {id}) > 0
            OR EXISTS (SELECT 1 FROM users u
                       WHERE u.id IN (SELECT user_id FROM people_of_company_alone({company})) AND strpos(f.payload, u.email) > 0)"
    )
    .delete()
    .await?;
    db::query!(
        tx,
        "UPDATE users SET name = 'Former member', email = 'left-' || id || '@recordant.invalid',
                password = {unknown}, remember_token = NULL, mfa_secret = NULL,
                mfa_confirmed_at = NULL, mfa_last_step = NULL, email_verified_at = NULL
         WHERE id IN (SELECT user_id FROM people_of_company_alone({company}))"
    )
    .update()
    .await?;
    db::query!(tx, "DELETE FROM passkeys WHERE user_id IN (SELECT user_id FROM people_of_company_alone({company}))")
        .delete()
        .await?;
    db::query!(
        tx,
        "DELETE FROM sign_in_accounts WHERE user_id IN (SELECT user_id FROM people_of_company_alone({company}))"
    )
    .delete()
    .await?;
    db::query!(
        tx,
        "DELETE FROM recovery_codes WHERE user_id IN (SELECT user_id FROM people_of_company_alone({company}))"
    )
    .delete()
    .await?;
    db::query!(tx, "DELETE FROM sessions WHERE user_id IN (SELECT user_id FROM people_of_company_alone({company}))")
        .delete()
        .await?;
    Ok(())
}

/// Remove every copy of every file, and look whether any is left.
async fn finish(company: Ulid, storage: &Storage) -> laravel::Result<Deleted> {
    let folder = tenancy::within(company, async |tx| Folder::of(tx, company).await).await?;
    storage.empty_originals(&folder).await?;
    storage.empty_quarantine(&folder).await?;
    storage.empty_exports(&folder).await?;
    storage.drop_derived(&folder.prefix()).await?;
    of(company)
        .await?
        .ok_or_else(|| laravel::Error::msg("the company is still there"))
}

#[derive(db::FromRow)]
struct Row {
    name: String,
    legal_name: Option<String>,
    leaving_at: Timestamp,
    deleted_at: Timestamp,
    counts: String,
}

/// What `company` was; none while it is there.
async fn of(company: Ulid) -> laravel::Result<Option<Deleted>> {
    let row = tenancy::within(company, async |tx| {
        db::query!(
            tx,
            "SELECT name, legal_name, leaving_at, deleted_at, deleted_counts::text AS counts
             FROM companies WHERE id = {company} AND deleted_at IS NOT NULL"
        )
        .select_as::<Row>()
        .await
    })
    .await?
    .into_iter()
    .next();
    row.map(|row| {
        Ok(Deleted {
            company,
            name: row.name,
            legal_name: row.legal_name,
            leaving_at: row.leaving_at,
            deleted_at: row.deleted_at,
            counts: serde_json::from_str(&row.counts)?,
        })
    })
    .transpose()
}

/// What the company is given in the end, as text.
///
/// # Errors
///
/// Returns an error for dates too far away to count from.
pub fn certificate(deleted: &Deleted) -> laravel::Result<String> {
    let day = |moment: Timestamp| manila(moment.as_second());
    let Counts {
        documents,
        versions,
        contacts,
        projects,
        people,
        log_entries,
    } = &deleted.counts;
    Ok(format!(
        include_str!("leaving/certificate.txt"),
        name = deleted.name,
        legal_name = deleted.legal_name.as_deref().unwrap_or(&deleted.name),
        id = deleted.company,
        ended = day(deleted.leaving_at),
        deleted = day(deleted.deleted_at),
        backups = day(after(deleted.deleted_at, BACKUP_DAYS)?),
        backup_days = BACKUP_DAYS,
        documents = documents,
        versions = versions,
        contacts = contacts,
        projects = projects,
        people = people,
        log_entries = log_entries,
    ))
}
