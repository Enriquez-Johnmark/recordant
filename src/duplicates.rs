//! The same file twice in one company (W3.8, D-042, D-056, D-070, D-194).
//!
//! - It is stored once: a second Version of the same content names the file
//!   that is there. The file goes when no Version names it any more
//!   ([`crate::jobs::RemoveFiles`]).
//! - In the Inbox the person reads which Documents they can open hold the
//!   file already ([`of_items`]). They take the one that is there
//!   ([`use_existing`]) or file theirs all the same.
//! - What they may not know of is never mentioned to them. The managers of
//!   its Folder read in its Activity that the file was filed again ([`tell`]).
//! - Everything here looks inside one company. Another company's file is
//!   stored on its own and never spoken of.

use std::collections::HashMap;

use laravel::db::{self, Transaction};
use laravel::str::Ulid;
use serde::Serialize;

use crate::access::{self, Level, SameFile};
use crate::activity::{self, Event};
use crate::jobs::RemoveFiles;
use crate::links;
use crate::requests;
use crate::storage::{Marks, Storage, Stored};

/// A Document that holds the same file as an Inbox item, for someone who may
/// know of it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Same {
    pub id: Ulid,
    pub title: String,
    /// The Folder's path as the person sees it; none in the Inbox.
    pub folder: Option<String>,
    /// `filed`, `trash` or `inbox`.
    pub place: &'static str,
    /// They may link it, with Contribute on its Folder.
    pub can_link: bool,
}

/// Where a Document that holds the same file is.
fn place(same: &SameFile) -> &'static str {
    match (same.folder_id, same.in_trash) {
        (None, _) => "inbox",
        (Some(_), true) => "trash",
        (Some(_), false) => "filed",
    }
}

/// How many Documents with the same file an item lists, so that a form that
/// is filed over and over does not fill the page.
const SHOWN: usize = 20;

/// The Documents that hold the same file as one Inbox item.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Copies {
    /// What can be used first, then by title, up to [`SHOWN`].
    pub same: Vec<Same>,
    /// How many more there are.
    pub same_more: usize,
}

/// For each of the Inbox `items`, the Documents that hold the same file, as
/// far as `user` may know of them. An item that is not here has none, or
/// none to tell of.
///
/// # Errors
///
/// Returns the database's error.
pub async fn of_items(
    tx: &mut Transaction<'_>,
    user: i64,
    items: &[Ulid],
) -> laravel::Result<HashMap<Ulid, Copies>> {
    let found = access::same_file(tx, user, items).await?;
    let paths: HashMap<Ulid, String> = access::folders(tx, user, Level::View)
        .await?
        .into_iter()
        .map(|folder| (folder.id, folder.path))
        .collect();
    let mut told = HashMap::new();
    for (item, same) in found.each() {
        let mut others: Vec<&SameFile> = same.iter().filter(|one| one.id != item).collect();
        others.sort_by_cached_key(|one| {
            let order = ["filed", "inbox", "trash"];
            let at = order.iter().position(|there| *there == place(one));
            (at, one.title.to_lowercase(), one.id)
        });
        let copies = Copies {
            same_more: others.len().saturating_sub(SHOWN),
            same: others
                .into_iter()
                .take(SHOWN)
                .map(|one| Same {
                    id: one.id,
                    title: one.title.clone(),
                    folder: one.folder_id.and_then(|id| paths.get(&id).cloned()),
                    place: place(one),
                    can_link: one.level_rank >= Some(Level::Contribute.rank()),
                })
                .collect(),
        };
        told.insert(item, copies);
    }
    Ok(told)
}

