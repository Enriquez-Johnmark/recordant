//! Changes to Folders and who may open them (W2.7, D-151, ADR 0006).
//!
//! - A top-level Folder is created by a company admin only; a subfolder, a
//!   rename, or deleting an empty Folder needs Manage there (on the parent
//!   for a new subfolder).
//! - Changes to who may open a Folder need Manage on everything involved
//!   and a password re-entry (the [`Reentered`] proof): adding, changing or
//!   removing a grant, marking a Folder Restricted or not, and moving a
//!   Folder. A Folder that gets a list of its own starts from a copy of the
//!   grants it had; one that loses its list loses its grants and follows the
//!   Folder above it.
//! - Moving a Document needs Manage where it is and Contribute where it
//!   goes, and changes who sees it at once.
//! - Every change writes its Activity log entries, old and new values, in
//!   the same transaction.
//!
//! The checks run through [`access::within`], so a Folder the person cannot
//! open is a 404 and a level they lack is a 403, logged.

use laravel::db::{self, Transaction};
use laravel::str::{self, Ulid};
use laravel::validation::invalid;

use crate::abilities::{Abilities, Ability};
use crate::access::{self, Gate, Level};
use crate::activity::{self, Event, Grantee};
use crate::reentry::Reentered;

/// What a name already used beside it is told.
pub const NAME_TAKEN: &str = "There is already a Folder of that name here.";

/// What a move into itself is told.
pub const INSIDE_ITSELF: &str = "A Folder cannot go inside itself or a Folder within it.";

/// What a Folder that still holds something is told.
pub const NOT_EMPTY: &str = "Only an empty Folder can be deleted. Move what is in it first.";

/// What a Folder the person cannot put a Document in is told.
pub const CANNOT_FILE_THERE: &str = "Choose a Folder you can file into.";

/// What a grant on a Folder that follows the one above it is told.
pub const FOLLOWS_ABOVE: &str =
    "This Folder follows the Folder above it. Change access there, or mark this one Restricted.";

/// What an unknown role or person is told.
pub const UNKNOWN_GRANTEE: &str = "Choose a role or a person from the list.";

/// Who a grant is for, as a form names them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GranteeId {
    Role(Ulid),
    Person(i64),
}

impl GranteeId {
    /// From a form's `role:<id>` or `person:<id>`.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let (kind, id) = text.split_once(':')?;
        match kind {
            "role" => id.parse().ok().map(Self::Role),
            "person" => id.parse().ok().map(Self::Person),
            _ => None,
        }
    }
}

/// A Folder's place and list, read for a change.
#[derive(db::FromRow)]
struct Place {
    name: String,
    parent_id: Option<Ulid>,
    restricted: bool,
    acl_folder_id: Ulid,
}

async fn place(tx: &mut Transaction<'_>, folder: Ulid) -> laravel::Result<Place> {
    let place = db::query!(
        tx,
        "SELECT name, parent_id, restricted, acl_folder_id FROM folders WHERE id = {folder} FOR UPDATE"
    )
    .select_as::<Place>()
    .await?
    .into_iter()
    .next();
    match place {
        Some(place) => Ok(place),
        None => laravel::abort!(404),
    }
}

/// Whether the error is the database refusing a name already used beside it.
fn name_clash(error: &laravel::Error) -> bool {
    format!("{error:#}").contains("folders_one_name_per_parent")
}

