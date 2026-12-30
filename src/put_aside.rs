//! Taking something out of the Inbox without filing it (W3.7, D-247): it is
//! not needed, or the same file is in Recordant already (W3.8, D-194).
//! Whoever sees it in the Inbox may put it back for 30 days; then it is
//! deleted for good (`trash::clear_put_aside`).

use laravel::db::{self, Transaction};
use laravel::str::Ulid;
use serde::Serialize;

use crate::activity::{self, Event};
use crate::{access, tenancy};

/// Why an item is not in the Inbox any more, though nobody filed it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PutAsideFor {
    SameFile,
    NotNeeded,
    /// It was split into the papers in it, and is kept (W14.4, D-249).
    Split,
}

impl PutAsideFor {
    /// The stored name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::SameFile => "same_file",
            Self::NotNeeded => "not_needed",
            Self::Split => "split",
        }
    }
}

/// An item that is out of the Inbox and can still be put back.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, db::FromRow)]
pub struct Aside {
    /// The Document's id.
    pub id: Ulid,
    pub filename: String,
    /// [`PutAsideFor::name`].
    pub why: String,
    pub by: String,
    /// The day it is deleted from, in Manila (`2027-01-28`); none for a scan
    /// that was split, which is kept.
    pub until: Option<String>,
}

/// Take `item` out of the Inbox, as it is not needed. Someone reads the
/// Inbox as `reviewer` or their own items alone.
///
/// # Errors
///
/// 404 for an item that is not in their Inbox, or the database's error.
pub async fn not_needed(
    company: Ulid,
    actor: i64,
    reviewer: bool,
    item: Ulid,
) -> laravel::Result<()> {
    tenancy::within(company, async |tx| {
        access::lock_document(tx, item).await?;
        if !access::waits_in_inbox(tx, item, actor, reviewer).await? {
            laravel::abort!(404)
        }
        put_aside(tx, company, actor, item, PutAsideFor::NotNeeded).await
    })
    .await
}

/// Put away a file of theirs that was not accepted, once they have seen why.
/// Only whoever sent it may: before that, they alone may not know. The
/// Activity log has said already what became of it.
///
/// # Errors
///
/// 404 for any other upload, or the database's error.
pub async fn put_away(company: Ulid, sender: i64, upload: Ulid) -> laravel::Result<()> {
    tenancy::within(company, async |tx| {
        let away = db::query!(
            tx,
            "UPDATE uploads SET put_away_at = now()
             WHERE id = {upload} AND user_id = {sender} AND status = 'rejected' AND put_away_at IS NULL"
        )
        .update()
        .await?;
        if away == 0 {
            laravel::abort!(404)
        }
        Ok(())
    })
    .await
}

/// Take `item`, which waits in the Inbox, out of it.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn put_aside(
    tx: &mut Transaction<'_>,
    company: Ulid,
    actor: i64,
    item: Ulid,
    why: PutAsideFor,
) -> laravel::Result<()> {
    let name = why.name();
    db::query!(
        tx,
        "UPDATE documents
         SET put_aside_at = now(), put_aside_by = {actor}, put_aside_for = {name}, updated_at = now()
         WHERE id = {item}"
    )
    .update()
    .await?;
    if why == PutAsideFor::Split {
        // Its own entry says it.
        return Ok(());
    }
    let event = Event::InboxItemPutAside {
        document: item,
        why,
    };
    activity::record(tx, company, Some(actor), &event).await
}

/// Put `item` back in the Inbox.
///
/// # Errors
///
/// 404 for one that is not among those they may put back, or the database's
/// error.
pub async fn put_back(
    company: Ulid,
    actor: i64,
    reviewer: bool,
    item: Ulid,
) -> laravel::Result<()> {
    tenancy::within(company, async |tx| {
        let back = db::query!(
            tx,
            "UPDATE documents
             SET put_aside_at = NULL, put_aside_by = NULL, put_aside_for = NULL, updated_at = now()
             WHERE id = {item} AND status = 'inbox' AND put_aside_at IS NOT NULL
               AND (created_by = {actor} OR {reviewer})"
        )
        .update()
        .await?;
        if back == 0 {
            laravel::abort!(404)
        }
        // The papers of one that was split stay as they are. It is not theirs
        // any more: it is filed, split again or deleted without them.
        db::query!(
            tx,
            "UPDATE scan_parts SET scan_id = NULL WHERE scan_id = {item}"
        )
        .update()
        .await?;
        let event = Event::InboxItemPutBack { document: item };
        activity::record(tx, company, Some(actor), &event).await
    })
    .await
}
