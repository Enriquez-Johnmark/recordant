//! Runs on the worker, which alone holds the originals bucket's key (D-122).
//!
//! After a permanent delete (W2.10, D-155) has removed the rows, this removes
//! the Original and Derived files they named: row before object (D-075). A
//! file another Version of the company still names stays. A failed attempt is
//! tried again and reported; the rows never come back.
//!
//! What was deleted by mistake can be brought back for 35 days. After a
//! disposal or an erasure no copy stays (W3.1, D-188).

use laravel::config::Section;
use laravel::db::{self, Transaction};
use laravel::queue::{Queueable, job};
use laravel::str::Ulid;

use crate::storage::{Folder, Storage};
use crate::{tenancy, versions};

#[derive(Queueable)]
pub struct RemoveFiles {
    pub company_id: Ulid,
    /// The storage keys the deleted rows named.
    pub keys: Vec<String>,
    /// Remove each for good, instead of keeping it for 35 days.
    pub every_copy: bool,
    /// The whole Document that was disposed of or erased. The files of
    /// Versions deleted from it before then go for good too, whose rows are
    /// gone: they are found by what their names start with.
    pub erased_document: Option<Ulid>,
}

#[job(
    name = "files.remove",
    queue = "scan",
    tries = 5,
    backoff = [10.seconds(), 1.minutes(), 10.minutes()],
)]
impl RemoveFiles {
    async fn handle(self, storage: Section<Storage>) -> laravel::Result<()> {
        let company = self.company_id;
        let folder =
            tenancy::within_for_worker(company, async |tx| Folder::of(tx, company).await).await?;
        for key in &self.keys {
            // So a job can never remove another company's file.
            if !folder.holds(key) {
                return Err(laravel::Error::msg(
                    "a file to remove is not this company's",
                ));
            }
            tenancy::within_for_worker(company, async |tx| {
                unless_named(tx, &storage, key, async || {
                    // Of either kind: a name is in one of the two buckets.
                    storage.drop_derived(key).await?;
                    if self.every_copy {
                        storage.remove_every_copy(key).await
                    } else {
                        storage.remove(key).await
                    }
                })
                .await
            })
            .await?;
        }
        if let Some(document) = self.erased_document {
            let left: Option<bool> = tenancy::within_for_worker(company, async |tx| {
                db::query!(
                    tx,
                    "SELECT EXISTS (SELECT 1 FROM versions WHERE document_id = {document})"
                )
                .scalar()
                .await
            })
            .await?;
            if left != Some(false) {
                return Err(laravel::Error::msg(
                    "a Document whose files are to be erased still has some",
                ));
            }
            storage.drop_derived(&folder.of_document(document)).await?;
            for key in storage.every_name(&folder.of_document(document)).await? {
                // One that another Document uses too stays (W3.8, D-070).
                tenancy::within_for_worker(company, async |tx| {
                    unless_named(tx, &storage, &key, async || {
                        storage.remove_every_copy(&key).await
                    })
                    .await
                })
                .await?;
            }
        }
        Ok(())
    }
}

/// Remove the file at `key` with `remove`, unless a row of the company names
/// it. True when it was removed. A Version being recorded with this very
/// file is waited for ([`versions::hold_file`]).
///
/// No legal hold is about it any more, then: storage is told so first, where
/// it was locked for one (W11.2, D-235).
pub(super) async fn unless_named(
    tx: &mut Transaction<'_>,
    storage: &Storage,
    key: &str,
    remove: impl AsyncFnOnce() -> laravel::Result<()>,
) -> laravel::Result<bool> {
    versions::hold_file(tx, key).await?;
    if any_in(tx, key).await? {
        return Ok(false);
    }
    if db::query!(tx, "DELETE FROM held_files WHERE storage_key = {key}")
        .delete()
        .await?
        > 0
    {
        storage.hold(key, false).await?;
    }
    remove().await?;
    Ok(true)
}

/// Whether a row of the company names `key`.
async fn any_in(tx: &mut Transaction<'_>, key: &str) -> laravel::Result<bool> {
    let named: Option<bool> = db::query!(
        tx,
        "SELECT EXISTS (SELECT 1 FROM original_files WHERE storage_key = {key})
             OR EXISTS (SELECT 1 FROM derived_files WHERE storage_key = {key})"
    )
    .scalar()
    .await?;
    // No answer is no permission to remove anything.
    Ok(named != Some(false))
}
