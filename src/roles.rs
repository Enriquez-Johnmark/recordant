//! Role changes (W1.8, F1.7, W7.1): give a member another role, and add,
//! change or delete the company's roles.
//!
//! - Only company admins may change roles (403 otherwise), and nobody
//!   changes their own (D-165).
//! - A member or role of another company is not found (404, D-052).
//! - Every change is logged with its old and new values, in the same
//!   transaction as the change, so there is no change without its entry.
//! - The Admin role never changes, and the three presets are never deleted;
//!   the database refuses both too (0040). Every role has `use`: a person
//!   who should not work in the company is deactivated (`src/members.rs`).
//! - A company always keeps at least one member who holds `admin`, so nobody
//!   locks the company out of its own settings.
//! - Changes in one company run one at a time (they lock that company's
//!   roles), so two admins demoting each other cannot both succeed.
//! - When another role lets someone into a Confidential folder, those who
//!   manage it are told (`src/confidential.rs`). A new role is on no
//!   Folder's list, whatever it was copied from.
//!
//! - A change needs a password re-entry within the last ten minutes (W1.9,
//!   D-143): the functions take the `Reentered` proof that only
//!   `reentry::require` gives, so no page can call them without one.

use laravel::db::{self, Transaction};
use laravel::str::{self, Ulid};
use laravel::validation::invalid;

use crate::abilities::{self, Abilities, Ability};
use crate::activity::{self, Event, RoleState};
use crate::confidential::{self, Cause, Notices};
use crate::reentry::Reentered;

/// The longest name of a role, as the database holds it (0008).
pub const NAME_LENGTH: usize = 60;

/// Roles a company may have.
pub const MOST: i64 = 50;

/// What an admin who picks themselves is told.
pub const ONESELF: &str = "Another admin has to change your role.";
/// What an admin whose change would leave no admin is told.
pub const LAST_ADMIN: &str = "The company must keep at least one admin.";
/// What a name another role has is told.
pub const NAME_TAKEN: &str = "There is already a role with this name.";
/// What someone who tries to change the Admin role is told.
pub const ADMIN_FIXED: &str = "The Admin role can't be changed. Copy it to make your own.";
/// What someone who tries to delete a preset is told.
pub const PRESET_KEPT: &str = "Admin, Staff and Viewer can't be deleted.";
/// What someone who tries to delete a role in use is told.
pub const IN_USE: &str = "Someone has this role, or an invitation is waiting for it. Give them another role, or cancel the invitation, before deleting it.";
/// What deleting a role is told that a step of an approval names (W10.1).
pub const APPROVES: &str = "This role approves Versions of a Document type, or a Version waits for it. Change those steps on the Document types page, and cancel what waits, before deleting it.";
/// What someone who adds one role too many is told.
pub const TOO_MANY: &str = "A company can have at most 50 roles. Delete one you no longer use.";

/// Give `member` the company role `role`.
///
/// # Errors
///
/// 403 when `actor` is not a company admin; 404 when `member` is not in the
/// company or `role` is not one of its roles; a validation error when `member` is `actor`,
/// or the change would leave the company without an admin; or a query's
/// error. Nothing changes on error.
pub async fn change_member_role(
    _reentered: &Reentered,
    company: Ulid,
    actor: i64,
    member: i64,
    role: Ulid,
) -> laravel::Result<()> {
    let notices = abilities::within_requiring(company, actor, Ability::Admin, async |tx| {
        take_role_lock(tx).await?;

        // A deactivated person's role may change too, before they are
        // reactivated (D-165).
        let old_role: Option<Ulid> = db::query!(
            tx,
            "SELECT role_id /* deactivated_at: either */ FROM memberships WHERE user_id = {member} FOR UPDATE"
        )
        .scalar()
        .await?;
        let Some(old_role) = old_role else {
            laravel::abort!(404)
        };
        let known: Option<Ulid> = db::query!(tx, "SELECT id FROM roles WHERE id = {role}")
            .scalar()
            .await?;
        if known.is_none() {
            laravel::abort!(404);
        }
        if member == actor {
            invalid!(role => ONESELF);
        }
        if old_role == role {
            return Ok(Notices::default());
        }
        let open_before = confidential::open_to(tx, member).await?;

        let new = role_state(tx, role).await?;
        let name = new.name.clone();
        let event = Event::MemberRoleChanged {
            member,
            old: role_state(tx, old_role).await?,
            new,
        };
        activity::record(tx, company, Some(actor), &event).await?;
        db::query!(
            tx,
            "UPDATE memberships SET role_id = {role} WHERE user_id = {member}"
        )
        .update()
        .await?;

        keeps_an_admin(tx).await?;
        confidential::newly_open(tx, actor, member, &open_before, Cause::Role(&name)).await
    })
    .await?;
    notices.send().await;
    Ok(())
}

