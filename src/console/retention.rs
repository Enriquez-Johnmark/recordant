//! `security:forget-old`: delete the rows of our Security log that are past
//! their 2 years (W5.5, D-062, D-168).
//!
//! The scheduler runs it every night (`super::schedule`); whoever operates
//! the servers may run it by hand. How long a row is kept is decided in the
//! database (0042), so nothing here can shorten it. It leaves a row of its
//! own when something went. The Activity log is never touched: it lives as
//! long as the client's account.

use laravel::console::{Console, command};

use crate::security::{self, Event};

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
