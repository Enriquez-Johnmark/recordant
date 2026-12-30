//! Trash and permanent delete (W2.10, D-155, D-041).
//!
//! - A filed Document goes to Trash whole and is restored whole, by someone
//!   who manages its Folder. A single Version goes there and back through
//!   [`versions::trash`] and [`versions::restore`]. Being in Trash is a mark:
//!   nothing else about it changes, it stays in its Folder, and it is a 404
//!   everywhere but here ([`Gate::document`](access::Gate::document)).
//! - Nothing leaves Trash on its own. Deleting something in it permanently is
//!   for a company admin who manages its Folder, after a password re-entry
//!   (the [`Reentered`] proof), with a category and a reason. The rows go
//!   through the database's two functions, which refuse anything not in
//!   Trash; the app has no right to delete them itself.
//! - The Activity log keeps one entry of what was deleted, by whom and why.
//!   A data-subject erasure also blanks every earlier entry's old and new
//!   values, and its own entry holds no title.
//! - The files go last (row before object, D-075), by a job on the worker,
//!   which alone holds the originals bucket's keys.

use std::collections::{BTreeMap, HashMap, HashSet};

use laravel::db::{self, Transaction};
use laravel::str::Ulid;
use serde::{Deserialize, Serialize};

use crate::abilities::{Abilities, Ability};
use crate::access::{self, Level};
use crate::activity::{self, Event};
use crate::jobs::{ClearExports, RemoveFiles};
use crate::ledger::{self, Item};
use crate::reentry::Reentered;
use crate::search::{self, Postgres};
use crate::{exports, holds, retention, tenancy, versions};

/// Why something is deleted permanently (D-082, D-155).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    /// Clean-up or a mistake: may be recovered from backup for a time (W7.4).
    CleanUp,
    /// Its retention is over. Never recovered.
    Disposal,
    /// A person asked for their data to be erased (RA 10173). Never
    /// recovered, and no name of it is kept.
    Erasure,
}

impl Category {
    /// Every category.
    pub const ALL: [Self; 3] = [Self::CleanUp, Self::Disposal, Self::Erasure];

    /// The stored name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::CleanUp => "clean_up",
            Self::Disposal => "disposal",
            Self::Erasure => "erasure",
        }
    }

    /// As the Trash page offers it.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::CleanUp => "Clean-up or mistake",
            Self::Disposal => "Disposal",
            Self::Erasure => "Data-subject erasure",
        }
    }

    /// The category with this stored name.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|category| category.name() == name)
    }
}

/// What the Activity log keeps of a Version deleted permanently.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, db::FromRow)]
pub struct DeletedVersion {
    pub number: i32,
    pub sha256: String,
    pub size: i64,
}

/// Something in Trash that the person may restore.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Trashed {
    /// `document` or `version`.
    pub kind: String,
    pub id: Ulid,
    /// The Document's title.
    pub title: String,
    /// The Version's number; none for a whole Document.
    pub number: Option<i32>,
    /// The Folder's path, as the person sees it.
    pub folder: String,
    /// Who moved it to Trash; none once they have left the company.
    pub by: Option<String>,
    /// When, in UTC (`2026-12-22T09:00:00Z`).
    pub at: String,
    /// They may delete it permanently.
    pub can_delete: bool,
    /// The legal holds that keep it from being deleted (W11.2, D-235): told
    /// to an admin alone.
    pub holds: Vec<holds::Named>,
    /// Its retention is not over (W11.1, D-236): told to someone who may
    /// delete it, before they do.
    pub retention: Option<retention::Kept>,
    /// The same file is elsewhere, so a copy stays when this is deleted
    /// (W3.8, D-070): told to someone who may delete it, before they do.
    pub elsewhere: Option<Elsewhere>,
    /// It was split off a scan, which goes with it (W14.4, D-249): told to
    /// someone who may delete it, before they do.
    pub scan_goes: bool,
}

/// Where a file stays when what is in Trash is deleted permanently.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Elsewhere {
    /// The titles of the Documents that the person can open, their own
    /// Inbox's too; the same one when another Version of it has the file.
    pub titles: Vec<String>,
    /// There is one that they cannot open. It is said without a name or a
    /// number, because an erasure that leaves a copy must not look complete.
    pub hidden: bool,
    /// Whether one is an Inbox item that is not theirs, waiting or taken
    /// out of it.
    pub inbox: bool,
}

