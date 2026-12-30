//! Runs on the worker, for one company at a time: shows stored files to the
//! virus scanner again (W16.8, D-257). See `src/viruses.rs`.
//!
//! It waits behind what people send and what an import brings, works for a
//! minute and then sends itself again, as the checks of stored files do
//! (`check_files.rs`).

use laravel::config::Section;
use laravel::queue::{Queueable, job};
use laravel::str::Ulid;

use super::check_files::{TOO_MANY, Then, after};
use crate::antivirus::{self, Antivirus, Verdict};
use crate::storage::Storage;
use crate::viruses::{self, File};
use crate::{fixity, reading, tenancy};

#[derive(Queueable)]
pub struct ScanStored {
    pub company_id: Ulid,
    /// Every file and not only those that are due.
    pub every: bool,
    /// When the run began, in microseconds; none in its first turn.
    pub since: Option<i64>,
    /// Files this run could not read.
    pub skipped: Vec<String>,
}

#[job(name = "storage.scan", queue = "scan-later", tries = 1, timeout = 30.minutes())]
impl ScanStored {
    async fn handle(
        mut self,
        storage: Section<Storage>,
        antivirus: Section<Antivirus>,
    ) -> laravel::Result<()> {
        // With no scanner, or old signatures, nothing is learnt: the next
        // night goes on, and we are told that it is so (`alerts.rs`).
        if let Err(error) = antivirus::ready(&antivirus).await {
            tracing::warn!(%error, "Stored files are not shown to the virus scanner tonight");
            return Ok(());
        }
        let company = self.company_id;
        let began = fixity::now();
        let since = self.since.unwrap_or(began);
        let mut failed = 0;
        loop {
            let files = tenancy::within_for_worker(company, async |tx| {
                viruses::next(tx, self.every, since, &self.skipped).await
            })
            .await?;
            if files.is_empty() {
                return Ok(());
            }
            for file in files {
                match look(&storage, &antivirus, &file).await {
                    Ok(Some(said)) => {
                        failed = 0;
                        match &said {
                            Verdict::Clean => {}
                            Verdict::Infected(virus) => {
                                tracing::error!(%company, key = %file.storage_key, virus, "A virus is in a stored file");
                            }
                            Verdict::Unfinished => {
                                tracing::warn!(%company, key = %file.storage_key, "The virus scanner could not look at all of a stored file");
                            }
                        }
                        viruses::record(company, &file, &said, fixity::now()).await?;
                    }
                    // Changed or gone: the regular checks tell whoever must
                    // know (W5.3).
                    Ok(None) => self.skipped.push(file.storage_key),
                    Err(error) => {
                        failed += 1;
                        if failed == TOO_MANY {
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

/// What the scanner says of `file`; none when it is not what was stored.
async fn look(
    storage: &Storage,
    antivirus: &Antivirus,
    file: &File,
) -> laravel::Result<Option<Verdict>> {
    let place = tempfile::tempdir()?;
    let copy = place.path().join("file");
    let stored = (
        file.storage_key.as_str(),
        file.sha256.as_str(),
        file.unlocked,
    );
    if !reading::fetch_readable(storage, stored, &copy).await? {
        return Ok(None);
    }
    antivirus::scan(antivirus, &copy).await.map(Some)
}
