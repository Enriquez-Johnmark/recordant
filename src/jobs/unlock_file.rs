//! Runs on the worker: makes a copy without the password of a file someone
//! gave the password of, or takes it away again (W14.7, D-219). See
//! `src/unlocking.rs`. The job says which file, and never the password.

use laravel::config::Section;
use laravel::queue::{Queueable, job};
use laravel::str::Ulid;

use crate::antivirus::Antivirus;
use crate::storage::Storage;
use crate::tools::Tools;
use crate::unlocking::{self, Sealing};

#[derive(Queueable)]
pub struct UnlockFile {
    pub company_id: Ulid,
    pub version_id: Ulid,
}

#[job(
    name = "file.unlock",
    queue = "read",
    tries = 5,
    backoff = [10.seconds(), 1.minutes(), 10.minutes()],
    timeout = 30.minutes(),
)]
impl UnlockFile {
    async fn handle(
        self,
        storage: Section<Storage>,
        tools: Section<Tools>,
        antivirus: Section<Antivirus>,
        sealing: Section<Sealing>,
    ) -> laravel::Result<()> {
        let with = (&*storage, &*tools, &*antivirus, &*sealing);
        unlocking::work(with, (self.company_id, self.version_id)).await
    }

    async fn failed(self, _error: &laravel::Error) -> laravel::Result<()> {
        unlocking::give_up(self.company_id, self.version_id).await
    }
}
