//! Runs on the worker: looks for codes and line items on the pages of a file
//! whose text was read (W14.5, D-218). See `src/findings.rs`.

use laravel::config::Section;
use laravel::queue::{Queueable, job};
use laravel::str::Ulid;

use crate::findings;
use crate::jobs::read_version::LATER;
use crate::storage::Storage;
use crate::tools::Tools;

#[derive(Queueable)]
pub struct LookAtPages {
    pub company_id: Ulid,
    pub version_id: Ulid,
}

impl LookAtPages {
    /// Send it to the queue the file was read in, `later` or now.
    ///
    /// # Errors
    ///
    /// Returns the queue's error.
    pub async fn send(self, later: bool) -> laravel::Result<()> {
        if later {
            self.dispatch().on_queue(LATER).await?;
        } else {
            self.dispatch().await?;
        }
        Ok(())
    }
}

#[job(
    name = "pages.look",
    queue = "read",
    tries = 3,
    backoff = [1.minutes(), 10.minutes()],
    timeout = 60.minutes(),
)]
impl LookAtPages {
    async fn handle(self, storage: Section<Storage>, tools: Section<Tools>) -> laravel::Result<()> {
        findings::look(&storage, &tools, (self.company_id, self.version_id)).await
    }
}
