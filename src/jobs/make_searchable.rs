//! Runs on the worker: makes the searchable copy that someone asked for
//! (W9.5, D-213). See `src/searchable.rs`.
//!
//! In the queue of the files that are read: a page takes far less than
//! reading it did.

use laravel::config::Section;
use laravel::queue::{Queueable, job};
use laravel::str::Ulid;

use crate::searchable;
use crate::storage::Storage;
use crate::tools::Tools;

#[derive(Queueable)]
pub struct MakeSearchable {
    pub company_id: Ulid,
    pub version_id: Ulid,
}

#[job(
    name = "searchable.make",
    queue = "read",
    tries = 3,
    backoff = [10.seconds(), 1.minutes()],
    timeout = 60.minutes(),
)]
impl MakeSearchable {
    async fn handle(self, storage: Section<Storage>, tools: Section<Tools>) -> laravel::Result<()> {
        searchable::make(&storage, &tools, (self.company_id, self.version_id)).await
    }

    async fn failed(self, _error: &laravel::Error) -> laravel::Result<()> {
        searchable::give_up(self.company_id, self.version_id).await
    }
}
