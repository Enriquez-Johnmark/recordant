//! `notifications:send`: the emails of W10.5 (D-228). The scheduler runs it
//! every minute for who wants them at once, and every morning with `--daily`,
//! which first writes the reminders of W10.2 (D-229). See `super::schedule`.

use laravel::console::command;
use laravel::db;

use crate::notifications::{self, Emails};
use crate::{details, reminders, requests};

/// Send the emails about new notifications.
#[command("notifications:send")]
pub async fn send(
    /// Remind of what is due (W10.2), send to those who want one a day, and
    /// remove what is too old to show.
    #[arg(long)]
    daily: bool,
) -> laravel::Result<u8> {
    if !daily {
        notifications::send(Emails::AtOnce).await?;
        return Ok(0);
    }
    let today = details::today()?;
    let companies = db::query!("SELECT id FROM console_companies() WHERE deleted_at IS NULL")
        .select()
        .await?;
    for company in companies {
        let company = company.try_get("id")?;
        notifications::forget_old(company).await?;
        // One company's trouble keeps no other from being reminded; its own
        // are made up for the next morning.
        if let Err(error) = reminders::send(company, today).await {
            laravel::report(error);
        }
        if let Err(error) = requests::remind(company, today).await {
            laravel::report(error);
        }
    }
    notifications::send(Emails::Daily).await?;
    Ok(0)
}