#[derive(db::FromRow)]
struct ElsewhereRow {
    item: Ulid,
    title: Option<String>,
    in_inbox: bool,
}

/// For each of `items` in Trash, Documents and Versions, where its file is
/// besides, for `user`; one that is not here is stored for itself alone.
async fn elsewhere(
    tx: &mut Transaction<'_>,
    user: i64,
    items: &[Ulid],
) -> laravel::Result<HashMap<Ulid, Elsewhere>> {
    let mut found: HashMap<Ulid, Elsewhere> = HashMap::new();
    if items.is_empty() {
        return Ok(found);
    }
    let items = items
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(",");
    let rows = db::query!(
        tx,
        "WITH item AS MATERIALIZED (
             SELECT CASE WHEN v.id = ANY (string_to_array({items}, ',')) THEN v.id ELSE v.document_id END AS id,
                    v.id AS version_id, o.sha256
             FROM versions v
             JOIN original_files o ON o.company_id = v.company_id AND o.version_id = v.id
             WHERE v.id = ANY (string_to_array({items}, ',')) OR v.document_id = ANY (string_to_array({items}, ','))
         ), a AS MATERIALIZED (
             SELECT folder_id, level_rank FROM folder_access({user})
         )
         SELECT DISTINCT i.id AS item,
                CASE WHEN CASE
                         WHEN d.status = 'inbox' THEN d.created_by = {user} AND d.put_aside_at IS NULL
                         WHEN d.trashed_at IS NOT NULL OR s.trashed_at IS NOT NULL THEN a.level_rank = 3
                         ELSE a.level_rank >= 2 OR (a.level_rank = 1 AND s.state = 'official')
                     END THEN d.title END AS title,
                d.status = 'inbox' AS in_inbox
         FROM item i
         JOIN original_files o ON o.sha256 = i.sha256
         JOIN versions v ON v.company_id = o.company_id AND v.id = o.version_id
         JOIN version_states s ON s.company_id = v.company_id AND s.version_id = v.id
         JOIN documents d ON d.company_id = v.company_id AND d.id = v.document_id
         LEFT JOIN a ON a.folder_id = d.folder_id
         WHERE v.id <> i.version_id AND v.document_id <> i.id
         ORDER BY item, title"
    )
    .select_as::<ElsewhereRow>()
    .await?;
    for row in rows {
        let one = found.entry(row.item).or_default();
        match row.title {
            Some(title) => one.titles.push(title),
            None if row.in_inbox => one.inbox = true,
            None => one.hidden = true,
        }
    }
    Ok(found)
}

#[derive(db::FromRow)]
struct TrashedRow {
    kind: String,
    id: Ulid,
    document_id: Ulid,
    title: String,
    number: Option<i32>,
    folder_id: Ulid,
    by: Option<String>,
    at: String,
}

/// What is in Trash that `user` may restore, latest first: Documents in
/// Folders they manage, and single Versions there or, on Contribute, Drafts
/// they added themselves. A Version of a Document in Trash is not listed: it
/// comes back with the Document.
///
/// # Errors
///
/// Returns the database's error.
pub async fn list(company: Ulid, user: i64, abilities: Abilities) -> laravel::Result<Listed> {
    tenancy::within(company, async |tx| listed(tx, user, abilities, None).await).await
}

/// What [`list`] gives that `text` is in: a Document in Trash by its details
/// or the words of any of its Versions, and a single Version by the
/// Document's details or its own words. Only in Folders `user` manages (W9.3,
/// D-065, D-210), so a Draft of their own elsewhere is not found.
///
/// # Errors
///
/// 403 when they manage no Folder, or the database's error.
pub async fn search(
    company: Ulid,
    user: i64,
    abilities: Abilities,
    text: &str,
) -> laravel::Result<Listed> {
    access::within(company, user, async |tx, gate| {
        gate.some_folder(tx, Level::Manage).await?;
        let found = search::in_trash(tx, &Postgres, user, text).await?;
        listed(tx, user, abilities, found.as_ref()).await
    })
    .await
}

/// What the page shows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Listed {
    pub items: Vec<Trashed>,
    /// Whether they may search in Trash: they manage a Folder.
    pub can_search: bool,
}

