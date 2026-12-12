//! Password re-entry (W1.9, F1.11, D-143): a dangerous action needs the
//! person's password typed again within the last ten minutes.
//!
//! - The ten minutes count from the re-entry and are not extended by
//!   activity, so an unattended screen cannot keep them going.
//! - Any successful check of the person's own password starts them: a
//!   completed sign-in, the Account page's password checks and the re-entry
//!   itself (`POST /confirm-password`).
//! - A dangerous action calls `require`, which refuses with an error on the
//!   `reentry` field; the page then asks for the password in its re-entry
//!   dialog and sends the action again.
//! - Functions that do dangerous things take the `Reentered` proof that only
//!   `require` gives (`roles::change_member_role`, `roles::change_abilities`),
//!   so they cannot be called without a recent re-entry.
//! - Wrong passwords count toward the sign-in lockout (W1.3). The try that
//!   locks the address also signs this session out: ten wrong passwords in a
//!   signed-in session most likely mean someone else is at the screen.

use laravel::auth::Auth;
use laravel::hash::Password;
use laravel::inertia;
use laravel::prelude::*;
use laravel::validation::invalid;

use crate::http::handlers::auth as sign_in;
use crate::models::User;
use crate::security::{self, Event, Reason};
use crate::{lockout, mfa};

/// When the person last proved they know their password, as Unix seconds
/// from `mfa::now()`, so tests can travel in time.
const CONFIRMED_AT: &str = "reentry.confirmed_at";

/// How long a re-entry lasts (D-143).
pub const WINDOW_SECONDS: u64 = 10 * 60;

/// What the page is told when an action needs the password again.
pub const NEEDED: &str = "Enter your password to continue.";

/// What a wrong current password is told.
pub const WRONG_PASSWORD: &str = "That is not your current password.";

/// Proof that the person typed their password within the last ten minutes.
/// Only `require` and a successful `check` make one.
///
/// ```compile_fail
/// // Outside this module the proof cannot be made by hand.
/// let proof = app::reentry::Reentered { _private: () };
/// ```
#[derive(Debug)]
pub struct Reentered {
    _private: (),
}

impl Reentered {
    /// For `testing::reentered` only: the role tests call `roles` directly,
    /// with no request and so no session to prove a re-entry in. Semgrep
    /// (`recordant.test-helpers-stay-in-tests`) keeps it out of the app.
    #[doc(hidden)]
    pub(crate) const fn minted_for_tests() -> Self {
        Self { _private: () }
    }
}

/// The outcome of checking the person's password.
#[derive(Debug)]
pub enum Check {
    /// The password was right; the ten minutes start now.
    Passed(Reentered),
    /// The password was wrong for the last allowed time: the address is
    /// locked. Answer with `sign_out_locked`.
    Locked,
}

/// Note a successful check of the person's password: the ten minutes start.
pub fn record(session: &Session) {
    session.put(CONFIRMED_AT, mfa::now());
}

/// End any re-entry: switching company asks for the password again before
/// the next dangerous action (W1.5, D-146).
pub fn forget(session: &Session) {
    session.forget(CONFIRMED_AT);
}

/// The proof of a re-entry within the last ten minutes.
///
/// # Errors
///
/// A validation error on the `reentry` field when there is none, so the page
/// asks for the password.
pub fn require(session: &Session) -> laravel::Result<Reentered> {
    let recent = session
        .get::<u64>(CONFIRMED_AT)
        .is_some_and(|at| mfa::now().saturating_sub(at) < WINDOW_SECONDS);
    if !recent {
        invalid!(reentry => NEEDED);
    }
    Ok(Reentered { _private: () })
}

/// Check the signed-in person's own password, from `ip`. A right one starts
/// the ten minutes; a wrong one counts toward the sign-in lockout.
///
/// # Errors
///
/// A validation error on `current_password` when the password is wrong or the
/// address is already locked (the session stays: someone else may have
/// locked it from the sign-in page); 429 when this IP tries too often; or a
/// query's error.
pub async fn check(
    auth: &Auth<User>,
    session: &Session,
    user: &User,
    ip: &str,
    password: &Password,
) -> laravel::Result<Check> {
    lockout::check(&user.email, ip).await??;
    if lockout::locked(&user.email).await? {
        invalid!(current_password => lockout::LOCKED);
    }
    if auth.validate(&user.email, password).await?.is_none() {
        if lockout::failed(&user.email, ip).await? {
            security::record_or_report(Event::ReentryLocked { user: user.id }).await;
            return Ok(Check::Locked);
        }
        invalid!(current_password => WRONG_PASSWORD);
    }
    lockout::passed(&user.email, ip).await?;
    record(session);
    Ok(Check::Passed(Reentered { _private: () }))
}

/// Sign this session out after its wrong password or code locked the
/// address, log it (D-148), and say why on the sign-in page.
///
/// # Errors
///
/// When the session cannot be ended or the message cannot be flashed.
pub async fn sign_out_locked(auth: &Auth<User>) -> laravel::Result<Redirect> {
    if let Some(user) = auth.user().await? {
        security::record_or_report(Event::SignedOut {
            user: user.id,
            reason: Reason::Locked,
        })
        .await;
    }
    auth.logout().await?;
    inertia::flash("status", lockout::LOCKED)?;
    Ok(redirect!(sign_in::show_login))
}
