//! Deactivating and reactivating the people of a company (W7.1, D-165).
//!
//! - Only company admins may (403 otherwise), never on themselves; someone
//!   outside the company is not found (404, D-052).
//! - Deactivating marks the membership (`deactivated_at`) and deletes
//!   nothing: the person's name stays on what they did, and reactivating
//!   gives back their role, Folder access and private filters.
//! - A deactivated person is out at once. The database's lookups no longer
//!   give them the company (0040), so the next request of an open session
//!   finds none, and someone with no other company is signed out everywhere.
//!   Their other companies are untouched, and nothing here tells the admin
//!   whether there are any.
//! - Their role still counts as in use, and may be changed first.
//! - Reactivating gives access again, so those who manage a Confidential
//!   folder it opens are told (`src/confidential.rs`).
//!
//! A query that lists the company's people to choose from, or that decides
//! by membership, leaves the deactivated out with `deactivated_at IS NULL`;
//! Semgrep asks every query on `memberships` to say which it wants
//! (`recordant.memberships-say-who-is-deactivated`).

use std::collections::HashSet;

use laravel::db::{self, Transaction};
use laravel::str::Ulid;
use laravel::validation::invalid;

use crate::abilities::{self, Ability};
use crate::activity::{self, Event};
use crate::confidential::{self, Cause};
use crate::connections;
use crate::portal;
use crate::reentry::Reentered;
use crate::roles;

/// What an admin who picks themselves is told.
pub const ONESELF: &str = "Another admin has to deactivate you.";

#[derive(db::FromRow)]
struct Membership {
    role: String,
    active: bool,
}

/// The membership of `member`, locked for a change.
async fn membership(tx: &mut Transaction<'_>, member: i64) -> laravel::Result<Membership> {
    let found = db::query!(
        tx,
        "SELECT r.name AS role, m.deactivated_at IS NULL AS active
         FROM memberships m
         JOIN roles r ON r.company_id = m.company_id AND r.id = m.role_id
         WHERE m.user_id = {member}
         FOR UPDATE OF m"
    )
    .select_as::<Membership>()
    .await?
    .pop();
    match found {
        Some(found) => Ok(found),
        None => laravel::abort!(404),
    }
}

/// End `member`'s access to `company`, as the company admin `actor`. Someone
/// already deactivated stays so, and nothing is logged.
///
/// # Errors
///
/// 403 when `actor` is not a company admin; 404 when `member` is not in the
/// company; a validation error when they are `actor`, or the company's last admin; or a
/// query's error. Nothing changes on error.
pub async fn deactivate(
    _reentered: &Reentered,
    company: Ulid,
    actor: i64,
    member: i64,
) -> laravel::Result<()> {
    abilities::within_requiring(company, actor, Ability::Admin, async |tx| {
        roles::take_role_lock(tx).await?;
        let found = membership(tx, member).await?;
        if member == actor {
            invalid!(member => ONESELF);
        }
        if !found.active {
            return Ok(());
        }
        db::query!(
            tx,
            "UPDATE memberships SET deactivated_at = now(), deactivated_by = {actor} WHERE user_id = {member}"
        )
        .update()
        .await?;
        roles::keeps_an_admin(tx).await?;
        let event = Event::MemberDeactivated {
            member,
            role: &found.role,
        };
        activity::record(tx, company, Some(actor), &event).await?;
        connections::end_all_of(tx, company, actor, member).await?;

        // Which other companies they can still open, to work in or through
        // a client portal (D-261), stays unread: this only asks whether there
        // is one, to know whether any session of theirs may go on.
        let elsewhere: Option<bool> = db::query!(
            tx,
            "SELECT EXISTS (SELECT 1 FROM user_company_ids({member}))
                 OR EXISTS (SELECT 1 FROM portal_companies({member}))"
        )
        .scalar()
        .await?;
        if elsewhere != Some(true) {
            db::query!(tx, "DELETE FROM sessions WHERE user_id = {member}")
                .delete()
                .await?;
            db::query!(
                tx,
                "UPDATE users SET remember_token = NULL WHERE id = {member}"
            )
            .update()
            .await?;
        }
        Ok(())
    })
    .await
}

/// Give `member` back their access to `company`, as the company admin
/// `actor`, with the role and Folder access they have. Someone who is not
/// deactivated is left as they are.
///
/// # Errors
///
/// 403 when `actor` is not a company admin; 404 when `member` is not in the
/// company; or a query's error. Nothing changes on error.
pub async fn reactivate(
    _reentered: &Reentered,
    company: Ulid,
    actor: i64,
    member: i64,
) -> laravel::Result<()> {
    let notices = abilities::within_requiring(company, actor, Ability::Admin, async |tx| {
        roles::take_role_lock(tx).await?;
        let found = membership(tx, member).await?;
        if found.active {
            return Ok(confidential::Notices::default());
        }
        db::query!(
            tx,
            "UPDATE memberships SET deactivated_at = NULL, deactivated_by = NULL WHERE user_id = {member}"
        )
        .update()
        .await?;
        portal::works_here_now(tx, company, actor, member).await?;
        let event = Event::MemberReactivated {
            member,
            role: &found.role,
        };
        activity::record(tx, company, Some(actor), &event).await?;
        confidential::newly_open(tx, actor, member, &HashSet::new(), Cause::Reactivated).await
    })
    .await?;
    notices.send().await;
    Ok(())
}

/// Someone who alone manages a Confidential folder.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, db::FromRow)]
pub struct OnlyManager {
    pub user_id: i64,
    pub folder: String,
}

/// The people who alone manage a Confidential folder, for the warning before
/// one of them is deactivated (D-165). Only Folders an admin may know by
/// name: a closed one's subfolders are never named (D-152).
///
/// # Errors
///
/// Returns the database's error.
pub async fn only_managers(tx: &mut Transaction<'_>) -> laravel::Result<Vec<OnlyManager>> {
    db::query!(
        tx,
        "SELECT min(m.user_id) AS user_id, f.name AS folder
         FROM folders f
         LEFT JOIN folders above ON above.company_id = f.company_id AND above.id = f.parent_id
         JOIN folder_grants g ON g.company_id = f.company_id AND g.folder_id = f.id AND g.level = 'manage'
         JOIN memberships m ON m.company_id = g.company_id AND m.deactivated_at IS NULL
              AND (m.user_id = g.user_id OR m.role_id = g.role_id)
         WHERE f.marked_confidential AND above.confidential IS NOT TRUE
         GROUP BY f.id, f.name
         HAVING count(DISTINCT m.user_id) = 1
         ORDER BY lower(f.name), f.id"
    )
    .select_as::<OnlyManager>()
    .await
}