/// Take the Inbox item `item` out of the Inbox, because the Document
/// `existing` holds the same file. When the file was sent to a Contact's or
/// a Project's page, `existing` is linked there as it would have been.
/// Someone reads the Inbox as `reviewer` or their own items alone.
/// Gives where the person goes: true when `existing` is filed.
///
/// # Errors
///
/// 404 for an item that is not theirs or not waiting, and for a Document
/// that does not hold the file or that they may not know of; 403 when it
/// must be linked and they cannot; or the database's error.
pub async fn use_existing(
    company: Ulid,
    actor: i64,
    reviewer: bool,
    item: Ulid,
    existing: Ulid,
) -> laravel::Result<bool> {
    access::within(company, actor, async |tx, gate| {
        // Both, in one order: two items that hold the same file are never
        // each put aside for the other.
        let (first, second) = (item.min(existing), item.max(existing));
        for document in [first, second] {
            access::lock_document(tx, document).await?;
        }
        if !access::waits_in_inbox(tx, item, actor, reviewer).await? {
            laravel::abort!(404)
        }
        let found = access::same_file(tx, actor, &[item]).await?;
        let Some(same) = found
            .each()
            .flat_map(|(_, same)| same)
            .find(|one| one.id == existing && one.id != item && !one.in_trash)
        else {
            laravel::abort!(404)
        };
        let filed = same.folder_id.is_some();
        if filed && let Some(link) = links::asked_with(tx, item).await? {
            gate.document(tx, existing, Level::Contribute).await?;
            links::or_there(tx, company, actor, existing, &link).await?;
            // What was sent for a request is here already (W10.3).
            requests::filled(tx, company, actor, item, (existing, None)).await?;
        }
        db::query!(
            tx,
            "UPDATE documents
             SET put_aside_at = now(), put_aside_by = {actor}, put_aside_for = 'same_file', updated_at = now()
             WHERE id = {item}"
        )
        .update()
        .await?;
        let event = Event::InboxItemPutAside { document: item };
        activity::record(tx, company, Some(actor), &event).await?;
        Ok(filed)
    })
    .await
}

/// `document`, or its newest Version, was just filed: tell those who manage
/// the Folders of other Documents with the same file, in the Activity of the
/// oldest one of each Folder (D-056).
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn tell(
    tx: &mut Transaction<'_>,
    company: Ulid,
    actor: i64,
    document: Ulid,
) -> laravel::Result<()> {
    for there in access::same_file_for_managers(tx, document).await? {
        let event = Event::SameFileFiled {
            document: there,
            other: document,
        };
        activity::record(tx, company, Some(actor), &event).await?;
    }
    Ok(())
}

/// The company's file with this content, for another Version, if it has one.
/// It says nothing of who may know of that file: tell nobody. One that a
/// check found changed or gone is not used again (W5.3).
///
/// # Errors
///
/// Returns the database's or the storage's error.
pub(crate) async fn stored_already(
    tx: &mut Transaction<'_>,
    storage: &Storage,
    (sha256, size): (&str, i64),
    media_type: &'static str,
    marks: Marks,
) -> laravel::Result<Option<Stored>> {
    let key: Option<String> = db::query!(
        tx,
        "SELECT storage_key FROM original_files
         WHERE sha256 = {sha256} AND file_is_sound(company_id, version_id)
         ORDER BY created_at, version_id LIMIT 1"
    )
    .scalar()
    .await?;
    match key {
        Some(key) => {
            storage
                .use_again(&key, sha256.to_owned(), size, media_type, marks)
                .await
        }
        None => Ok(None),
    }
}

/// `stored`, a file just stored, or the one of the same content that another
/// scan recorded meanwhile: then `stored` is removed. Scans of the same
/// content in a company take turns from here to the end of the transaction,
/// so two at once store it once.
///
/// # Errors
///
/// Returns the database's or the storage's error.
pub async fn store_once(
    tx: &mut Transaction<'_>,
    storage: &Storage,
    company: Ulid,
    stored: Stored,
) -> laravel::Result<Stored> {
    let content = (stored.sha256(), stored.size());
    db::query!(
        tx,
        "SELECT pg_advisory_xact_lock(hashtextextended('recordant.content:' || {company}::text || ':' || {content.0}::text, 0))"
    )
    .statement()
    .await?;
    let first = stored_already(tx, storage, content, stored.media_type(), stored.marks()).await?;
    match first {
        Some(first) if first.key() != stored.key() => {
            spare(company, &stored).await?;
            Ok(first)
        }
        _ => Ok(stored),
    }
}

/// Have a file just stored removed, which no row names. It never was a
/// record, and its Document may just have been erased: no copy stays.
///
/// # Errors
///
/// Returns the error of the queue.
pub(crate) async fn spare(company_id: Ulid, stored: &Stored) -> laravel::Result<()> {
    RemoveFiles {
        company_id,
        keys: vec![stored.key().to_owned()],
        every_copy: true,
        erased_document: None,
    }
    .dispatch()
    .await
    .map(|_| ())
}
