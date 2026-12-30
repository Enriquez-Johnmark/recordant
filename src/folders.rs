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
//! - A Folder with its own list can be marked Confidential (W2.8, D-152),
//!   with Manage and a re-entry, once someone besides the admins manages
//!   it; it keeps its own list while marked. Admins hold only what a grant
//!   gives there, and an admin may add themselves ([`add_admin`]), which is
//!   logged and emailed to those who manage it.
//! - Every change writes its Activity log entries, old and new values, in
//!   the same transaction.
//!
//! The checks run through [`access::within`], so a Folder the person cannot
//! open is a 404 and a level they lack is a 403, logged.

use laravel::db::{self, Transaction};
use laravel::str::{self, Ulid};
use laravel::validation::invalid;

use laravel::mail;

use crate::abilities::{Abilities, Ability};
use crate::access::{self, Gate, Level};
use crate::activity::{self, Event, Grantee};
use crate::confidential::{self, Recipient};
use crate::mail::{ConfidentialFolderJoined, manila};
use crate::reentry::Reentered;
use crate::{holds, tenancy};

/// What a name already used beside it is told.
pub const NAME_TAKEN: &str = "There is already a Folder of that name here.";

/// What a move into itself is told.
pub const INSIDE_ITSELF: &str = "A Folder cannot go inside itself or a Folder within it.";

/// What a Folder that still holds something is told.
pub const NOT_EMPTY: &str =
    "Only an empty Folder can be deleted. Move what is in it first; what is in Trash counts too.";

/// What a Folder the person cannot put a Document in is told.
pub const CANNOT_FILE_THERE: &str = "Choose a Folder you can file into.";

/// What a grant on a Folder that follows the one above it is told.
pub const FOLLOWS_ABOVE: &str =
    "This Folder follows the Folder above it. Change access there, or mark this one Restricted.";

/// What an unknown role or person is told.
pub const UNKNOWN_GRANTEE: &str = "Choose a role or a person from the list.";

/// What a Folder that follows the one above it is told when marked
/// Confidential.
pub const CONFIDENTIAL_NEEDS_OWN_LIST: &str =
    "Only a top-level or Restricted folder can be Confidential. Mark this one Restricted first.";

/// What marking Confidential with nobody but the admins to manage it is
/// told.
pub const CONFIDENTIAL_NEEDS_A_MANAGER: &str = "Give Manage to a person, or to a role that isn't an admin role, before marking this folder Confidential.";

/// What lifting Restricted from a Confidential folder is told.
pub const CONFIDENTIAL_STAYS_RESTRICTED: &str =
    "A Confidential folder keeps its own list. Turn off Confidential first.";

/// What moving a Confidential folder where it would lose its list is told.
pub const CONFIDENTIAL_KEEPS_ITS_LIST: &str =
    "A Confidential folder keeps its own list. Mark it Restricted first, or turn off Confidential.";

/// What an admin who already holds the level they ask for is told.
pub const ALREADY_HELD: &str = "You already have this level or higher here.";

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
    marked_confidential: bool,
    confidential: bool,
}

