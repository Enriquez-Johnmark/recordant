//! Runs on the worker, for one company at a time: reads stored files again
//! and compares each with its fingerprint (W5.3, D-061, D-196). See
//! `src/fixity.rs`.
//!
//! It works for a minute, then sends itself again behind whatever waits, so
//! a file someone is sending is never kept waiting for long.

use laravel::config::Section;
use laravel::queue::{Queueable, job};
use laravel::str::Ulid;
use sha2::{Digest, Sha256};

use crate::fixity::{self, File, Outcome, Which};
use crate::storage::{Storage, s3_error};
use crate::tenancy;

/// How long one turn takes, but for its last file.
const TURN: i64 = 60 * 1_000_000;

/// How long a run goes on, before the next night's begins.
const RUN: i64 = 20 * 60 * TURN;

/// This many files that cannot be read one after another are no trouble of
/// their own: storage does not answer.
pub(super) const TOO_MANY: usize = 5;

#[derive(Queueable)]
pub struct CheckFiles {
    pub company_id: Ulid,
    /// Every file and not only those that are due.
    pub every: bool,
    /// When the run began, in microseconds; none in its first turn.
    pub since: Option<i64>,
    /// Files this run could not read.
    pub skipped: Vec<String>,
}

#[job(name = "storage.check", queue = "scan", tries = 1, timeout = 30.minutes())]
impl CheckFiles {
    async fn handle(mut self, storage: Section<Storage>) -> laravel::Result<()> {
        let company = self.company_id;
        let began = fixity::now();
        let since = self.since.unwrap_or(began);
        let which = if self.every { Which::Every } else { Which::Due };
        // Those by chance once in each run, with what is due after them.
        let mut turn = if self.since.is_none() && !self.every {
            Which::ByChance
        } else {
            which
        };
        let mut unread = 0;
        loop {
            let files = tenancy::within_for_worker(company, async |tx| {
                fixity::next(tx, turn, since, &self.skipped).await
            })
            .await?;
            if files.is_empty() && turn == which {
                return Ok(());
            }
            turn = which;
            for file in files {
                match look(&storage, &file).await {
                    Ok(outcome) => {
                        unread = 0;
                        if outcome != Outcome::Sound {
                            tracing::error!(%company, key = %file.storage_key, outcome = outcome.name(), "A stored file is not what was stored");
                        }
                        fixity::record(company, &file, outcome, fixity::now()).await?;
                    }
                    Err(error) => {
                        unread += 1;
                        if unread == TOO_MANY {
                            return Err(error);
                        }
                        laravel::report(error);
                        self.skipped.push(file.storage_key);
                    }
                }
                match after(since, began, fixity::now()) {
                    Then::GoOn => {}
                    Then::LaterOn => {
                        self.since = Some(since);
                        self.dispatch().await?;
                        return Ok(());
                    }
                    Then::Stop => return Ok(()),
                }
            }
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Then {
    GoOn,
    /// In another turn, behind what waits.
    LaterOn,
    /// The next night goes on with what waited longest.
    Stop,
}

/// What a turn that `began` then does next, in a run that began at `since`.
pub(super) fn after(since: i64, began: i64, now: i64) -> Then {
    if now - since > RUN {
        Then::Stop
    } else if now - began > TURN {
        Then::LaterOn
    } else {
        Then::GoOn
    }
}

/// Read `file` in storage and compare it with its fingerprint.
async fn look(storage: &Storage, file: &File) -> laravel::Result<Outcome> {
    let Some(mut body) = storage.original(&file.storage_key).await? else {
        return Ok(Outcome::Missing);
    };
    let mut hash = Sha256::new();
    while let Some(bytes) = body.next().await {
        hash.update(&bytes.map_err(s3_error)?);
    }
    Ok(if hex::encode(hash.finalize()) == file.sha256 {
        Outcome::Sound
    } else {
        Outcome::Changed
    })
}

#[cfg(test)]
mod tests {
    use super::{Then, after};

    const MINUTE: i64 = 60_000_000;

    #[test]
    fn a_turn_takes_a_minute_and_a_run_twenty_hours() {
        assert_eq!(after(0, 0, MINUTE), Then::GoOn);
        assert_eq!(after(0, 0, MINUTE + 1), Then::LaterOn);
        let hours = 20 * 60 * MINUTE;
        assert_eq!(after(0, hours - MINUTE, hours), Then::GoOn);
        assert_eq!(after(0, hours, hours + 1), Then::Stop);
        assert_eq!(after(5, hours, hours + 5), Then::GoOn);
    }
}
