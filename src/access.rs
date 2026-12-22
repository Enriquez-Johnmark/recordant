//! Folder access (W2.7, F2.15, F2.16, D-151, ADR 0006): Folders alone decide
//! who may open a Document.
//!
//! - A person holds View, Contribute or Manage on a Folder, each level
//!   including the one before it: the highest of their own grant and their
//!   role's on the Folder's list. A role with `admin` manages every Folder
//!   except a Confidential one, where it holds only what a grant gives
//!   (W2.8, D-152).
//! - The database works it out (`folder_access()`, database/sql/0022), so a
//!   list or count joins it and is filtered inside the query, never trimmed
//!   afterwards (D-056).
//! - A Folder or Document the person cannot View is a 404, the same as one
//!   that does not exist; one they can View but not act on is a 403 that
//!   names the level missing. Refusals go to the Security log once the
//!   transaction has rolled back ([`within`]), like the ability check's.
//!
//! Semgrep keeps reads of `documents` to this module, `folders`, the
//! Activity log's reader, the Inbox (D-092 decides who sees an item there)
//! and the jobs (`recordant.documents-only-through-folder-access`).

use std::collections::HashMap;

use laravel::db::{self, Transaction};
use laravel::str::Ulid;
use laravel::time::civil::Date;
use serde::Serialize;
use serde_json::{Map, Value};

use crate::security::{self, Event, Reason};
use crate::tenancy;

/// What a person may do in a Folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    /// The Official version, details and preview.
    View,
    /// Also Drafts and history, filing, and new Versions as Drafts.
    Contribute,
    /// Also marking Official, withdrawing, restoring, Trash and grants.
    Manage,
}

impl Level {
    /// Every level, lowest first.
    pub const ALL: [Self; 3] = [Self::View, Self::Contribute, Self::Manage];

    /// The stored name (`folder_grants.level`).
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::View => "view",
            Self::Contribute => "contribute",
            Self::Manage => "manage",
        }
    }

    /// The level with this stored name.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|level| level.name() == name)
    }

    /// The rank `folder_access()` gives: 1 View, 2 Contribute, 3 Manage.
    #[must_use]
    pub const fn rank(self) -> i16 {
        match self {
            Self::View => 1,
            Self::Contribute => 2,
            Self::Manage => 3,
        }
    }

    fn from_rank(rank: i16) -> laravel::Result<Self> {
        Self::ALL
            .into_iter()
            .find(|level| level.rank() == rank)
            .ok_or_else(|| laravel::Error::msg(format!("unknown access rank {rank}")))
    }

    /// What someone with View but not this level is told.
    #[must_use]
    pub const fn refusal(self) -> &'static str {
        match self {
            Self::View => "You cannot open this Folder.",
            Self::Contribute => "You can view this Folder but not add to it.",
            Self::Manage => "Only people who manage this Folder can do this.",
        }
    }
}

/// The check, inside one company's transaction. It remembers a refusal so
/// that [`within`] can log it once the transaction has rolled back.
#[derive(Debug)]
pub struct Gate {
    user: i64,
    refused: Option<Level>,
}

impl Gate {
    /// The person's level on `folder`, if they can View it.
    ///
    /// # Errors
    ///
    /// Returns the database's error.
    pub async fn level(
        &self,
        tx: &mut Transaction<'_>,
        folder: Ulid,
    ) -> laravel::Result<Option<Level>> {
        level(tx, self.user, folder).await
    }

    /// Refuse unless the person holds `needs` on `folder`: 404 when they
    /// cannot View it (or it does not exist), 403 when they can but hold
    /// less. Gives the level they hold.
    ///
    /// # Errors
    ///
    /// Returns 404, 403 or the database's error.
    pub async fn folder(
        &mut self,
        tx: &mut Transaction<'_>,
        folder: Ulid,
        needs: Level,
    ) -> laravel::Result<Level> {
        let Some(held) = level(tx, self.user, folder).await? else {
            laravel::abort!(404)
        };
        if held < needs {
            self.refused = Some(needs);
            laravel::abort!(403, needs.refusal());
        }
        Ok(held)
    }

    /// Refuse unless the person holds `needs` on the Folder of the filed
    /// Document `document`, as [`Gate::folder`] does; an Inbox item has no
    /// Folder yet and is a 404 here. Gives the Document's Folder.
    ///
    /// # Errors
    ///
    /// Returns 404, 403 or the database's error.
    pub async fn document(
        &mut self,
        tx: &mut Transaction<'_>,
        document: Ulid,
        needs: Level,
    ) -> laravel::Result<Ulid> {
        let folder: Option<Ulid> = db::query!(
            tx,
            "SELECT folder_id FROM documents WHERE id = {document} AND folder_id IS NOT NULL"
        )
        .scalar()
        .await?;
        let Some(folder) = folder else {
            laravel::abort!(404)
        };
        self.folder(tx, folder, needs).await?;
        Ok(folder)
    }
}

/// A filed Document's details as stored (W2.5). Check the person's level on
/// its Folder with [`Gate::document`] first.
#[derive(db::FromRow)]
pub(crate) struct DetailsRow {
    pub title: String,
    pub document_type_id: Ulid,
    pub reference: Option<String>,
    pub document_date: Option<Date>,
    /// An exact decimal with two places, as text.
    pub amount: Option<String>,
    pub currency: Option<String>,
    pub expiry_date: Option<Date>,
    pub event_date: Option<Date>,
    #[db(json)]
    pub type_details: Map<String, Value>,
    pub details_revision: i32,
}

