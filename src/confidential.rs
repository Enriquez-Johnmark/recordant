//! Who is told when an admin's change to a person lets them into a
//! Confidential folder (W7.1, D-165): the same people who are told when an
//! admin adds themselves (D-152), so nobody gets a look inside by the back
//! door of a role without its managers knowing.
//!
//! Compare [`open_to`] before and after the change, in its transaction, with
//! [`newly_open`], and [`Notices::send`] once it has committed. An email that
//! cannot be queued is reported and never undoes the change.

use std::collections::{BTreeMap, HashSet};

use laravel::db::{self, Transaction};
use laravel::mail;
use laravel::str::Ulid;

use crate::access::Level;
use crate::mail::{ConfidentialFolderOpened, manila};

/// Someone to tell.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, db::FromRow)]
pub(crate) struct Recipient {
    pub(crate) id: i64,
    pub(crate) name: String,
    pub(crate) email: String,
}

/// Everyone working in the company who manages `folder`, a Folder with its
/// own list, by their own grant or their role's.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn managers(
    tx: &mut Transaction<'_>,
    folder: Ulid,
) -> laravel::Result<Vec<Recipient>> {
    db::query!(
        tx,
        "SELECT u.id, u.name, u.email FROM memberships m JOIN users u ON u.id = m.user_id
         WHERE m.deactivated_at IS NULL
           AND EXISTS (SELECT 1 FROM folder_grants g
                       WHERE g.folder_id = {folder} AND g.level = 'manage'
                         AND (g.user_id = m.user_id OR g.role_id = m.role_id))
         ORDER BY u.id"
    )
    .select_as::<Recipient>()
    .await
}

/// Everyone working in the company who manages any Confidential folder.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn every_manager(tx: &mut Transaction<'_>) -> laravel::Result<Vec<Recipient>> {
    db::query!(
        tx,
        "SELECT u.id, u.name, u.email FROM memberships m JOIN users u ON u.id = m.user_id
         WHERE m.deactivated_at IS NULL
           AND EXISTS (SELECT 1 FROM folders f
                       JOIN folder_grants g ON g.company_id = f.company_id AND g.folder_id = f.id
                       WHERE f.confidential AND g.level = 'manage'
                         AND (g.user_id = m.user_id OR g.role_id = m.role_id))
         ORDER BY u.id"
    )
    .select_as::<Recipient>()
    .await
}

/// Everyone working in the company who is an admin.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn admins(tx: &mut Transaction<'_>) -> laravel::Result<Vec<Recipient>> {
    db::query!(
        tx,
        "SELECT u.id, u.name, u.email FROM memberships m
         JOIN users u ON u.id = m.user_id
         JOIN roles r ON r.company_id = m.company_id AND r.id = m.role_id
         WHERE m.deactivated_at IS NULL AND 'admin' = ANY (r.abilities)
         ORDER BY u.id"
    )
    .select_as::<Recipient>()
    .await
}

/// A list inside a Confidential folder that a person can open.
#[derive(db::FromRow)]
struct OpenList {
    id: Ulid,
    name: String,
    level_rank: i16,
}

async fn lists_open_to(tx: &mut Transaction<'_>, person: i64) -> laravel::Result<Vec<OpenList>> {
    db::query!(
        tx,
        "SELECT f.id, f.name, a.level_rank
         FROM folder_access({person}) a
         JOIN folders f ON f.id = a.folder_id
         WHERE f.confidential AND f.acl_folder_id = f.id
         ORDER BY lower(f.name), f.id"
    )
    .select_as::<OpenList>()
    .await
}

/// The Confidential folders `person` can open now, each with its own list.
///
/// # Errors
///
/// Returns the database's error.
pub async fn open_to(tx: &mut Transaction<'_>, person: i64) -> laravel::Result<HashSet<Ulid>> {
    Ok(lists_open_to(tx, person)
        .await?
        .into_iter()
        .map(|list| list.id)
        .collect())
}

