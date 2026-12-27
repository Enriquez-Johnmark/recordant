//! Makes the export a company's admin asked for (W9.6, D-212), on the web
//! server: see `src/exports.rs`. One at a time; one that was interrupted, as
//! when the app is updated, begins again.

use laravel::config::Section;
use laravel::queue::{Queueable, job};
use laravel::str::Ulid;

use crate::exports;
use crate::storage::Storage;

#[derive(Queueable)]
pub struct MakeExport {
    pub company_id: Ulid,
    pub export: Ulid,
}

#[job(
    name = "export.make",
    queue = "export",
    tries = 3,
    backoff = [1.minutes(), 10.minutes()],
    timeout = 12.hours(),
)]
impl MakeExport {
    async fn handle(self, storage: Section<Storage>) -> laravel::Result<()> {
        exports::make(self.company_id, self.export, &storage).await
    }

    async fn failed(self, _error: &laravel::Error) -> laravel::Result<()> {
        exports::give_up(self.company_id, self.export).await
    }
}