/// Create a Folder named `name` inside `parent`, or at the top for a company
/// admin.
///
/// # Errors
///
/// 403 without `admin` for a top-level Folder, or without Manage on
/// `parent`; 404 when the person cannot open `parent`; a validation error on
/// `name` when it is taken there; or the database's error.
pub async fn create(
    company: Ulid,
    actor: i64,
    abilities: Abilities,
    parent: Option<Ulid>,
    name: &str,
) -> laravel::Result<Ulid> {
    if parent.is_none() {
        abilities.require(Ability::Admin, actor, company).await?;
    }
    let id = str::ulid();
    let created = access::within(company, actor, async |tx, gate| {
        if let Some(parent) = parent {
            gate.folder(tx, parent, Level::Manage).await?;
        }
        db::query!(
            tx,
            "INSERT INTO folders (company_id, id, parent_id, name, created_by)
             VALUES ({company}, {id}, {parent}, {name}, {actor})"
        )
        .insert()
        .await?;
        let event = Event::FolderCreated {
            folder: id,
            parent,
            name,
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

/// Rename `folder`.
///
/// # Errors
///
/// 404 or 403 from the check (Manage); a validation error on `name` when it
/// is taken beside it; or the database's error.
pub async fn rename(company: Ulid, actor: i64, folder: Ulid, name: &str) -> laravel::Result<()> {
    let renamed = access::within(company, actor, async |tx, gate| {
        gate.folder(tx, folder, Level::Manage).await?;
        let old = place(tx, folder).await?.name;
        if old == name {
            return Ok(());
        }
        db::query!(
            tx,
            "UPDATE folders SET name = {name}, updated_at = now() WHERE id = {folder}"
        )
        .update()
        .await?;
        let event = Event::FolderRenamed {
            folder,
            old: &old,
            new: name,
        };
        activity::record(tx, company, Some(actor), &event).await
    })
    .await;
    match renamed {
        Err(error) if name_clash(&error) => invalid!(name => NAME_TAKEN),
        other => other,
    }
}

/// Delete `folder`, which must hold no Documents and no Folders.
///
/// # Errors
///
/// 404 or 403 from the check (Manage); a validation error on `folder` when
/// it is not empty; or the database's error.
pub async fn delete(company: Ulid, actor: i64, folder: Ulid) -> laravel::Result<()> {
    access::within(company, actor, async |tx, gate| {
        gate.folder(tx, folder, Level::Manage).await?;
        let name = place(tx, folder).await?.name;
        let held: Option<bool> = db::query!(
            tx,
            "SELECT EXISTS (SELECT 1 FROM folders WHERE parent_id = {folder})
                 OR EXISTS (SELECT 1 FROM documents WHERE folder_id = {folder})"
        )
        .scalar()
        .await?;
        if held.unwrap_or(true) {
            invalid!(folder => NOT_EMPTY);
        }
        let event = Event::FolderDeleted {
            folder,
            name: &name,
        };
        activity::record(tx, company, Some(actor), &event).await?;
        db::query!(tx, "DELETE FROM folders WHERE id = {folder}")
            .delete()
            .await?;
        Ok(())
    })
    .await
}

/// One grant on a Folder's list, as read for a copy or a removal.
#[derive(Clone, db::FromRow)]
struct Granted {
    id: Ulid,
    role_id: Option<Ulid>,
    user_id: Option<i64>,
    role_name: Option<String>,
    level: String,
}

impl Granted {
    fn grantee(&self) -> laravel::Result<Grantee<'_>> {
        match (self.role_id, &self.role_name, self.user_id) {
            (Some(id), Some(name), _) => Ok(Grantee::Role { id, name }),
            (None, _, Some(user_id)) => Ok(Grantee::Person { user_id }),
            _ => Err(laravel::Error::msg(
                "a grant names neither a role nor a person",
            )),
        }
    }

    fn level(&self) -> laravel::Result<Level> {
        Level::from_name(&self.level)
            .ok_or_else(|| laravel::Error::msg(format!("unknown level {:?}", self.level)))
    }
}

/// The grants on the list of `list` (a Folder that is its own list).
async fn grants_on(tx: &mut Transaction<'_>, list: Ulid) -> laravel::Result<Vec<Granted>> {
    db::query!(
        tx,
        "SELECT g.id, g.role_id, g.user_id, r.name AS role_name, g.level
         FROM folder_grants g
         LEFT JOIN roles r ON r.company_id = g.company_id AND r.id = g.role_id
         WHERE g.folder_id = {list}
         ORDER BY g.id"
    )
    .select_as::<Granted>()
    .await
}

/// Give `folder` a list of its own: a copy of `inherited`, each logged.
async fn copy_grants(
    tx: &mut Transaction<'_>,
    company: Ulid,
    actor: i64,
    folder: Ulid,
    inherited: &[Granted],
) -> laravel::Result<()> {
    for grant in inherited {
        let id = str::ulid();
        db::query!(
            tx,
            "INSERT INTO folder_grants (company_id, id, folder_id, role_id, user_id, level, created_by)
             VALUES ({company}, {id}, {folder}, {grant.role_id}, {grant.user_id}, {grant.level}, {actor})"
        )
        .insert()
        .await?;
        let event = Event::FolderGrantChanged {
            folder,
            grantee: grant.grantee()?,
            old: None,
            new: Some(grant.level()?),
        };
        activity::record(tx, company, Some(actor), &event).await?;
    }
    Ok(())
}

/// Remove `folder`'s own grants, each logged.
async fn drop_grants(
    tx: &mut Transaction<'_>,
    company: Ulid,
    actor: i64,
    folder: Ulid,
) -> laravel::Result<()> {
    for grant in grants_on(tx, folder).await? {
        let event = Event::FolderGrantChanged {
            folder,
            grantee: grant.grantee()?,
            old: Some(grant.level()?),
            new: None,
        };
        activity::record(tx, company, Some(actor), &event).await?;
        db::query!(tx, "DELETE FROM folder_grants WHERE id = {grant.id}")
            .delete()
            .await?;
    }
    Ok(())
}

/// Move `folder` inside `parent`, or to the top for a company admin.
///
/// # Errors
///
/// 403 without `admin` for the top, or without Manage on the Folder, where
/// it is or where it goes; 404 when the person cannot open one of them; a
/// validation error on `parent` for a move into itself; or the database's
/// error.
pub async fn move_folder(
    _reentered: &Reentered,
    company: Ulid,
    actor: i64,
    abilities: Abilities,
    folder: Ulid,
    parent: Option<Ulid>,
) -> laravel::Result<()> {
    if parent.is_none() {
        abilities.require(Ability::Admin, actor, company).await?;
    }
    let moved = access::within(company, actor, async |tx, gate| {
        gate.folder(tx, folder, Level::Manage).await?;
        let before = place(tx, folder).await?;
        if before.parent_id == parent {
            return Ok(());
        }
        for involved in [before.parent_id, parent].into_iter().flatten() {
            gate.folder(tx, involved, Level::Manage).await?;
        }
        let had_own = before.acl_folder_id == folder;
        let gets_own = parent.is_none() || before.restricted;
        let inherited = if !had_own && gets_own {
            grants_on(tx, before.acl_folder_id).await?
        } else {
            Vec::new()
        };
        if had_own && !gets_own {
            drop_grants(tx, company, actor, folder).await?;
        }
        db::query!(
            tx,
            "UPDATE folders SET parent_id = {parent}, updated_at = now() WHERE id = {folder}"
        )
        .update()
        .await?;
        let event = Event::FolderMoved {
            folder,
            old_parent: before.parent_id,
            new_parent: parent,
        };
        activity::record(tx, company, Some(actor), &event).await?;
        copy_grants(tx, company, actor, folder, &inherited).await
    })
    .await;
    match moved {
        Err(error) if format!("{error:#}").contains("a Folder cannot go inside itself") => {
            invalid!(parent => INSIDE_ITSELF)
        }
        Err(error) if name_clash(&error) => invalid!(parent => NAME_TAKEN),
        other => other,
    }
}

/// Mark `folder` Restricted, or no longer. Marked, it starts from a copy of
/// the grants it followed; unmarked, it loses its own and follows the Folder
/// above it, which needs Manage there too.
///
/// # Errors
///
/// 404 or 403 from the checks (Manage); or the database's error.
pub async fn set_restricted(
    _reentered: &Reentered,
    company: Ulid,
    actor: i64,
    folder: Ulid,
    restricted: bool,
) -> laravel::Result<()> {
    access::within(company, actor, async |tx, gate| {
        gate.folder(tx, folder, Level::Manage).await?;
        let before = place(tx, folder).await?;
        if before.restricted == restricted {
            return Ok(());
        }
        // A top-level Folder keeps its own list either way.
        let Some(parent) = before.parent_id else {
            return mark(tx, company, actor, folder, restricted).await;
        };
        if restricted {
            let inherited = grants_on(tx, before.acl_folder_id).await?;
            mark(tx, company, actor, folder, true).await?;
            copy_grants(tx, company, actor, folder, &inherited).await
        } else {
            gate.folder(tx, parent, Level::Manage).await?;
            drop_grants(tx, company, actor, folder).await?;
            mark(tx, company, actor, folder, false).await
        }
    })
    .await
}

async fn mark(
    tx: &mut Transaction<'_>,
    company: Ulid,
    actor: i64,
    folder: Ulid,
    restricted: bool,
) -> laravel::Result<()> {
    db::query!(
        tx,
        "UPDATE folders SET restricted = {restricted}, updated_at = now() WHERE id = {folder}"
    )
    .update()
    .await?;
    let event = Event::FolderRestricted { folder, restricted };
    activity::record(tx, company, Some(actor), &event).await
}

/// Give `grantee` `level` on `folder`, or change the level they have there.
///
/// # Errors
///
/// 404 or 403 from the check (Manage); a validation error on `grantee` when
/// the Folder follows the one above it, or the role or person is not the
/// company's; or the database's error.
pub async fn set_grant(
    _reentered: &Reentered,
    company: Ulid,
    actor: i64,
    folder: Ulid,
    grantee: GranteeId,
    level: Level,
) -> laravel::Result<()> {
    access::within(company, actor, async |tx, gate| {
        gate.folder(tx, folder, Level::Manage).await?;
        if place(tx, folder).await?.acl_folder_id != folder {
            invalid!(grantee => FOLLOWS_ABOVE);
        }
        let (role, person) = match grantee {
            GranteeId::Role(role) => (Some(role), None),
            GranteeId::Person(user) => (None, Some(user)),
        };
        let role_name: Option<String> = match role {
            Some(role) => {
                let name: Option<String> =
                    db::query!(tx, "SELECT name FROM roles WHERE id = {role}")
                        .scalar()
                        .await?;
                if name.is_none() {
                    invalid!(grantee => UNKNOWN_GRANTEE);
                }
                name
            }
            None => {
                let member: Option<i64> =
                    db::query!(tx, "SELECT user_id FROM memberships WHERE user_id = {person}")
                        .scalar()
                        .await?;
                if member.is_none() {
                    invalid!(grantee => UNKNOWN_GRANTEE);
                }
                None
            }
        };
        let existing = db::query!(
            tx,
            "SELECT g.id, g.role_id, g.user_id, NULL::text AS role_name, g.level
             FROM folder_grants g
             WHERE g.folder_id = {folder}
               AND (g.role_id = {role} OR g.user_id = {person})
             FOR UPDATE"
        )
        .select_as::<Granted>()
        .await?
        .into_iter()
        .next();
        let old = existing.as_ref().map(Granted::level).transpose()?;
        if old == Some(level) {
            return Ok(());
        }
        let level_name = level.name();
        match &existing {
            Some(grant) => {
                db::query!(
                    tx,
                    "UPDATE folder_grants SET level = {level_name}, updated_at = now() WHERE id = {grant.id}"
                )
                .update()
                .await?;
            }
            None => {
                let id = str::ulid();
                db::query!(
                    tx,
                    "INSERT INTO folder_grants (company_id, id, folder_id, role_id, user_id, level, created_by)
                     VALUES ({company}, {id}, {folder}, {role}, {person}, {level_name}, {actor})"
                )
                .insert()
                .await?;
            }
        }
        let grantee = match (role, &role_name, person) {
            (Some(id), Some(name), _) => Grantee::Role { id, name },
            (_, _, Some(user_id)) => Grantee::Person { user_id },
            _ => return Err(laravel::Error::msg("a grant names neither a role nor a person")),
        };
        let event = Event::FolderGrantChanged {
            folder,
            grantee,
            old,
            new: Some(level),
        };
        activity::record(tx, company, Some(actor), &event).await
    })
    .await
}

/// Remove the grant `grant` from `folder`.
///
/// # Errors
///
/// 404 or 403 from the check (Manage); 404 when the grant is not on that
/// Folder; or the database's error.
pub async fn remove_grant(
    _reentered: &Reentered,
    company: Ulid,
    actor: i64,
    folder: Ulid,
    grant: Ulid,
) -> laravel::Result<()> {
    access::within(company, actor, async |tx, gate| {
        gate.folder(tx, folder, Level::Manage).await?;
        let found = db::query!(
            tx,
            "SELECT g.id, g.role_id, g.user_id, r.name AS role_name, g.level
             FROM folder_grants g
             LEFT JOIN roles r ON r.company_id = g.company_id AND r.id = g.role_id
             WHERE g.id = {grant} AND g.folder_id = {folder}
             FOR UPDATE OF g"
        )
        .select_as::<Granted>()
        .await?
        .into_iter()
        .next();
        let Some(found) = found else {
            laravel::abort!(404)
        };
        let event = Event::FolderGrantChanged {
            folder,
            grantee: found.grantee()?,
            old: Some(found.level()?),
            new: None,
        };
        activity::record(tx, company, Some(actor), &event).await?;
        db::query!(tx, "DELETE FROM folder_grants WHERE id = {grant}")
            .delete()
            .await?;
        Ok(())
    })
    .await
}

/// Move the filed Document `document` to `to`.
///
/// # Errors
///
/// 404 when the person cannot open the Document, 403 without Manage on its
/// Folder; a validation error on `folder` when they cannot file into `to`;
/// or the database's error.
pub async fn move_document(
    company: Ulid,
    actor: i64,
    document: Ulid,
    to: Ulid,
) -> laravel::Result<()> {
    access::within(company, actor, async |tx, gate| {
        let from = gate.document(tx, document, Level::Manage).await?;
        if !can_file(tx, gate, to).await? {
            invalid!(folder => CANNOT_FILE_THERE);
        }
        if from == to {
            return Ok(());
        }
        db::query!(
            tx,
            "UPDATE documents SET folder_id = {to}, updated_at = now() WHERE id = {document}"
        )
        .update()
        .await?;
        let event = Event::DocumentMoved { document, from, to };
        activity::record(tx, company, Some(actor), &event).await
    })
    .await
}

/// Whether the person may put a Document in `folder` (Contribute).
async fn can_file(tx: &mut Transaction<'_>, gate: &Gate, folder: Ulid) -> laravel::Result<bool> {
    Ok(gate
        .level(tx, folder)
        .await?
        .is_some_and(|level| level >= Level::Contribute))
}