/// Whether the error is the database refusing a name another role has.
fn name_clash(error: &laravel::Error) -> bool {
    format!("{error:#}").contains("roles_name_unique")
}

/// A role's name as kept: trimmed, one line, and not too long.
fn tidy_name(typed: &str) -> laravel::Result<String> {
    let name = typed.trim();
    if name.is_empty() {
        invalid!(name => "Give the role a name.");
    }
    if name.chars().count() > NAME_LENGTH || name.chars().any(char::is_control) {
        invalid!(name => "Use up to 60 characters, on one line.");
    }
    Ok(name.to_owned())
}

/// Add a role named `name` that allows `abilities` and `use`. It is on no
/// Folder's list, whatever role the page copied it from (D-165).
///
/// # Errors
///
/// 403 when `actor` is not a company admin; a validation error on `name`
/// when it is not usable or taken, or the company has [`MOST`] roles; or a
/// query's error.
pub async fn create(
    _reentered: &Reentered,
    company: Ulid,
    actor: i64,
    name: &str,
    abilities: Abilities,
) -> laravel::Result<Ulid> {
    let name = tidy_name(name)?;
    let abilities = abilities.with(Ability::Use);
    let id = str::ulid();
    let created = abilities::within_requiring(company, actor, Ability::Admin, async |tx| {
        take_role_lock(tx).await?;
        let count: Option<i64> = db::query!(tx, "SELECT count(*) FROM roles")
            .scalar()
            .await?;
        if count.unwrap_or(0) >= MOST {
            invalid!(name => TOO_MANY);
        }
        let allowed = serde_json::json!(abilities.names()).to_string();
        db::query!(
            tx,
            "INSERT INTO roles (company_id, id, name, abilities)
             VALUES ({company}, {id}, {name}, ARRAY(SELECT jsonb_array_elements_text({allowed}::jsonb)))"
        )
        .insert()
        .await?;
        let event = Event::RoleCreated {
            role: id,
            name: &name,
            abilities: owned(abilities),
        };
        activity::record(tx, company, Some(actor), &event).await
    })
    .await;
    match created {
        Ok(()) => Ok(id),
        Err(error) if name_clash(&error) => invalid!(name => NAME_TAKEN),
        Err(error) => Err(error),
    }
}

/// Rename the company role `role` and set what it allows, `use` always
/// among it. Each of the two that changed is an entry of its own.
///
/// # Errors
///
/// 403 when `actor` is not a company admin; 404 when `role` is not one of the
/// company's roles; 422 for the Admin role, or when the change would leave
/// the company without an admin; a validation error on `name`; or a query's
/// error. Nothing changes on error.
pub async fn change(
    _reentered: &Reentered,
    company: Ulid,
    actor: i64,
    role: Ulid,
    name: &str,
    abilities: Abilities,
) -> laravel::Result<()> {
    let name = tidy_name(name)?;
    let abilities = abilities.with(Ability::Use);
    let changed = abilities::within_requiring(company, actor, Ability::Admin, async |tx| {
        take_role_lock(tx).await?;

        // 404 when the role is not one of the company's.
        let before = role_state(tx, role).await?;
        if preset(tx, role).await?.as_deref() == Some("admin") {
            invalid!(role => ADMIN_FIXED);
        }
        let mut old: Vec<&str> = before.abilities.iter().map(String::as_str).collect();
        old.sort_unstable();
        let mut wanted = abilities.names();
        wanted.sort_unstable();
        let (renamed, allows_other) = (before.name != name, old != wanted);
        if renamed {
            let event = Event::RoleRenamed {
                role,
                old: &before.name,
                new: &name,
            };
            activity::record(tx, company, Some(actor), &event).await?;
        }
        if allows_other {
            let event = Event::RoleAbilitiesChanged {
                role,
                name: &name,
                old: before.abilities.clone(),
                new: owned(abilities),
            };
            activity::record(tx, company, Some(actor), &event).await?;
        }
        if !renamed && !allows_other {
            return Ok(());
        }
        let new = serde_json::json!(abilities.names()).to_string();
        db::query!(
            tx,
            "UPDATE roles
             SET name = {name}, abilities = ARRAY(SELECT jsonb_array_elements_text({new}::jsonb)), updated_at = now()
             WHERE id = {role}"
        )
        .update()
        .await?;

        keeps_an_admin(tx).await
    })
    .await;
    match changed {
        Err(error) if name_clash(&error) => invalid!(name => NAME_TAKEN),
        changed => changed,
    }
}