/// What is in Trash for `user`; with `only`, those of it.
pub(crate) async fn listed(
    tx: &mut Transaction<'_>,
    user: i64,
    abilities: Abilities,
    only: Option<&HashSet<Ulid>>,
) -> laravel::Result<Listed> {
    let folders: HashMap<Ulid, (String, Level)> = access::folders(tx, user, Level::Contribute)
        .await?
        .into_iter()
        .map(|folder| (folder.id, (folder.path, folder.level)))
        .collect();
    // Nothing was found, so there is nothing to read.
    let nothing = only.is_some_and(HashSet::is_empty);
    let mut rows = db::query!(
            tx,
            // What is in Trash first, then who may see it: the other way round
            // reads every Document of every Folder (Q5, D-174).
            "WITH d AS MATERIALIZED (
                 SELECT id, title, folder_id, trashed_by, trashed_at FROM documents WHERE trashed_at IS NOT NULL
             ), a AS MATERIALIZED (
                 SELECT folder_id, level_rank FROM folder_access({user})
             )
             SELECT t.kind, t.id, t.document_id, t.title, t.number, t.folder_id, u.name AS by,
                    to_char(t.trashed_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS at
             FROM (
                 SELECT 'document' AS kind, d.id, d.id AS document_id, d.title, NULL::integer AS number, d.folder_id,
                        d.trashed_by, d.trashed_at
                 FROM d
                 JOIN a ON a.folder_id = d.folder_id
                 WHERE a.level_rank = 3
                 UNION ALL
                 SELECT 'version', s.version_id, s.document_id, d.title, v.number, d.folder_id, s.trashed_by, s.trashed_at
                 FROM version_states s
                 JOIN versions v ON v.company_id = s.company_id AND v.id = s.version_id
                 JOIN documents d ON d.company_id = s.company_id AND d.id = s.document_id
                 JOIN a ON a.folder_id = d.folder_id
                 WHERE s.trashed_at IS NOT NULL AND d.trashed_at IS NULL
                   AND (a.level_rank = 3
                        OR (a.level_rank = 2 AND s.state = 'draft' AND v.created_by = {user}))
             ) t
             LEFT JOIN users u ON u.id = t.trashed_by
             WHERE NOT {nothing}
             ORDER BY t.trashed_at DESC, t.id DESC"
        )
        .select_as::<TrashedRow>()
        .await?;
    if let Some(only) = only {
        rows.retain(|row| only.contains(&row.id));
    }
    let can_search = folders.values().any(|(_, level)| *level == Level::Manage);
    let admin = abilities.has(Ability::Admin);
    let deletes =
        |row: &TrashedRow| admin && matches!(folders.get(&row.folder_id), Some((_, Level::Manage)));
    let items: Vec<Ulid> = rows
        .iter()
        .filter(|row| deletes(row))
        .map(|row| row.id)
        .collect();
    let mut elsewhere = elsewhere(tx, user, &items).await?;
    let documents: Vec<Ulid> = rows.iter().map(|row| row.document_id).collect();
    let not_over = if admin {
        retention::not_over(tx, &documents).await?
    } else {
        BTreeMap::new()
    };
    let of_scans = of_scans(tx, &documents).await?;
    let holds = if admin {
        holds::keeping(tx, &documents).await?
    } else {
        HashMap::new()
    };
    let items = rows
        .into_iter()
        .filter_map(|row| {
            let can_delete = deletes(&row);
            let (folder, _) = folders.get(&row.folder_id)?;
            // Its first Version has the pages of the scan.
            let from_scan = row.number.is_none_or(|number| number == 1);
            Some(Trashed {
                can_delete,
                scan_goes: can_delete && from_scan && of_scans.contains(&row.document_id),
                retention: can_delete
                    .then(|| not_over.get(&row.document_id).copied())
                    .flatten(),
                holds: holds.get(&row.document_id).cloned().unwrap_or_default(),
                elsewhere: elsewhere.remove(&row.id),
                kind: row.kind,
                id: row.id,
                title: row.title,
                number: row.number,
                folder: folder.clone(),
                by: row.by,
                at: row.at,
            })
        })
        .collect();
    Ok(Listed { items, can_search })
}

/// Move `document` to Trash, with its Versions and everything else about it
/// as it is. Returns its Folder.
///
/// # Errors
///
/// 404 when the person cannot open it, it is in the Inbox or in Trash
/// already; 403 without Manage on its Folder; or the database's error.
pub async fn trash_document(company: Ulid, actor: i64, document: Ulid) -> laravel::Result<Ulid> {
    access::within(company, actor, async |tx, gate| {
        let folder = gate.document(tx, document, Level::Manage).await?;
        let moved = db::query!(
            tx,
            "UPDATE documents SET trashed_at = now(), trashed_by = {actor}
             WHERE id = {document} AND trashed_at IS NULL"
        )
        .update()
        .await?;
        record_move(tx, company, actor, document, true, moved).await?;
        Ok(folder)
    })
    .await
}

