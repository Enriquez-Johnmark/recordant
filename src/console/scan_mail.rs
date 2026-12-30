//! Commands of scan-to-email (W10.4, D-256), run by the scheduler.

use laravel::config::Section;
use laravel::console::command;
use laravel::db;
use laravel::str::Ulid;

use crate::jobs::TakeMail;
use crate::scan_mail::{self, ScanMail};

/// Have the scan worker look at the mail that arrived, and tell admins what is held.
#[command("mail:take")]
pub async fn take(settings: Section<ScanMail>) -> laravel::Result<u8> {
    if settings.domain().is_none() {
        return Ok(0);
    }
    TakeMail {}.dispatch().await?;
    for (company,) in db::query!("SELECT id FROM console_companies()")
        .select_as::<(Ulid,)>()
        .await?
    {
        // One company's failure keeps no other from being told.
        if let Err(error) = scan_mail::tell(company).await {
            laravel::report(error);
        }
    }
    Ok(0)
}