pub(crate) async fn details(
    tx: &mut Transaction<'_>,
    document: Ulid,
) -> laravel::Result<Option<DetailsRow>> {
    Ok(db::query!(
        tx,
        "SELECT title, document_type_id, reference, document_date, round(amount, 2)::text AS amount,
                currency, expiry_date, event_date, type_details, details_revision
         FROM documents WHERE id = {document} AND folder_id IS NOT NULL"
    )
    .select_as::<DetailsRow>()
    .await?
    .pop())
}

/// Hold `document` until the transaction ends, so changes to it take turns.
pub(crate) async fn lock_document(tx: &mut Transaction<'_>, document: Ulid) -> laravel::Result<()> {
    db::query!(
        tx,
        "SELECT id FROM documents WHERE id = {document} FOR UPDATE"
    )
    .select()
    .await?;
    Ok(())
}

/// Run `callback` in `company`'s transaction with a [`Gate`] for `user`. A
/// refusal by the gate goes to the Security log after the rollback, so its
/// row is kept (W1.10, D-148).
///
/// # Errors
///
/// Returns the callback's error after rolling its writes back.
pub async fn within<T>(
    company: Ulid,
    user: i64,
    callback: impl AsyncFnOnce(&mut Transaction<'_>, &mut Gate) -> laravel::Result<T>,
) -> laravel::Result<T> {
    let mut gate = Gate {
        user,
        refused: None,
    };
    let result = tenancy::within(company, async |tx| callback(tx, &mut gate).await).await;
    if let Some(level) = gate.refused {
        security::record_or_report(Event::AccessRefused {
            user,
            company: Some(company),
            reason: Reason::FolderLevel(level),
        })
        .await;
    }
    result
}

/// `user`'s level on `folder` in the company of the open transaction, if
/// they can View it.
///
/// # Errors
///
/// Returns the database's error.
pub async fn level(
    tx: &mut Transaction<'_>,
    user: i64,
    folder: Ulid,
) -> laravel::Result<Option<Level>> {
    let rank: Option<i16> = db::query!(
        tx,
        "SELECT level_rank FROM folder_access({user}) WHERE folder_id = {folder}"
    )
    .scalar()
    .await?;
    rank.map(Level::from_rank).transpose()
}

/// A Folder as one person sees it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Seen {
    pub id: Ulid,
    /// The Folder above, when the person can open it too; otherwise the
    /// Folder is shown at the top, and nothing hints at what is above it.
    pub parent_id: Option<Ulid>,
    pub name: String,
    /// The names from the top, as far up as the person can see, joined by
    /// " › ".
    pub path: String,
    pub restricted: bool,
    /// Whether the Folder has its own list of who may see it (a top-level
    /// or Restricted folder).
    pub own_list: bool,
    /// Whether it is Confidential, marked or inside a marked Folder (W2.8).
    pub confidential: bool,
    /// Whether it carries the Confidential mark itself.
    pub marked_confidential: bool,
    pub level: Level,
    /// Filed Documents in it.
    pub documents: i64,
}

#[derive(db::FromRow)]
struct SeenRow {
    id: Ulid,
    parent_id: Option<Ulid>,
    name: String,
    restricted: bool,
    own_list: bool,
    confidential: bool,
    marked_confidential: bool,
    level_rank: i16,
    documents: i64,
}

/// Every Folder `user` holds at least `at_least` on, in the company of the
/// open transaction, sorted by path.
///
/// # Errors
///
/// Returns the database's error.
pub async fn folders(
    tx: &mut Transaction<'_>,
    user: i64,
    at_least: Level,
) -> laravel::Result<Vec<Seen>> {
    let rows = db::query!(
        tx,
        "SELECT f.id, f.parent_id, f.name, f.restricted, f.acl_folder_id = f.id AS own_list,
                f.confidential, f.marked_confidential, a.level_rank,
                (SELECT count(*) FROM documents d
                 WHERE d.company_id = f.company_id AND d.folder_id = f.id) AS documents
         FROM folders f
         JOIN folder_access({user}) a ON a.folder_id = f.id"
    )
    .select_as::<SeenRow>()
    .await?;

    let names: HashMap<Ulid, (Option<Ulid>, String)> = rows
        .iter()
        .map(|row| (row.id, (row.parent_id, row.name.clone())))
        .collect();
    let mut seen = Vec::new();
    for row in rows {
        let level = Level::from_rank(row.level_rank)?;
        if level < at_least {
            continue;
        }
        let parent_id = row.parent_id.filter(|parent| names.contains_key(parent));
        seen.push(Seen {
            id: row.id,
            parent_id,
            path: path(&names, row.id),
            name: row.name,
            restricted: row.restricted,
            own_list: row.own_list,
            confidential: row.confidential,
            marked_confidential: row.marked_confidential,
            level,
            documents: row.documents,
        });
    }
    seen.sort_by(|a, b| {
        a.path
            .to_lowercase()
            .cmp(&b.path.to_lowercase())
            .then(a.id.cmp(&b.id))
    });
    Ok(seen)
}

/// The names from the top down to `folder`, as far up as `names` (the
/// Folders the person can see) goes.
fn path(names: &HashMap<Ulid, (Option<Ulid>, String)>, folder: Ulid) -> String {
    let mut parts = Vec::new();
    let mut next = Some(folder);
    while let Some(id) = next {
        let Some((parent, name)) = names.get(&id) else {
            break;
        };
        parts.push(name.as_str());
        // The database never lets a Folder be inside itself; this stops a
        // walk in any case.
        if parts.len() > names.len() {
            break;
        }
        next = *parent;
    }
    parts.reverse();
    parts.join(" › ")
}
