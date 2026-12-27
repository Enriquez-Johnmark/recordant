//! Runs on the worker: reads the text of a Version's file, for search (W4.1,
//! D-201). See `src/reading.rs`.
//!
//! In a queue of its own behind the checks of files people are sending. A
//! long file is read in turns, each behind whatever waits.

use std::time::Duration;

use laravel::config::Section;
use laravel::queue::{Queueable, job};
use laravel::str::Ulid;

use crate::reading::{self, Turn};
use crate::storage::Storage;
use crate::tools::Tools;

#[derive(Queueable)]
pub struct ReadVersion {
    pub company_id: Ulid,
    pub version_id: Ulid,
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
            Turn::Over => Ok(()),
            Turn::More => self.dispatch().await.map(|_| ()),
        }
    }
}

/// Every night: sends the Versions of a company that nobody read.
#[derive(Queueable)]
pub struct ReadMissing {
    pub company_id: Ulid,
}

#[job(name = "text.missing", queue = "read", tries = 1, timeout = 10.minutes())]
impl ReadMissing {
    async fn handle(self) -> laravel::Result<()> {
        let company_id = self.company_id;
        for version_id in reading::unread(company_id).await? {
            ReadVersion {
                company_id,
                version_id,
            }
            .dispatch()
            .await?;
        }
        Ok(())
    }
}
