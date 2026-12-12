//! Our Security log's writer (W2.4, D-147).
//!
//! Sign-ins, lockouts, company switches and our staff's console actions go
//! to a log of our own, apart from any company's Activity log: the app may
//! add to it but never read, change or delete it
//! (database/sql/0018_security_log.sql). Each row is one of the [`Event`]s
//! below and holds ids only, never an email address, a name or a search
//! term. Semgrep refuses any other insert into it.
//!
//! The events still go to the application log today; W1.10 moves them here
//! and builds our staff's view of it.

use laravel::db;
use laravel::str::{self, Ulid};

use crate::activity::Origin;

/// One security event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// Sign-in was locked after repeated failures; `user` when the address
    /// has an account.
    SignInLocked { user: Option<i64> },
    /// Someone signed in with a passkey.
    SignedInWithPasskey { user: i64 },
    /// A wrong password at re-entry locked the address (W1.9).
    ReentryLocked { user: i64 },
    /// Someone switched from one company to another (W1.5).
    Switched { user: i64, from: Ulid, to: Ulid },
    /// A switch's confirmation step was refused (W1.5).
    SwitchRefused { user: i64, from: Ulid, to: Ulid },
    /// Our staff created a company (W1.1).
    CompanyCreated { staff: i64, company: Ulid },
    /// Our staff suspended a company.
    CompanySuspended { staff: i64, company: Ulid },
    /// Our staff reactivated a company.
    CompanyReactivated { staff: i64, company: Ulid },
    /// Our staff invited a company's first admin (W1.4).
    FirstAdminInvited { staff: i64, company: Ulid },
}

/// An event as the log stores it: its name, who, the company and the other
/// company of a switch.
type Parts = (&'static str, Option<i64>, Option<Ulid>, Option<Ulid>);

impl Event {
    const fn parts(self) -> Parts {
        match self {
            Self::SignInLocked { user } => ("sign_in.locked", user, None, None),
            Self::SignedInWithPasskey { user } => ("sign_in.passkey", Some(user), None, None),
            Self::ReentryLocked { user } => ("reentry.locked", Some(user), None, None),
            Self::Switched { user, from, to } => {
                ("company.switched", Some(user), Some(to), Some(from))
            }
            Self::SwitchRefused { user, from, to } => {
                ("company.switch_refused", Some(user), Some(to), Some(from))
            }
            Self::CompanyCreated { staff, company } => {
                ("console.company_created", Some(staff), Some(company), None)
            }
            Self::CompanySuspended { staff, company } => (
                "console.company_suspended",
                Some(staff),
                Some(company),
                None,
            ),
            Self::CompanyReactivated { staff, company } => (
                "console.company_reactivated",
                Some(staff),
                Some(company),
                None,
            ),
            Self::FirstAdminInvited { staff, company } => (
                "console.first_admin_invited",
                Some(staff),
                Some(company),
                None,
            ),
        }
    }
}

/// Add `event` to the Security log, with where it came from when there was
/// a request. It commits on its own, outside any company transaction.
///
/// # Errors
///
/// Returns the database's error.
pub async fn record(event: Event, origin: Option<&Origin>) -> laravel::Result<()> {
    let (name, actor, company, other) = event.parts();
    let id = str::ulid();
    let ip = origin.map(|origin| origin.ip().to_string());
    let device = origin.map(Origin::device);
    db::query!(
        "SELECT security_add({id}, {name}, {actor}, {company}, {other}, {ip}::inet, {device})"
    )
    .statement()
    .await?;
    Ok(())
}
