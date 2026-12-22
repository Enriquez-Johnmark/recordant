//! Sensitivity labels (W2.6, D-157, D-098): how sensitive a Document is, and
//! the Folder a label suggests when filing. A label is a mark for people to
//! read. It never grants or removes access: Folders alone do (D-151), so
//! nothing in `src/access.rs` reads it to decide who gets in.
//!
//! A company's admins may choose one Folder per label, among those they can
//! open and the Confidential folders whose names they may see (D-152).
//! Filing offers a suggestion only to someone who can file into that Folder
//! ([`suggested`]); to anyone else there is none, so its name never leaks.

use std::collections::BTreeMap;

use laravel::db::{self, Transaction};
use laravel::prelude::*;
use laravel::str::Ulid;
use laravel::validation::invalid;
use serde::{Deserialize, Serialize};

use crate::access::{self, Level, Seen};
use crate::activity::{self, Event};
use crate::{folders, tenancy};

/// How sensitive a Document is, least first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum Sensitivity {
    Public,
    Internal,
    Confidential,
    /// Sensitive personal information, as the Data Privacy Act names it.
    SensitivePersonal,
}

impl Sensitivity {
    /// Every label, least sensitive first.
    pub const ALL: [Self; 4] = [
        Self::Public,
        Self::Internal,
        Self::Confidential,
        Self::SensitivePersonal,
    ];
}

/// What a Folder that is not one of the choices is told: the same whether it
/// is another company's, hidden from this admin or not there at all.
pub const NOT_A_CHOICE: &str = "Choose a Folder from the list.";

/// A Folder an admin may have a label suggest.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Choice {
    pub id: Ulid,
    pub path: String,
    /// A Confidential folder they see by name only.
    pub closed: bool,
}

/// What a label suggests now, as one admin may see it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Suggestion {
    pub sensitivity: Sensitivity,
    /// The Folder, when it is one of their choices.
    pub folder: Option<Ulid>,
    /// It suggests a Folder this admin may not know the name of.
    pub hidden: bool,
}

#[derive(db::FromRow)]
struct ChosenRow {
    sensitivity: Sensitivity,
    folder_id: Ulid,
}

async fn chosen(tx: &mut Transaction<'_>) -> laravel::Result<BTreeMap<Sensitivity, Ulid>> {
    Ok(
        db::query!(tx, "SELECT sensitivity, folder_id FROM sensitivity_folders")
            .select_as::<ChosenRow>()
            .await?
            .into_iter()
            .map(|row| (row.sensitivity, row.folder_id))
            .collect(),
    )
}

/// The Folders `admin`, a company admin, may have a label suggest: those
/// they can open, by path, then the Confidential ones they see by name.
///
/// # Errors
///
/// Returns the database's error.
pub async fn choices(tx: &mut Transaction<'_>, admin: i64) -> laravel::Result<Vec<Choice>> {
    let open = access::folders(tx, admin, Level::View).await?;
    let closed = folders::closed(tx, admin).await?;
    Ok(open
        .into_iter()
        .map(|folder| Choice {
            id: folder.id,
            path: folder.path,
            closed: false,
        })
        .chain(closed.into_iter().map(|folder| Choice {
            id: folder.id,
            path: folder.name,
            closed: true,
        }))
        .collect())
}

/// What each label suggests, for the settings page of an admin whose
/// [`choices`] these are.
///
/// # Errors
///
/// Returns the database's error.
pub async fn suggestions(
    tx: &mut Transaction<'_>,
    choices: &[Choice],
) -> laravel::Result<Vec<Suggestion>> {
    let chosen = chosen(tx).await?;
    Ok(Sensitivity::ALL
        .into_iter()
        .map(|sensitivity| {
            let folder = chosen.get(&sensitivity).copied();
            let known = folder.filter(|id| choices.iter().any(|choice| choice.id == *id));
            Suggestion {
                sensitivity,
                folder: known,
                hidden: folder.is_some() && known.is_none(),
            }
        })
        .collect())
}

/// The Folder each label suggests to someone who can file into `folders`,
/// and only into those. A label whose Folder is not among them is left out.
///
/// # Errors
///
/// Returns the database's error.
pub async fn suggested(
    tx: &mut Transaction<'_>,
    folders: &[Seen],
) -> laravel::Result<BTreeMap<Sensitivity, Ulid>> {
    let mut suggested = chosen(tx).await?;
    suggested.retain(|_, folder| folders.iter().any(|seen| seen.id == *folder));
    Ok(suggested)
}

/// Have `sensitivity` suggest `folder` when filing, or nothing. For company
/// admins; the handler checks that. It changes nobody's access, so it needs
/// no password re-entry.
///
/// # Errors
///
/// A form error under `folder` for one that is not among the admin's
/// [`choices`], or the database's error.
pub async fn suggest(
    company: Ulid,
    actor: i64,
    sensitivity: Sensitivity,
    folder: Option<Ulid>,
) -> laravel::Result<()> {
    tenancy::within(company, async |tx| {
        if let Some(folder) = folder
            && !choices(tx, actor).await?.iter().any(|c| c.id == folder)
        {
            invalid!(folder => NOT_A_CHOICE);
        }
        let old = chosen(tx).await?.get(&sensitivity).copied();
        if old == folder {
            return Ok(());
        }
        if let Some(folder) = folder {
            db::query!(
                tx,
                "INSERT INTO sensitivity_folders (company_id, sensitivity, folder_id)
                 VALUES ({company}, {sensitivity}, {folder})
                 ON CONFLICT (company_id, sensitivity) DO UPDATE SET folder_id = excluded.folder_id"
            )
            .insert()
            .await?;
        } else {
            db::query!(
                tx,
                "DELETE FROM sensitivity_folders WHERE sensitivity = {sensitivity}"
            )
            .delete()
            .await?;
        }
        let event = Event::SuggestedFolderChanged {
            sensitivity,
            old,
            new: folder,
        };
        activity::record(tx, company, Some(actor), &event).await
    })
    .await
}