/// What an admin did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cause<'a> {
    /// Gave the person this role.
    Role(&'a str),
    /// Reactivated them.
    Reactivated,
    /// Invited them, and they joined as this role.
    Joined(&'a str),
}

/// The emails a change calls for. Nothing is sent until [`Notices::send`].
#[derive(Debug, Default)]
#[must_use = "the people who manage the Folder are told only when these are sent"]
pub struct Notices {
    emails: Vec<(String, ConfidentialFolderOpened)>,
}

/// Who must be told that `person` can open a Confidential folder which is
/// not in `before`, because `admin` did `cause`.
///
/// A Folder's managers are told, less the admin and the person. One that
/// nobody else manages is told to the company's admins by the name of the
/// Confidential folder at its top, the only one they may know (D-152).
///
/// # Errors
///
/// Returns the database's error.
pub async fn newly_open(
    tx: &mut Transaction<'_>,
    admin: i64,
    person: i64,
    before: &HashSet<Ulid>,
    cause: Cause<'_>,
) -> laravel::Result<Notices> {
    let mut told: BTreeMap<Recipient, Vec<String>> = BTreeMap::new();
    for list in lists_open_to(tx, person).await? {
        if before.contains(&list.id) {
            continue;
        }
        let level = Level::from_rank(list.level_rank)?.label();
        let mut recipients = managers(tx, list.id).await?;
        recipients.retain(|recipient| recipient.id != person);
        let folder = if recipients.is_empty() {
            recipients = admins(tx).await?;
            recipients.retain(|recipient| recipient.id != person);
            top_of(tx, list.id).await?
        } else {
            list.name
        };
        let line = format!("{folder} ({level})");
        for recipient in recipients {
            let lines = told.entry(recipient).or_default();
            if !lines.contains(&line) {
                lines.push(line.clone());
            }
        }
    }
    told.retain(|recipient, _| recipient.id != admin);
    if told.is_empty() {
        return Ok(Notices::default());
    }

    let name = async |tx: &mut Transaction<'_>, id: i64| {
        db::query!(tx, "SELECT name FROM users WHERE id = {id}")
            .scalar::<String>()
            .await
            .map(Option::unwrap_or_default)
    };
    let admin = name(tx, admin).await?;
    let person = name(tx, person).await?;
    let company: String = db::query!(tx, "SELECT name FROM companies")
        .scalar()
        .await?
        .unwrap_or_default();
    let what = match cause {
        Cause::Role(role) => format!("{admin} changed the role of {person} to {role}"),
        Cause::Reactivated => format!("{admin} reactivated {person}"),
        Cause::Joined(role) => format!("{person} joined as {role}, invited by {admin}"),
    };
    let at = manila(laravel::now().timestamp().as_second());
    let folders_url = format!("{}/folders", laravel::config().app.url);
    Ok(Notices {
        emails: told
            .into_iter()
            .map(|(recipient, folders)| {
                let email = ConfidentialFolderOpened {
                    name: recipient.name,
                    person: person.clone(),
                    company: company.clone(),
                    what: what.clone(),
                    folders,
                    at: at.clone(),
                    folders_url: folders_url.clone(),
                };
                (recipient.email, email)
            })
            .collect(),
    })
}

/// The name of the Confidential folder at the top of the one `folder` is in.
async fn top_of(tx: &mut Transaction<'_>, folder: Ulid) -> laravel::Result<String> {
    let name: Option<String> = db::query!(
        tx,
        "WITH RECURSIVE up AS (
             SELECT f.id, f.parent_id, f.name, 0 AS step FROM folders f WHERE f.id = {folder}
             UNION ALL
             SELECT f.id, f.parent_id, f.name, up.step + 1
             FROM up JOIN folders f ON f.id = up.parent_id WHERE f.confidential
         )
         SELECT name FROM up ORDER BY step DESC LIMIT 1"
    )
    .scalar()
    .await?;
    Ok(name.unwrap_or_default())
}

impl Notices {
    /// Queue the emails, after the change has committed.
    pub async fn send(self) {
        for (address, email) in self.emails {
            let to = email.name.clone();
            if let Err(error) = mail::to((address.as_str(), to.as_str())).queue(email).await {
                laravel::report(error);
            }
        }
    }
}
