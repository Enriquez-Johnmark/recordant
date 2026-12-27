//! `security:copy`: keep a copy of our Security log outside the database
//! (W5.5, D-102, D-198). The scheduler runs it every minute.
//!
//! `security:forget-old`: delete the rows of our Security log that are past
//! their 2 years (W5.5, D-062, D-168).
//!
//! The scheduler runs it every night (`super::schedule`); whoever operates
//! the servers may run it by hand. How long a row is kept is decided in the
//! database (0042), so nothing here can shorten it. It leaves a row of its
//! own when something went. The Activity log is never touched: it lives as
//! long as the client's account.

use laravel::config::Section;
use laravel::console::{Console, command};

use crate::alerts::{self, Alerts};
use crate::security::{self, Event};
use crate::storage::Storage;

/// Delete the Security log rows that are older than 2 years.
#[command("security:forget-old")]
pub async fn forget_old(console: &mut Console) -> laravel::Result<()> {
    let gone = security::forget_old().await?;
    if gone > 0 {
        security::record(Event::OldRowsForgotten).await?;
        tracing::info!(rows = gone, "Deleted Security log rows older than 2 years");
    }
    console.line(match gone {
        0 => "Nothing in the Security log is older than 2 years.".to_owned(),
        1 => "Deleted 1 Security log row older than 2 years.".to_owned(),
        gone => format!("Deleted {gone} Security log rows older than 2 years."),
    });
    Ok(())
}

/// Copy the new rows of the Security log to storage outside the database.
#[command("security:copy")]
pub async fn copy(
    storage: Section<Storage>,
    to: Section<Alerts>,
    console: &mut Console,
) -> laravel::Result<u8> {
    let copied = security::copy_outside(&storage).await;
    alerts::look_at_the_security_log(&to.to).await?;
    match copied {
        Ok(copied) => {
            console.line(format!("Rows of the Security log copied: {copied}."));
            Ok(0)
        }
        Err(error) => {
            console.error(format!("The Security log was not copied: {error:#}."));
            laravel::report(error);
            Ok(1)
        }
    }
}