async fn place(tx: &mut Transaction<'_>, folder: Ulid) -> laravel::Result<Place> {
    let place = db::query!(
        tx,
        "SELECT name, parent_id, restricted, acl_folder_id, marked_confidential, confidential
         FROM folders WHERE id = {folder} FOR UPDATE"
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

/// Whether `folder` has a list of its own, and whether it is Confidential,
/// both held until the transaction ends.
///
/// # Errors
///
/// 404 when there is no such Folder, or the database's error.
pub(crate) async fn held_for_list(
    tx: &mut Transaction<'_>,
    folder: Ulid,
) -> laravel::Result<(bool, bool)> {
    let place = place(tx, folder).await?;
    Ok((place.acl_folder_id == folder, place.confidential))
}

/// Wait for this company's other changes to where Folders sit: a new
/// subfolder, a move, and the Restricted and Confidential marks. Each reads
/// the Folder above it, so two at once could leave one on the wrong list
/// (D-176). The database takes the same turn; taken here first, before any
/// Folder's row, so that two changes never wait for each other.
pub(crate) async fn take_turns(tx: &mut Transaction<'_>, company: Ulid) -> laravel::Result<()> {
    db::query!(
        tx,
        "SELECT pg_advisory_xact_lock(hashtextextended('recordant.folders:' || {company}::text, 0))"
    )
    .select()
    .await?;
    Ok(())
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
    let created = access::within(company, actor, async |tx, gate| {
        if let Some(parent) = parent {
            take_turns(tx, company).await?;
            access::keep_folder(tx, parent).await?;
            gate.folder(tx, parent, Level::Manage).await?;
        }
        insert(tx, company, actor, parent, name).await
    })
    .await;
    match created {
        Ok(id) => Ok(id),
        Err(error) if name_clash(&error) => invalid!(name => NAME_TAKEN),
        Err(error) => Err(error),
    }
}

/// Add a Folder named `name` inside `parent`, or at the top. Whoever calls
/// this has taken their turn and looked at the person's level.
///
/// # Errors
///
/// Returns the database's error, also for a name that is taken there.
pub(crate) async fn insert(
    tx: &mut Transaction<'_>,
    company: Ulid,
    actor: i64,
    parent: Option<Ulid>,
    name: &str,
) -> laravel::Result<Ulid> {
    let id = str::ulid();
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
    activity::record(tx, company, Some(actor), &event).await?;
    Ok(id)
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
        let Place {
            name, confidential, ..
        } = place(tx, folder).await?;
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
        if holds::keeps_folder(tx, folder).await? {
            invalid!(folder => holds::ASK_AN_ADMIN);
        }
        let event = Event::FolderDeleted {
            folder,
            name: &name,
            confidential,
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
        take_turns(tx, company).await?;
        gate.folder(tx, folder, Level::Manage).await?;
        let before = place(tx, folder).await?;
        if before.parent_id == parent {
            return Ok(());
        }
        for involved in [before.parent_id, parent].into_iter().flatten() {
            access::keep_folder(tx, involved).await?;
            gate.folder(tx, involved, Level::Manage).await?;
        }
        let had_own = before.acl_folder_id == folder;
        let gets_own = parent.is_none() || before.restricted;
        let inherited = if !had_own && gets_own {
            grants_on(tx, before.acl_folder_id).await?
        } else {
            Vec::new()
        };
        if before.marked_confidential && !gets_own {
            invalid!(parent => CONFIDENTIAL_KEEPS_ITS_LIST);
        }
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
        take_turns(tx, company).await?;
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
            if before.marked_confidential {
                invalid!(restricted => CONFIDENTIAL_STAYS_RESTRICTED);
            }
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

/// Mark `folder` Confidential, or no longer (W2.8, D-152). Only a Folder
/// with its own list can be marked, and only once a person, or a role
/// without `admin`, holds Manage on it; the database refuses both too.
///
/// Gives its name: whoever marked it may not be able to open it any more.
///
/// # Errors
///
/// 404 or 403 from the check (Manage; an admin without a grant cannot open
/// a Confidential folder at all); a validation error on `confidential`; or
/// the database's error.
pub async fn set_confidential(
    _reentered: &Reentered,
    company: Ulid,
    actor: i64,
    folder: Ulid,
    confidential: bool,
) -> laravel::Result<String> {
    access::within(company, actor, async |tx, gate| {
        take_turns(tx, company).await?;
        gate.folder(tx, folder, Level::Manage).await?;
        let before = place(tx, folder).await?;
        if before.marked_confidential == confidential {
            return Ok(before.name);
        }
        if confidential {
            if before.acl_folder_id != folder {
                invalid!(confidential => CONFIDENTIAL_NEEDS_OWN_LIST);
            }
            let managed: Option<bool> = db::query!(
                tx,
                "SELECT EXISTS (
                     SELECT 1 FROM folder_grants g
                     LEFT JOIN roles r ON r.company_id = g.company_id AND r.id = g.role_id
                     WHERE g.folder_id = {folder} AND g.level = 'manage'
                       AND (EXISTS (SELECT 1 FROM memberships m
                                    WHERE m.user_id = g.user_id AND m.deactivated_at IS NULL)
                            OR NOT ('admin' = ANY (r.abilities))))"
            )
            .scalar()
            .await?;
            if managed != Some(true) {
                invalid!(confidential => CONFIDENTIAL_NEEDS_A_MANAGER);
            }
        }
        db::query!(
            tx,
            "UPDATE folders SET marked_confidential = {confidential}, updated_at = now() WHERE id = {folder}"
        )
        .update()
        .await?;
        let event = Event::FolderConfidential {
            folder,
            confidential,
        };
        activity::record(tx, company, Some(actor), &event).await?;
        Ok(before.name)
    })
    .await
}

/// A Confidential folder as a company admin without a grant sees it
/// (D-152): its name and who may open it, never what is inside.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, db::FromRow)]
pub struct Closed {
    pub id: Ulid,
    pub name: String,
}

/// The Confidential folders `user`, a company admin, cannot open but may
/// see and add themselves to: each with its own list, at the top or inside
/// a Folder they can open, so a closed Folder's subfolders stay unnamed.
///
/// # Errors
///
/// Returns the database's error.
pub async fn closed(tx: &mut Transaction<'_>, user: i64) -> laravel::Result<Vec<Closed>> {
    db::query!(
        tx,
        "SELECT f.id, f.name FROM folders f
         LEFT JOIN folder_access({user}) mine ON mine.folder_id = f.id
         LEFT JOIN folder_access({user}) above ON above.folder_id = f.parent_id
         WHERE f.confidential AND f.acl_folder_id = f.id AND mine.folder_id IS NULL
           AND (f.parent_id IS NULL OR above.folder_id IS NOT NULL)
         ORDER BY lower(f.name), f.id"
    )
    .select_as::<Closed>()
    .await
}

/// What [`add_admin`] tells, once its change is saved.
struct Notice {
    recipients: Vec<Recipient>,
    admin: String,
    company: String,
    folder: String,
}

/// A company admin gives themselves `level` on the Confidential folder
/// `folder` (W2.8, D-152): one they cannot open, or hold less on, with its
/// own list and in sight (see [`closed`]). Their own grant is added or
/// raised, the Activity log records it, and once saved, everyone who
/// manages the Folder, or else the company's other admins, gets an email.
///
/// # Errors
///
/// 403 without `admin`; 404 for a Folder that is not such a Confidential
/// folder; a validation error on `level` when they hold it already; or the
/// database's error. A failure to queue an email is reported, not returned:
/// the grant and its entry stand.
pub async fn add_admin(
    _reentered: &Reentered,
    company: Ulid,
    actor: i64,
    abilities: Abilities,
    folder: Ulid,
    level: Level,
) -> laravel::Result<()> {
    abilities.require(Ability::Admin, actor, company).await?;
    let notice = tenancy::within(company, async |tx| {
        let open: Option<bool> = db::query!(
            tx,
            "SELECT f.confidential AND f.acl_folder_id = f.id
                    AND (f.parent_id IS NULL OR above.folder_id IS NOT NULL OR mine.folder_id IS NOT NULL)
             FROM folders f
             LEFT JOIN folder_access({actor}) mine ON mine.folder_id = f.id
             LEFT JOIN folder_access({actor}) above ON above.folder_id = f.parent_id
             WHERE f.id = {folder}
             FOR UPDATE OF f"
        )
        .scalar()
        .await?;
        if open != Some(true) {
            laravel::abort!(404)
        }
        if access::level(tx, actor, folder)
            .await?
            .is_some_and(|held| held >= level)
        {
            invalid!(level => ALREADY_HELD);
        }
        let existing = db::query!(
            tx,
            "SELECT g.id, g.role_id, g.user_id, NULL::text AS role_name, g.level
             FROM folder_grants g
             WHERE g.folder_id = {folder} AND g.user_id = {actor}
             FOR UPDATE"
        )
        .select_as::<Granted>()
        .await?
        .into_iter()
        .next();
        let old = existing.as_ref().map(Granted::level).transpose()?;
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
                    "INSERT INTO folder_grants (company_id, id, folder_id, user_id, level, created_by)
                     VALUES ({company}, {id}, {folder}, {actor}, {level_name}, {actor})"
                )
                .insert()
                .await?;
            }
        }
        let event = Event::FolderAdminAddedThemselves { folder, level, old };
        activity::record(tx, company, Some(actor), &event).await?;

        let mut recipients = confidential::managers(tx, folder).await?;
        recipients.retain(|recipient| recipient.id != actor);
        if recipients.is_empty() {
            recipients = confidential::admins(tx).await?;
            recipients.retain(|recipient| recipient.id != actor);
        }
        // The names the email gives. The guard's row-level security shows
        // only this company's rows, and the Folder is locked above.
        let admin: String = db::query!(tx, "SELECT name FROM users WHERE id = {actor}")
            .scalar()
            .await?
            .unwrap_or_default();
        let company: String = db::query!(tx, "SELECT name FROM companies WHERE id = {company}")
            .scalar()
            .await?
            .unwrap_or_default();
        let folder: String = db::query!(tx, "SELECT name FROM folders WHERE id = {folder}")
            .scalar()
            .await?
            .unwrap_or_default();
        Ok(Notice {
            recipients,
            admin,
            company,
            folder,
        })
    })
    .await?;

    let at = manila(laravel::now().timestamp().as_second());
    let folder_url = format!(
        "{}/folders?folder={folder}&tab=access",
        laravel::config().app.url
    );
    for recipient in notice.recipients {
        let email = ConfidentialFolderJoined {
            name: recipient.name.clone(),
            admin: notice.admin.clone(),
            company: notice.company.clone(),
            folder: notice.folder.clone(),
            level: level.label().to_owned(),
            at: at.clone(),
            folder_url: folder_url.clone(),
        };
        if let Err(error) = mail::to((recipient.email.as_str(), recipient.name.as_str()))
            .queue(email)
            .await
        {
            laravel::report(error);
        }
    }
    Ok(())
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
                    db::query!(tx, "SELECT name FROM roles WHERE id = {role} FOR KEY SHARE")
                        .scalar()
                        .await?;
                if name.is_none() {
                    invalid!(grantee => UNKNOWN_GRANTEE);
                }
                name
            }
            None => {
                let member: Option<i64> =
                    db::query!(tx, "SELECT user_id FROM memberships WHERE user_id = {person} AND deactivated_at IS NULL")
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
        access::keep_folder(tx, to).await?;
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
