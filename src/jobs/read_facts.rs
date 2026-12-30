//! Runs on the worker: asks AI for the Facts an Official Version says
//! (W14.14, D-263). See `src/fact_proposals.rs`.

use laravel::config::Section;
use laravel::queue::{Queueable, job};
use laravel::str::Ulid;

use crate::ai::Ai;
use crate::fact_proposals;

#[derive(Queueable)]
pub struct ReadFacts {
    pub company_id: Ulid,
    pub version_id: Ulid,
}

// Someone waits for it, so it does not try for long; each time is counted.
#[job(
    name = "facts.propose",
    queue = "ai",
    tries = 3,
    backoff = [10.seconds(), 1.minutes()],
    timeout = 4.minutes(),
)]
impl ReadFacts {
    async fn handle(self, ai: Section<Ai>) -> laravel::Result<()> {
        fact_proposals::work(&ai, (self.company_id, self.version_id)).await
    }

    async fn failed(self, _error: &laravel::Error) -> laravel::Result<()> {
        fact_proposals::give_up((self.company_id, self.version_id)).await
    }
}
