//! Runs on the worker: reads the text of a Version's file, for search (W4.1,
//! D-201). See `src/reading.rs`.
//!
//! In a queue of its own behind the checks of files people are sending. A
//! long file is read in turns, each behind whatever waits.

use std::time::Duration;

use laravel::config::Section;
use laravel::queue::{Queueable, job};
use laravel::str::Ulid;

use crate::fact_proposals;
use crate::jobs::LookAtPages;
use crate::reading::{self, Turn};
use crate::storage::Storage;
use crate::tenancy;
use crate::tools::Tools;

#[derive(Queueable)]
pub struct ReadVersion {
    pub company_id: Ulid,
    pub version_id: Ulid,
    /// Behind the files that people send now (D-203): what the night finds,
    /// what is read again for all, and what a bulk import brings (W15.4).
    pub later: bool,
}

/// The queue of those that can wait. The worker empties `read` first.
pub const LATER: &str = "read-later";

impl ReadVersion {
    /// Send it to the queue it belongs in.
    ///
    /// # Errors
    ///
    /// Returns the queue's error.
    pub async fn send(self) -> laravel::Result<()> {
        if self.later {
            self.dispatch().on_queue(LATER).await?;
        } else {
            self.dispatch().await?;
        }
        Ok(())
    }
}

#[job(
    name = "text.read",
    queue = "read",
    tries = 5,
    backoff = [1.minutes(), 10.minutes(), 1.hours()],
    timeout = 60.minutes(),
)]
impl ReadVersion {
    async fn handle(self, storage: Section<Storage>, tools: Section<Tools>) -> laravel::Result<()> {
        let of = (self.company_id, self.version_id);
        let turn = Duration::from_secs(tools.reading_seconds);
        match reading::read(&storage, &tools, of, turn).await? {
            // For codes and line items (W14.5): it knows whether there is
            // something to look at.
            Turn::Over => {
                // Facts may wait for it (W14.14).
                if let Err(error) = fact_proposals::text_is_there(of.0, of.1).await {
                    laravel::report(error);
                }
                let look = LookAtPages {
                    company_id: self.company_id,
                    version_id: self.version_id,
                };
                look.send(self.later).await
            }
            Turn::More => self.send().await,
        }
    }
}

/// Every night: sends the Versions of a company that nobody read.
#[derive(Queueable)]
pub struct ReadMissing {
    pub company_id: Ulid,
    /// Those that were read too, because the reader became better.
    pub again: bool,
}

#[job(name = "text.missing", queue = "read-later", tries = 1, timeout = 10.minutes())]
impl ReadMissing {
    async fn handle(self) -> laravel::Result<()> {
        let company_id = self.company_id;
        if self.again {
            reading::read_all_again(company_id).await?;
        }
        for version_id in reading::unread(company_id).await? {
            ReadVersion {
                company_id,
                version_id,
                later: true,
            }
            .send()
            .await?;
        }
        // Those read before we looked for codes and line items, or whose job
        // was lost (W14.5).
        let missed =
            tenancy::within_for_worker(company_id, async |tx| reading::to_look_at(tx, None).await);
        for one in missed.await? {
            let look = LookAtPages {
                company_id,
                version_id: one.version_id,
            };
            look.send(true).await?;
        }
        Ok(())
    }
}