/// Take `document` out of Trash, as it was. A Version that went to Trash on
/// its own before stays there. Returns its Folder.
///
/// # Errors
///
/// 404 when the person cannot open it or it is not in Trash; 403 without
/// Manage on its Folder; or the database's error.
pub async fn restore_document(company: Ulid, actor: i64, document: Ulid) -> laravel::Result<Ulid> {
    access::within(company, actor, async |tx, gate| {
        let folder = gate.trashed_document(tx, document, Level::Manage).await?;
        let moved = db::query!(
            tx,
            "UPDATE documents SET trashed_at = NULL, trashed_by = NULL
             WHERE id = {document} AND trashed_at IS NOT NULL"
        )
        .update()
        .await?;
        record_move(tx, company, actor, document, false, moved).await?;
        Ok(folder)
    })
    .await
}

async fn record_move(
    tx: &mut Transaction<'_>,
    company: Ulid,
    actor: i64,
    document: Ulid,
    trashed: bool,
    moved: u64,
) -> laravel::Result<()> {
    if moved != 1 {
        // Someone else moved it a moment ago.
        laravel::abort!(404)
    }
    let event = Event::DocumentTrashed { document, trashed };
    activity::record(tx, company, Some(actor), &event).await
}

/// The title of a Document. The check has held its row, so it cannot be
/// restored while it is deleted.
async fn title_of(tx: &mut Transaction<'_>, document: Ulid) -> laravel::Result<String> {
    let title: Option<String> = db::query!(tx, "SELECT title FROM documents WHERE id = {document}")
        .scalar()
        .await?;
    match title {
        Some(title) => Ok(title),
        None => laravel::abort!(404),
    }
}

/// Delete `document`, which is in Trash, permanently: its rows, its Versions
/// and file records, and then, by a job, its files.
///
/// # Errors
///
/// 403 without `admin` or without Manage on its Folder; 404 when the person
/// cannot open that Folder or the Document is not in Trash; or the
/// database's error. A failure to queue the job is reported, not returned:
/// the Document is gone, and the orphan sweep (W3.1) finds its files.
pub async fn delete_document(
    _reentered: &Reentered,
    company: Ulid,
    actor: i64,
    abilities: Abilities,
    document: Ulid,
    category: Category,
    reason: &str,
) -> laravel::Result<()> {
    abilities.require(Ability::Admin, actor, company).await?;
    let keys = access::within(company, actor, async |tx, gate| {
        let folder = gate.trashed_document(tx, document, Level::Manage).await?;
        holds::refuse_delete(tx, document).await?;
        let why = Why {
            by: Some(actor),
            category,
            reason,
        };
        Ok(purge_document(tx, company, (document, folder), why)
            .await?
            .0)
    })
    .await?;
    remove_document_files(company, document, keys, category).await;
    Ok(())
}

/// Who deletes something permanently, and why.
#[derive(Clone, Copy)]
struct Why<'a> {
    /// None when it is deleted again after a restore.
    by: Option<i64>,
    category: Category,
    reason: &'a str,
}

/// Delete the rows of a Document in Trash, with its entries in the Activity
/// log and in the ledger outside the database (W7.4), and give its files.
async fn purge_document(
    tx: &mut Transaction<'_>,
    company: Ulid,
    (document, folder): (Ulid, Ulid),
    why: Why<'_>,
) -> laravel::Result<(Vec<FileKey>, Vec<DeletedVersion>)> {
    let Why {
        by,
        category,
        reason,
    } = why;
    let title = title_of(tx, document).await?;
    let versions = versions_of(tx, document).await?;
    let erase = category == Category::Erasure;
    ledger::note(tx, company, Item::Document(document), category).await?;
    if category != Category::CleanUp {
        exports::withdraw(tx).await?;
    }
    let scan = scan_of(tx, document).await?;
    let keys = db::query!(
        tx,
        "SELECT storage_key FROM purge_trashed_document({document}, {erase})"
    )
    .select_as::<FileKey>()
    .await?;
    // After the purge, which blanks only the entries before this one.
    let event = Event::DocumentPermanentlyDeleted {
        document,
        folder,
        category,
        reason,
        title: (!erase).then_some(title.as_str()),
        versions: &versions,
    };
    activity::record(tx, company, by, &event).await?;
    purge_scan(tx, company, scan, category).await?;
    Ok((keys, versions))
}

