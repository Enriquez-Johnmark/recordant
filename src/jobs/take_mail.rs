//! Runs on the worker every minute: the mail that was sent to companies'
//! addresses, which the mail service keeps in a bucket (W10.4, D-256). See
//! `src/scan_mail.rs`.

use laravel::config::Section;
use laravel::queue::{Queueable, job};

use crate::scan_mail::{self, ScanMail};
use crate::storage::Storage;

#[derive(Queueable)]
pub struct TakeMail {}

#[job(name = "mail.take", queue = "scan", tries = 1, timeout = 10.minutes())]
impl TakeMail {
    async fn handle(
        self,
        storage: Section<Storage>,
        settings: Section<ScanMail>,
    ) -> laravel::Result<()> {
        scan_mail::take(&storage, &settings).await
    }
}
