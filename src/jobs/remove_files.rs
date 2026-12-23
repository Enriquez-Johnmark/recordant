//! Runs on the worker, which alone holds the documents bucket's keys (D-122).
//!
//! After a permanent delete (W2.10, D-155) has removed the rows, this removes
//! the Original and Derived files they named: row before object (D-075). A
//! file another Version of the company still names stays. A failed attempt is
//! tried again and reported; the rows never come back.

use laravel::config::Section;
use laravel::db;
use laravel::queue::{Queueable, job};
use laravel::str::Ulid;

use crate::storage::Storage;
use crate::{tenancy, versions};

#[derive(Queueable)]
pub struct RemoveFiles {
    pub company_id: Ulid,
    /// The storage keys the deleted rows named.
    pub keys: Vec<String>,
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
        for key in &self.keys {
            // Every key starts with its company (W3.1 keeps this, D-075), so
            // a job can never remove another company's file.
            if !key.starts_with(&format!("{company}/")) {
                return Err(laravel::Error::msg(
                    "a file to remove is not this company's",
                ));
            }
            tenancy::within_for_worker(company, async |tx| {
                versions::hold_file(tx, key).await?;
                let named: Option<bool> = db::query!(
                    tx,
                    "SELECT EXISTS (SELECT 1 FROM original_files WHERE storage_key = {key})
                         OR EXISTS (SELECT 1 FROM derived_files WHERE storage_key = {key})"
                )
                .scalar()
                .await?;
                if named == Some(false) {
                    storage.remove(key).await?;
                }
                Ok(())
            })
            .await?;
        }
        Ok(())
    }
}