/// A scan that was split and is kept (W14.4, D-249).
#[derive(db::FromRow)]
struct Scan {
    id: Ulid,
    title: String,
    created_by: Option<i64>,
}

/// The scan that `document` was split off, while that is kept. Ask before
/// `document` is deleted, and give the answer to [`purge_scan`] after.
async fn scan_of(tx: &mut Transaction<'_>, document: Ulid) -> laravel::Result<Option<Scan>> {
    db::query!(
        tx,
        "SELECT d.id, d.title, d.created_by
         FROM uploads u
         JOIN scan_parts p ON p.company_id = u.company_id AND p.upload_id = u.id
         JOIN documents d ON d.company_id = p.company_id AND d.id = p.scan_id
         WHERE u.document_id = {document} AND u.for_document_id IS NULL AND d.put_aside_for = 'split'
         FOR UPDATE OF d"
    )
    .select_one_as::<Scan>()
    .await
}

/// Those of `documents` that [`scan_of`] finds a scan of.
async fn of_scans(tx: &mut Transaction<'_>, documents: &[Ulid]) -> laravel::Result<HashSet<Ulid>> {
    if documents.is_empty() {
        return Ok(HashSet::new());
    }
    let rows = db::query!(
        tx,
        "SELECT u.document_id
         FROM uploads u
         JOIN scan_parts p ON p.company_id = u.company_id AND p.upload_id = u.id
         JOIN documents d ON d.company_id = p.company_id AND d.id = p.scan_id
         WHERE u.document_id IN ({...documents}) AND u.for_document_id IS NULL AND d.put_aside_for = 'split'"
    )
    .select()
    .await?;
    rows.iter().map(|row| row.try_get("document_id")).collect()
}

/// Delete `scan` for good, as one of its papers is: it shows that one's
/// pages. Not one on hold, which [`clear_put_aside`] deletes once it is
/// released, and not while the paper it was asked for is there still. Whether
/// it went.
async fn purge_scan(
    tx: &mut Transaction<'_>,
    company: Ulid,
    scan: Option<Scan>,
    category: Category,
) -> laravel::Result<bool> {
    let Some(scan) = scan else {
        return Ok(false);
    };
    let may: Option<bool> = db::query!(
        tx,
        "SELECT NOT is_held({company}, ARRAY[{scan.id}]::varchar[])
                AND EXISTS (SELECT FROM scan_parts WHERE scan_id = {scan.id} AND deleted)"
    )
    .scalar()
    .await?;
    if may != Some(true) {
        return Ok(false);
    }
    let erase = category == Category::Erasure;
    let files = versions_of(tx, scan.id).await?;
    ledger::note(tx, company, Item::Document(scan.id), category).await?;
    let keys = db::query!(
        tx,
        "SELECT storage_key FROM purge_trashed_document({scan.id}, {erase})"
    )
    .select_as::<FileKey>()
    .await?;
    let event = Event::SplitScanDeleted {
        document: scan.id,
        title: (!erase).then_some(scan.title.as_str()),
        sent_by: scan.created_by,
        files: &files,
    };
    activity::record(tx, company, None, &event).await?;
    // Sent once this is committed.
    remove_document_files(company, scan.id, keys, category).await;
    Ok(true)
}

#[derive(db::FromRow)]
struct Aside {
    title: String,
    created_by: Option<i64>,
}

