//! Versions and their Original files (W2.1, D-149). A Version is one
//! numbered state of a Document's content and never changes; its Original
//! file is the file as received, kept unchanged.
//!
//! This is the one place that records a Version (Semgrep:
//! `recordant.versions-only-through-their-writer`): it needs the receipt that
//! the file is already in storage ("object before row", D-075), and the
//! database gives the number from the Document's counter, so a number is
//! never used twice. The database refuses a Version without its Original
//! file, and at commit an Original file without its Version.

use laravel::db::{self, Transaction};
use laravel::str::{self, Ulid};

use crate::storage::Stored;

/// A Version just recorded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Version {
    pub id: Ulid,
    pub number: i32,
}

/// Record the next Version of `document`, with its Original file, inside the
/// company's transaction.
///
/// # Errors
///
/// Returns the database's error: no such Document in this company, or a
/// refused write.
pub async fn add(
    tx: &mut Transaction<'_>,
    company: Ulid,
    document: Ulid,
    original: &Stored,
    filename: &str,
    created_by: Option<i64>,
) -> laravel::Result<Version> {
    // The Original file first: the Version checks for it as it is written,
    // while the company is set, and the file's reference to its Version is
    // checked at commit (migration 0021).
    let id = str::ulid();
    let (key, sha256, size, media_type) = (
        original.key(),
        original.sha256(),
        original.size(),
        original.media_type(),
    );
    db::query!(
        tx,
        "INSERT INTO original_files (company_id, version_id, storage_key, sha256, size_bytes, media_type, filename)
         VALUES ({company}, {id}, {key}, {sha256}, {size}, {media_type}, {filename})"
    )
    .insert()
    .await?;
    let number: Option<i32> = db::query!(
        tx,
        "INSERT INTO versions (company_id, id, document_id, created_by)
         VALUES ({company}, {id}, {document}, {created_by})
         RETURNING number"
    )
    .scalar()
    .await?;
    let number = number.ok_or_else(|| laravel::Error::msg("the new Version has no number"))?;

    Ok(Version { id, number })
}
