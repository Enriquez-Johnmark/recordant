//! A company's own settings (W7.1, D-165). For now one: how long its people
//! may be idle before they are signed out (W1.7, D-141). Admins only, with a
//! password re-entry; each change is an Activity log entry with the old and
//! the new value. The rest of the company's record is our staff's to change.

use laravel::db;
use laravel::str::Ulid;
use laravel::validation::invalid;

use crate::abilities::{self, Ability};
use crate::activity::{self, Event};
use crate::reading::{self, Progress};
use crate::reentry::Reentered;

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
}

/// How the reading of the company's files goes (W4.3, D-097).
///
/// # Errors
///
/// Returns the database's error.
pub async fn reading(company: Ulid) -> laravel::Result<Progress> {
    crate::tenancy::within(company, async |tx| reading::progress(tx).await).await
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
            "SELECT name, legal_name, tin, coalesce(idle_minutes, {STANDARD_IDLE}) AS idle_minutes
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