/// Delete for good what is out of the Inbox of `company` for 30 days (W3.7,
/// D-092, D-247), and say how many there were. The database refuses anything
/// sooner. A scan that was split is kept (W14.4) until one of its papers is
/// deleted, and goes here when it was on hold then. What is on hold stays, and so does everything of a company that is
/// leaving.
///
/// # Errors
///
/// Returns the database's error.
pub async fn clear_put_aside(company: Ulid) -> laravel::Result<usize> {
    let due: Vec<Ulid> = tenancy::within(company, async |tx| {
        db::query!(
            tx,
            "SELECT id FROM documents
             WHERE status = 'inbox' AND put_aside_at < now() - interval '30 days' AND put_aside_for <> 'split'
               AND NOT is_held(company_id, ARRAY[id])
               AND NOT EXISTS (SELECT FROM companies WHERE id = {company} AND leaving_at IS NOT NULL)
             ORDER BY id"
        )
        .select()
        .await?
        .iter()
        .map(|row| row.try_get("id"))
        .collect()
    })
    .await?;
    let mut gone = 0;
    for scan in scans_to_go(company).await? {
        let went = tenancy::within(company, async |tx| {
            purge_scan(tx, company, Some(scan), Category::CleanUp).await
        })
        .await?;
        gone += usize::from(went);
    }
    for document in due {
        let keys = tenancy::within(company, async |tx| {
            // As it still is: someone may be putting it back.
            let aside = db::query!(
                tx,
                "SELECT title, created_by FROM documents
                 WHERE id = {document} AND put_aside_at < now() - interval '30 days' AND put_aside_for <> 'split'
                 FOR UPDATE"
            )
            .select_one_as::<Aside>()
            .await?;
            match aside {
                Some(aside) => purge_put_aside(tx, company, document, &aside, Category::CleanUp)
                    .await
                    .map(Some),
                None => Ok(None),
            }
        })
        .await?;
        if let Some(keys) = keys {
            remove_document_files(company, document, keys, Category::CleanUp).await;
            gone += 1;
        }
    }
    Ok(gone)
}

/// The scans of which a paper was deleted while they were on hold, and which
/// are not any more.
async fn scans_to_go(company: Ulid) -> laravel::Result<Vec<Scan>> {
    tenancy::within(company, async |tx| {
        db::query!(
            tx,
            "SELECT id, title, created_by FROM documents d
             WHERE status = 'inbox' AND put_aside_for = 'split'
               AND EXISTS (SELECT FROM scan_parts p WHERE p.scan_id = d.id AND p.deleted)
               AND NOT is_held(company_id, ARRAY[id])
               AND NOT EXISTS (SELECT FROM companies WHERE id = {company} AND leaving_at IS NOT NULL)
             ORDER BY id"
        )
        .select_as::<Scan>()
        .await
    })
    .await
}

/// The same as [`purge_document`], for an Inbox item, which is in no Folder.
async fn purge_put_aside(
    tx: &mut Transaction<'_>,
    company: Ulid,
    document: Ulid,
    aside: &Aside,
    category: Category,
) -> laravel::Result<Vec<FileKey>> {
    let erase = category == Category::Erasure;
    let files = versions_of(tx, document).await?;
    let scan = scan_of(tx, document).await?;
    ledger::note(tx, company, Item::Document(document), category).await?;
    let keys = db::query!(
        tx,
        "SELECT storage_key FROM purge_trashed_document({document}, {erase})"
    )
    .select_as::<FileKey>()
    .await?;
    let event = Event::InboxItemDeleted {
        document,
        title: (!erase).then_some(aside.title.as_str()),
        sent_by: aside.created_by,
        files: &files,
    };
    activity::record(tx, company, None, &event).await?;
    purge_scan(tx, company, scan, category).await?;
    Ok(keys)
}

/// The files of `document`, for the entry that says it was deleted.
async fn versions_of(
    tx: &mut Transaction<'_>,
    document: Ulid,
) -> laravel::Result<Vec<DeletedVersion>> {
    db::query!(
        tx,
        "SELECT v.number, o.sha256, o.size_bytes AS size
         FROM versions v
         JOIN original_files o ON o.company_id = v.company_id AND o.version_id = v.id
         WHERE v.document_id = {document}
         ORDER BY v.number"
    )
    .select_as::<DeletedVersion>()
    .await
}

/// Delete `document` for good in a disposal that was approved (W11.3), from
/// the Folder it is in: into Trash and out of it at once. Gives the files to
/// remove once the transaction is committed, and what was deleted.
///
/// # Errors
///
/// Returns the database's error, such as one for a legal hold.
pub(crate) async fn dispose(
    tx: &mut Transaction<'_>,
    company: Ulid,
    actor: i64,
    (document, folder): (Ulid, Ulid),
    reason: &str,
) -> laravel::Result<(Vec<FileKey>, Vec<DeletedVersion>)> {
    db::query!(
        tx,
        "UPDATE documents SET trashed_at = now(), trashed_by = {actor}
         WHERE id = {document} AND trashed_at IS NULL"
    )
    .update()
    .await?;
    let why = Why {
        by: Some(actor),
        category: Category::Disposal,
        reason,
    };
    purge_document(tx, company, (document, folder), why).await
}

/// Remove every copy of the files of what [`dispose`] deleted.
pub(crate) async fn remove_disposed(company: Ulid, gone: Vec<(Ulid, Vec<FileKey>)>) {
    for (document, keys) in gone {
        remove_document_files(company, document, keys, Category::Disposal).await;
    }
}

