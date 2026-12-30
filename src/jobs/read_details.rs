//! Runs on the worker: asks AI for the details of an item in the Inbox
//! (W14.2, D-262). See `src/proposals.rs`.

use laravel::config::Section;
use laravel::queue::{Queueable, job};
use laravel::str::Ulid;

use crate::ai::Ai;
use crate::proposals;

#[derive(Queueable)]
pub struct ReadDetails {
    pub company_id: Ulid,
    pub version_id: Ulid,
}

// Someone waits for it, so it does not try for long; each time is counted.
#[job(
    name = "details.read",
    queue = "ai",
    tries = 3,
    backoff = [10.seconds(), 1.minutes()],
    timeout = 4.minutes(),
)]
impl ReadDetails {
    async fn handle(self, ai: Section<Ai>) -> laravel::Result<()> {
        proposals::work(&ai, (self.company_id, self.version_id)).await
    }

    async fn failed(self, _error: &laravel::Error) -> laravel::Result<()> {
        proposals::give_up((self.company_id, self.version_id)).await
    }
}
