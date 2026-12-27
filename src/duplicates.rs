//! The same file twice in one company (W3.8, D-042, D-056, D-070, D-194).
//!
//! - It is stored once: a second Version of the same content names the file
//!   that is there. The file goes when no Version names it any more
//!   ([`crate::jobs::RemoveFiles`]).
//! - Everything here looks inside one company. Another company's file is
//!   stored on its own and never spoken of.

use laravel::db::{self, Transaction};
use laravel::str::Ulid;

use crate::jobs::RemoveFiles;
use crate::storage::{Marks, Storage, Stored};

/// The company's file with this content, for another Version, if it has one.
/// It says nothing of who may know of that file: tell nobody.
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
        "SELECT storage_key FROM original_files WHERE sha256 = {sha256}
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
