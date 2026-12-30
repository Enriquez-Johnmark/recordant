//! Resetting someone's two-step sign-in (W1.6, D-144), for a person who
//! lost every way to finish signing in: their phone, their passkeys and
//! their recovery codes.
//!
//! - A company admin may reset a member of their company (403 otherwise);
//!   someone outside the company is not found (404, D-052).
//! - Only for someone who belongs to no other company, its client portal
//!   included (D-261): an admin of one company must not weaken a person's
//!   access to another. Anyone else is reset by an operator with `mfa:reset`
//!   (`reset_by_operator`).
//! - Not oneself: the Account page is for that, and a reset would sign the
//!   admin out.
//! - A reset removes the app, the passkeys and the recovery codes, and signs
//!   the person out everywhere, so the next sign-in asks them to set up a
//!   second step again. It is logged in the same transaction.
//! - It needs a password re-entry (W1.9, D-143): only `reentry::require`
//!   gives the proof. The People page calls it (W7.1), and the person gets
//!   an email that says who did it and when (D-165).
//!
//! Signing out everywhere deletes the person's sessions, which production
//! keeps in the database (D-141), and their remember-me token.

use laravel::db::{self, Transaction};
use laravel::mail;
use laravel::str::{self, Ulid};
use laravel::validation::invalid;

use crate::abilities::{self, Ability};
use crate::activity::{self, Event, TwoStepRemoved};
use crate::mail::{TwoStepResetByAdmin, manila};
use crate::reentry::Reentered;
use crate::security;

/// What the admin is told about someone who also belongs to another company.
pub const ELSEWHERE: &str =
    "This person's two-step sign-in can only be reset by Recordant support.";

/// What the admin is told about someone who is deactivated (W7.1).
pub const NOT_WORKING_HERE: &str =
    "This person is deactivated. Reactivate them before resetting their two-step sign-in.";

/// What the admin is told when they pick themselves.
pub const ONESELF: &str = "Change your own two-step sign-in on your Account page.";

/// Reset the two-step sign-in of `member`, a member of `company`, as the
/// company admin `actor`.
///
/// # Errors
///
/// 403 when `actor` is not a company admin; 404 when `member` is not in the
/// company; 422 when `member` is `actor` or also belongs to another company;
/// or a query's error. Nothing changes on error.
pub async fn reset_member(
    _reentered: &Reentered,
    company: Ulid,
    actor: i64,
    member: i64,
) -> laravel::Result<()> {
    let (address, email) =
        abilities::within_requiring(company, actor, Ability::Admin, async |tx| {
            let active: Option<bool> = db::query!(
                tx,
                "SELECT deactivated_at IS NULL FROM memberships WHERE user_id = {member} FOR UPDATE"
            )
            .scalar()
            .await?;
            let Some(active) = active else {
                laravel::abort!(404)
            };
            if !active {
                invalid!(member => NOT_WORKING_HERE);
            }
            if member == actor {
                invalid!(member => ONESELF);
            }
            // As someone who works there or through its client portal, and in
            // a suspended company too (D-261); which one stays unread.
            let elsewhere: Option<bool> = db::query!(tx, "SELECT belongs_elsewhere({member})")
                .scalar()
                .await?;
            if elsewhere != Some(false) {
                invalid!(member => ELSEWHERE);
            }

            let removed = clear(tx, member).await?;
            activity::record(tx, company, Some(actor), &Event::TwoStepReset { removed }).await?;

            let row = db::query!(
                tx,
                "SELECT u.name, u.email, a.name AS admin, c.name AS company
             FROM users u, users a, companies c
             WHERE u.id = {member} AND a.id = {actor} AND c.id = {company}"
            )
            .select_one()
            .await?;
            let Some(row) = row else { laravel::abort!(404) };
            let email = TwoStepResetByAdmin {
                name: row.try_get("name")?,
                admin: row.try_get("admin")?,
                company: row.try_get("company")?,
                at: manila(laravel::now().timestamp().as_second()),
                login_url: format!("{}/login", laravel::config().app.url),
            };
            Ok((row.try_get::<String>("email")?, email))
        })
        .await?;

    security::record(security::Event::TwoStepResetByAdmin {
        admin: actor,
        member,
        company,
    })
    .await?;
    // The reset stands whether or not its email can be queued.
    let name = email.name.clone();
    if let Err(error) = mail::to((address.as_str(), name.as_str()))
        .queue(email)
        .await
    {
        laravel::report(error);
    }
    Ok(())
}

/// Remove `member`'s app, passkeys and recovery codes, and sign them out
/// everywhere. Returns what was removed, for the log.
async fn clear(tx: &mut Transaction<'_>, member: i64) -> laravel::Result<TwoStepRemoved> {
    let had_app: Option<bool> = db::query!(
        tx,
        "SELECT mfa_confirmed_at IS NOT NULL FROM users WHERE id = {member} FOR UPDATE"
    )
    .scalar()
    .await?;
    db::query!(
        tx,
        "UPDATE users
         SET mfa_secret = NULL, mfa_confirmed_at = NULL, mfa_last_step = NULL, remember_token = NULL
         WHERE id = {member}"
    )
    .update()
    .await?;
    let passkeys = db::query!(tx, "DELETE FROM passkeys WHERE user_id = {member}")
        .delete()
        .await?;
    let codes: Option<i64> = db::query!(
        tx,
        "SELECT count(*) FROM recovery_codes WHERE user_id = {member} AND used_at IS NULL"
    )
    .scalar()
    .await?;
    db::query!(tx, "DELETE FROM recovery_codes WHERE user_id = {member}")
        .delete()
        .await?;
    let sessions = db::query!(tx, "DELETE FROM sessions WHERE user_id = {member}")
        .delete()
        .await?;

    Ok(TwoStepRemoved {
        user_id: member,
        app: had_app.unwrap_or(false),
        passkeys: i64::try_from(passkeys)?,
        recovery_codes_left: codes.unwrap_or(0),
        sessions: i64::try_from(sessions)?,
    })
}
