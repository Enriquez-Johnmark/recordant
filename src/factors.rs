//! Resetting someone's two-step sign-in (W1.6, D-144), for a person who
//! lost every way to finish signing in: their phone, their passkeys and
//! their recovery codes.
//!
//! - A company admin may reset a member of their company (403 otherwise);
//!   someone outside the company is not found (404, D-052).
//! - Only for someone who belongs to no other company: an admin of one
//!   company must not weaken a person's access to another. Anyone else is
//!   reset by an operator with `mfa:reset` (`reset_by_operator`).
//! - Not oneself: the Account page is for that, and a reset would sign the
//!   admin out.
//! - A reset removes the app, the passkeys and the recovery codes, and signs
//!   the person out everywhere, so the next sign-in asks them to set up a
//!   second step again. It is logged in the same transaction.
//! - It needs a password re-entry (W1.9, D-143): only `reentry::require`
//!   gives the proof. The page that calls it comes with W7.1.
//!
//! Signing out everywhere deletes the person's sessions, which production
//! keeps in the database (D-141), and their remember-me token.

use laravel::db::{self, Transaction};
use laravel::str::{self, Ulid};
use serde_json::{Value, json};

use crate::abilities::{self, Ability};
use crate::reentry::Reentered;
use crate::tenancy;

/// What the admin is told about someone who also works for another company.
pub const ELSEWHERE: &str =
    "This person's two-step sign-in can only be reset by Recordant support.";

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
    tenancy::within(company, async |tx| {
        abilities::in_company(tx, actor)
            .await?
            .require(Ability::Admin)?;

        let found: Option<i64> = db::query!(
            tx,
            "SELECT user_id FROM memberships WHERE user_id = {member} FOR UPDATE"
        )
        .scalar()
        .await?;
        if found.is_none() {
            laravel::abort!(404);
        }
        if member == actor {
            laravel::abort!(422, ONESELF);
        }
        // The one lookup that sees every company, so it can count them;
        // which companies they are stays unread.
        let companies: Option<i64> =
            db::query!(tx, "SELECT count(*) FROM user_company_ids({member})")
                .scalar()
                .await?;
        if companies.unwrap_or(0) != 1 {
            laravel::abort!(422, ELSEWHERE);
        }

        let removed = clear(tx, member).await?;
        let entry = str::ulid();
        db::query!(
            tx,
            "INSERT INTO activity_log (company_id, id, actor_id, action, subject_type, detail)
             VALUES ({company}, {entry}, {actor}, 'member.two_step_reset', 'user', {removed}::jsonb)"
        )
        .insert()
        .await?;
        Ok(())
    })
    .await?;

    tracing::info!(target: "recordant::security", actor, member, "two-step sign-in reset by an admin");
    Ok(())
}

/// Remove `member`'s app, passkeys and recovery codes, and sign them out
/// everywhere. Returns what was removed, for the log.
async fn clear(tx: &mut Transaction<'_>, member: i64) -> laravel::Result<String> {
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

    let removed: Value = json!({
        "user_id": member,
        "app": had_app.unwrap_or(false),
        "passkeys": passkeys,
        "recovery_codes_left": codes.unwrap_or(0),
        "sessions": sessions,
    });
    Ok(removed.to_string())
}