/// Delete the company role `role`, which nobody has, and take it off every
/// Folder's list. As nobody has it, nobody loses anything.
///
/// # Errors
///
/// 403 when `actor` is not a company admin; 404 when `role` is not one of the
/// company's roles; 422 for a preset, or when someone has it, deactivated
/// people included, or an open invitation is for it; or a query's error.
pub async fn delete(
    _reentered: &Reentered,
    company: Ulid,
    actor: i64,
    role: Ulid,
) -> laravel::Result<()> {
    abilities::within_requiring(company, actor, Ability::Admin, async |tx| {
        take_role_lock(tx).await?;
        let before = role_state(tx, role).await?;
        if preset(tx, role).await?.is_some() {
            invalid!(role => PRESET_KEPT);
        }
        // Nobody can take the role between this and the delete: the lock
        // above holds the row that a membership or an invitation needs.
        let in_use: Option<bool> = db::query!(
            tx,
            "SELECT EXISTS (SELECT 1 FROM memberships WHERE role_id = {role} /* deactivated_at: either */)
                 OR EXISTS (SELECT 1 FROM invitations
                            WHERE role_id = {role} AND accepted_at IS NULL AND cancelled_at IS NULL)"
        )
        .scalar()
        .await?;
        if in_use != Some(false) {
            invalid!(role => IN_USE);
        }
        let approves: Option<bool> = db::query!(
            tx,
            "SELECT EXISTS (SELECT 1 FROM document_type_steps WHERE role_id = {role})
                 OR EXISTS (SELECT 1 FROM approval_steps s
                            JOIN approvals a ON a.company_id = s.company_id AND a.id = s.approval_id
                            WHERE s.role_id = {role} AND a.state = 'open')"
        )
        .scalar()
        .await?;
        if approves != Some(false) {
            invalid!(role => APPROVES);
        }
        let event = Event::RoleDeleted {
            role,
            name: &before.name,
            abilities: before.abilities.clone(),
        };
        activity::record(tx, company, Some(actor), &event).await?;
        db::query!(tx, "DELETE FROM roles WHERE id = {role}")
            .delete()
            .await?;
        Ok(())
    })
    .await
}

/// Which preset `role` is; none for the company's own.
async fn preset(tx: &mut Transaction<'_>, role: Ulid) -> laravel::Result<Option<String>> {
    db::query!(tx, "SELECT preset FROM roles WHERE id = {role}")
        .scalar::<Option<String>>()
        .await
        .map(Option::flatten)
}

fn owned(abilities: Abilities) -> Vec<String> {
    abilities
        .names()
        .iter()
        .map(|&name| name.to_owned())
        .collect()
}

/// Take the company's role lock: concurrent changes in one company wait for
/// each other, so the last-admin check below sees every other change.
pub(crate) async fn take_role_lock(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    db::query!(tx, "SELECT id FROM roles ORDER BY id FOR UPDATE")
        .select()
        .await?;
    Ok(())
}

/// Fail (rolling the change back) if nobody working in the company holds
/// `admin`.
pub(crate) async fn keeps_an_admin(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    let admins: Option<i64> = db::query!(
        tx,
        "SELECT count(*) FROM memberships m
         JOIN roles r ON r.company_id = m.company_id AND r.id = m.role_id
         WHERE m.deactivated_at IS NULL AND 'admin' = ANY (r.abilities)"
    )
    .scalar()
    .await?;
    if admins.unwrap_or(0) == 0 {
        invalid!(role => LAST_ADMIN);
    }
    Ok(())
}

#[derive(db::FromRow)]
struct StoredAbility {
    ability: String,
}

/// A role as it stands, for the log: its name and its abilities in their
/// stored order.
async fn role_state(tx: &mut Transaction<'_>, role: Ulid) -> laravel::Result<RoleState> {
    let name: Option<String> = db::query!(tx, "SELECT name FROM roles WHERE id = {role}")
        .scalar()
        .await?;
    let Some(name) = name else {
        laravel::abort!(404)
    };
    let abilities = db::query!(
        tx,
        "SELECT a.ability
         FROM roles r, unnest(r.abilities) WITH ORDINALITY AS a(ability, n)
         WHERE r.id = {role}
         ORDER BY a.n"
    )
    .select_as::<StoredAbility>()
    .await?
    .into_iter()
    .map(|row| row.ability)
    .collect();
    Ok(RoleState {
        id: role,
        name,
        abilities,
    })
}
