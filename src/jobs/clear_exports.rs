//! Runs on the worker: removes the files of a company's exports that were
//! withdrawn (W9.6, D-212). The web server, which made them, may not remove
//! any.

use laravel::config::Section;
use laravel::db;
use laravel::queue::{Queueable, job};
use laravel::str::Ulid;

use crate::storage::Storage;
use crate::tenancy;

#[derive(Queueable)]
pub struct ClearExports {
    pub company_id: Ulid,
}

#[derive(db::FromRow)]
struct Withdrawn {
    storage_key: String,
}

#[job(
    name = "export.clear",
    queue = "scan",
    tries = 5,
    backoff = [10.seconds(), 1.minutes(), 10.minutes()],
)]
impl ClearExports {
    async fn handle(self, storage: Section<Storage>) -> laravel::Result<()> {
        let company = self.company_id;
        // Each is in the company's own folder: the database refuses others.
        let keys = tenancy::within_for_worker(company, async |tx| {
            db::query!(
                tx,
                "SELECT storage_key FROM company_exports
                 WHERE state = 'withdrawn' AND storage_key IS NOT NULL"
            )
            .select_as::<Withdrawn>()
            .await
        })
        .await?;
        for Withdrawn { storage_key: key } in keys {
            storage.drop_export(&key).await?;
        }
        Ok(())
    }
}