async fn remove_document_files(
    company: Ulid,
    document: Ulid,
    keys: Vec<FileKey>,
    category: Category,
) {
    let every_copy = category != Category::CleanUp;
    remove_files(company, keys, every_copy, every_copy.then_some(document)).await;
}

/// Delete `version`, which is in Trash on its own, permanently.
///
/// # Errors
///
/// As [`delete_document`]; also 404 when its whole Document is in Trash.
pub async fn delete_version(
    _reentered: &Reentered,
    company: Ulid,
    actor: i64,
    abilities: Abilities,
    version: Ulid,
    category: Category,
    reason: &str,
) -> laravel::Result<()> {
    abilities.require(Ability::Admin, actor, company).await?;
    let keys = access::within(company, actor, async |tx, gate| {
        let document = versions::document_of(tx, version, true).await?;
        let folder = gate.document(tx, document, Level::Manage).await?;
        holds::refuse_delete(tx, document).await?;
        let why = Why {
            by: Some(actor),
            category,
            reason,
        };
        purge_version(tx, company, (version, document, folder), why).await
    })
    .await?;
    remove_files(company, keys, category != Category::CleanUp, None).await;
    Ok(())
}

/// The same for one Version in Trash.
async fn purge_version(
    tx: &mut Transaction<'_>,
    company: Ulid,
    (version, document, folder): (Ulid, Ulid, Ulid),
    why: Why<'_>,
) -> laravel::Result<Vec<FileKey>> {
    let Why {
        by,
        category,
        reason,
    } = why;
    let title = title_of(tx, document).await?;
    let deleted = db::query!(
        tx,
        "SELECT v.number, o.sha256, o.size_bytes AS size
         FROM versions v
         JOIN original_files o ON o.company_id = v.company_id AND o.version_id = v.id
         WHERE v.id = {version}"
    )
    .select_as::<DeletedVersion>()
    .await?
    .into_iter()
    .next();
    let Some(deleted) = deleted else {
        laravel::abort!(404)
    };
    let erase = category == Category::Erasure;
    ledger::note(tx, company, Item::Version(version), category).await?;
    if category != Category::CleanUp {
        exports::withdraw(tx).await?;
    }
    let scan = scan_of(tx, document).await?;
    let keys = db::query!(
        tx,
        "SELECT storage_key FROM purge_trashed_version({version}, {erase})"
    )
    .select_as::<FileKey>()
    .await?;
    let event = Event::VersionPermanentlyDeleted {
        version,
        document,
        folder,
        category,
        reason,
        title: (!erase).then_some(title.as_str()),
        deleted: &deleted,
    };
    activity::record(tx, company, by, &event).await?;
    purge_scan(tx, company, scan, category).await?;
    Ok(keys)
}

/// What the entry of a delete says that is done again after a restore. The
/// first one's entry, with its reason, went with the restore.
const AGAIN: &str = "It was deleted before, and a restore from backup had brought it back.";

/// Whether something the ledger says was deleted is gone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Again {
    /// It was there again, and was deleted.
    Deleted,
    /// It was not there.
    Gone,
    /// It is there and cannot go as it is now: a person decides. It was an
    /// Inbox item then, or its Document's Official or only Version.
    Stays,
}

