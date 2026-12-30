//! A company's own settings (W7.1, D-165): how long its people may be idle
//! before they are signed out (W1.7, D-141), and whether its admins get the
//! Activity log's fingerprint by email (W11.6, D-226). Admins only, with a
//! password re-entry; each change is an Activity log entry with the old and
//! the new value. The rest of the company's record is our staff's to change.

use laravel::db;
use laravel::str::Ulid;
use laravel::validation::invalid;
use serde_json::{Value, json};

use crate::abilities::{self, Ability};
use crate::activity::{self, Event};
use crate::reentry::Reentered;
use crate::tenancy;

/// The idle times to choose from, in minutes; the last is the standard one.
pub const IDLE_CHOICES: [i16; 4] = [15, 30, 45, 60];

/// The idle time of a company that never chose one (D-058).
pub const STANDARD_IDLE: i16 = 60;

/// The company's record as its admins see it.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, db::FromRow)]
pub struct Settings {
    pub name: String,
    pub legal_name: Option<String>,
    pub tin: Option<String>,
    pub idle_minutes: i16,
    /// Whether its admins get the fingerprint of the Activity log by email
    /// once a week (W11.6).
    pub fingerprint_emails: bool,
    /// Who may share Documents outside (W12.1): `nobody`, `manage` or
    /// `contribute`.
    pub share_links: String,
    /// Whether people may make links through which someone outside sends files
    /// (W12.3).
    pub upload_links: bool,
    /// What people must sign in with (W15.8): `google` or `microsoft`, and
    /// the organisation there. None when a password will do.
    pub sign_in_provider: Option<String>,
    pub sign_in_organisation: Option<String>,
}

/// Read `company`'s settings.
///
/// # Errors
///
/// Returns the database's error.
pub async fn of(company: Ulid) -> laravel::Result<Settings> {
    crate::tenancy::within(company, async |tx| {
        let settings = db::query!(
            tx,
            "SELECT name, legal_name, tin, coalesce(idle_minutes, {STANDARD_IDLE}) AS idle_minutes,
                    fingerprint_emails, share_links, upload_links, sign_in_provider, sign_in_organisation
             FROM companies WHERE id = {company}"
        )
        .select_as::<Settings>()
        .await?
        .pop();
        match settings {
            Some(settings) => Ok(settings),
            None => laravel::abort!(404),
        }
    })
    .await
}

/// A company's own record: what our staff keep of it, and correct.
#[derive(Debug, db::FromRow)]
pub struct Record {
    pub name: String,
    pub legal_name: Option<String>,
    pub tin: Option<String>,
}

/// What became of a correction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Correction {
    Done,
    /// It says already what was typed.
    Nothing,
    /// Another company has a name like it.
    Taken,
}

/// Correct `company`'s own record, for our staff (D-264). Its log says what
/// changed and why, as done by Recordant: who of us it was is in ours.
///
/// # Errors
///
/// 404 when there is no such company, or its records are deleted; or the
/// database's error.
pub async fn correct(
    _reentered: &Reentered,
    company: Ulid,
    to: &Record,
    slug: &str,
    reason: &str,
) -> laravel::Result<Correction> {
    tenancy::within(company, async |tx| {
        let was = db::query!(
            tx,
            "SELECT name, legal_name, tin FROM companies WHERE id = {company} FOR NO KEY UPDATE"
        )
        .select_as::<Record>()
        .await?
        .pop();
        let Some(was) = was else {
            laravel::abort!(404);
        };
        let (old, new) = changed(&was, to);
        if new.as_object().is_none_or(serde_json::Map::is_empty) {
            return Ok(Correction::Nothing);
        }
        let (name, legal_name, tin) = (&to.name, &to.legal_name, &to.tin);
        let done: Option<String> = db::query!(
            tx,
            "SELECT console_correct_company({company}, {name}, {legal_name}, {tin}, {slug})"
        )
        .scalar()
        .await?;
        match done.as_deref() {
            Some("corrected") => {}
            Some("taken") => return Ok(Correction::Taken),
            _ => laravel::abort!(404),
        }
        let event = Event::CompanyCorrected {
            old: &old,
            new: &new,
            reason,
        };
        activity::record(tx, company, None, &event).await?;
        Ok(Correction::Done)
    })
    .await
}

/// What differs, as it was and as it is.
fn changed(was: &Record, is: &Record) -> (Value, Value) {
    let (mut old, mut new) = (serde_json::Map::new(), serde_json::Map::new());
    for (field, before, after) in [
        ("name", Some(&was.name), Some(&is.name)),
        (
            "legal_name",
            was.legal_name.as_ref(),
            is.legal_name.as_ref(),
        ),
        ("tin", was.tin.as_ref(), is.tin.as_ref()),
    ] {
        if before != after {
            old.insert(field.to_owned(), json!(before));
            new.insert(field.to_owned(), json!(after));
        }
    }
    (Value::Object(old), Value::Object(new))
}

/// Set how many minutes the people of `company` may be idle. It holds from
/// everyone's next request.
///
/// # Errors
///
/// A validation error on `idle_minutes` when it is not one of the choices;
/// 403 when `actor` is not a company admin; or the database's error.
pub async fn set_idle_minutes(
    _reentered: &Reentered,
    company: Ulid,
    actor: i64,
    minutes: i16,
) -> laravel::Result<()> {
    if !IDLE_CHOICES.contains(&minutes) {
        invalid!(idle_minutes => "Choose one of the times in the list.");
    }
    abilities::within_requiring(company, actor, Ability::Admin, async |tx| {
        let old: Option<i16> = db::query!(
            tx,
            "SELECT coalesce(idle_minutes, {STANDARD_IDLE}) FROM companies WHERE id = {company} FOR NO KEY UPDATE"
        )
        .scalar()
        .await?;
        let old = old.unwrap_or(STANDARD_IDLE);
        if old == minutes {
            return Ok(());
        }
        db::query!(
            tx,
            "UPDATE companies SET idle_minutes = {minutes}, updated_at = now() WHERE id = {company}"
        )
        .update()
        .await?;
        let event = Event::IdleTimeChanged { old, new: minutes };
        activity::record(tx, company, Some(actor), &event).await
    })
    .await
}

/// Send the admins of `company` the fingerprint of its Activity log once a
/// week, or no longer (W11.6).
///
/// # Errors
///
/// 403 when `actor` is not a company admin, or the database's error.
pub async fn send_fingerprints(
    _reentered: &Reentered,
    company: Ulid,
    actor: i64,
    on: bool,
) -> laravel::Result<()> {
    abilities::within_requiring(company, actor, Ability::Admin, async |tx| {
        let changed = db::query!(
            tx,
            "UPDATE companies SET fingerprint_emails = {on}, updated_at = now()
             WHERE id = {company} AND fingerprint_emails <> {on}"
        )
        .update()
        .await?;
        if changed == 0 {
            return Ok(());
        }
        let event = Event::FingerprintEmailsChanged { on };
        activity::record(tx, company, Some(actor), &event).await
    })
    .await
}