/// Delete what a restore from backup brought back (W7.4, D-199), in Trash or
/// not. For `restore:finish` alone, before anyone signs in: nobody's rights
/// are asked.
///
/// # Errors
///
/// Returns the database's error. As in [`delete_document`], a job that could
/// not be queued is only reported.
pub async fn delete_again(company: Ulid, item: Item, category: Category) -> laravel::Result<Again> {
    let why = Why {
        by: None,
        category,
        reason: AGAIN,
    };
    let done = tenancy::within(company, async |tx| {
        tenancy::while_restoring(tx).await?;
        match item {
        // Those are `leaving::delete_again` and `personal_data::erase_again`.
        Item::Company(_) | Item::Contact(_) | Item::Entry(_) | Item::Fact(_) | Item::Comment(_) => Ok(Err(Again::Stays)),
        Item::Document(document) => {
            let Some(there) = db::query!(
                tx,
                "SELECT folder_id AS folder, status = 'filed' AS may_go,
                        status = 'inbox' AS in_inbox, put_aside_for IS NOT DISTINCT FROM 'split' AS split, title, created_by
                 FROM documents WHERE id = {document} FOR UPDATE"
            )
            .select_as::<There>()
            .await?
            .into_iter()
            .next() else {
                return Ok(Err(Again::Gone));
            };
            // Only what was out of the Inbox for 30 days goes from there, and
            // a scan with one of its papers (W14.4), for whatever reason.
            if there.in_inbox && (there.split || category == Category::CleanUp) {
                db::query!(
                    tx,
                    "UPDATE documents
                     SET put_aside_at = least(put_aside_at, now() - interval '31 days'),
                         put_aside_for = CASE WHEN put_aside_for = 'same_file' THEN put_aside_for ELSE 'not_needed' END,
                         put_aside_by = coalesce(put_aside_by, created_by, (SELECT min(user_id) FROM memberships
                                                                            /* deactivated_at: either */))
                     WHERE id = {document}"
                )
                .update()
                .await?;
                let aside = Aside {
                    title: there.title,
                    created_by: there.created_by,
                };
                return Ok(Ok(purge_put_aside(tx, company, document, &aside, category).await?));
            }
            let (Some(folder), true) = (there.folder, there.may_go) else {
                return Ok(Err(Again::Stays));
            };
            // Someone has to have moved it to Trash. It is there no longer
            // than this transaction.
            db::query!(
                tx,
                "UPDATE documents SET trashed_at = now(),
                        trashed_by = coalesce(created_by, (SELECT min(user_id) FROM memberships
                                                           /* deactivated_at: either */))
                 WHERE id = {document} AND trashed_at IS NULL"
            )
            .update()
            .await?;
            let (keys, _) = purge_document(tx, company, (document, folder), why).await?;
            Ok(Ok(keys))
        }
        Item::Version(version) => {
            let Some(there) = db::query!(
                tx,
                "SELECT s.document_id, d.folder_id AS folder,
                        d.status = 'filed' AND d.trashed_at IS NULL AND (s.trashed_at IS NOT NULL
                            OR s.state <> 'official' AND EXISTS (
                                SELECT 1 FROM version_states other
                                WHERE other.document_id = s.document_id AND other.version_id <> s.version_id
                                  AND other.trashed_at IS NULL)) AS may_go
                 FROM version_states s JOIN documents d ON d.company_id = s.company_id AND d.id = s.document_id
                 WHERE s.version_id = {version} FOR UPDATE"
            )
            .select_as::<VersionThere>()
            .await?
            .into_iter()
            .next() else {
                return Ok(Err(Again::Gone));
            };
            let (Some(folder), true) = (there.folder, there.may_go) else {
                return Ok(Err(Again::Stays));
            };
            versions::trash_again(tx, version).await?;
            let ids = (version, there.document_id, folder);
            let keys = purge_version(tx, company, ids, why).await?;
            Ok(Ok(keys))
        }
        }
    })
    .await?;
    let keys = match done {
        Ok(keys) => keys,
        Err(again) => return Ok(again),
    };
    match item {
        Item::Document(document) => {
            remove_document_files(company, document, keys, category).await;
        }
        _ => {
            remove_files(company, keys, category != Category::CleanUp, None).await;
        }
    }
    Ok(Again::Deleted)
}

#[derive(db::FromRow)]
struct There {
    folder: Option<Ulid>,
    may_go: bool,
    in_inbox: bool,
    /// A scan that was split.
    split: bool,
    title: String,
    created_by: Option<i64>,
}

#[derive(db::FromRow)]
struct VersionThere {
    document_id: Ulid,
    folder: Option<Ulid>,
    may_go: bool,
}

/// A file the deleted rows named.
#[derive(db::FromRow)]
pub(crate) struct FileKey {
    storage_key: String,
}

/// Queue the removal of the files the deleted rows named, now that the
/// deletion is saved. A mistake can be undone for 35 days; after a disposal
/// or an erasure no copy stays, nor one of a Version deleted from the same
/// Document before (D-188).
async fn remove_files(
    company: Ulid,
    keys: Vec<FileKey>,
    every_copy: bool,
    erased_document: Option<Ulid>,
) {
    let job = RemoveFiles {
        company_id: company,
        keys: keys.into_iter().map(|key| key.storage_key).collect(),
        every_copy,
        erased_document,
    };
    if let Err(error) = job.dispatch().await {
        laravel::report(error);
    }
    if every_copy
        && let Err(error) = (ClearExports {
            company_id: company,
        })
        .dispatch()
        .await
    {
        laravel::report(error);
    }
}
