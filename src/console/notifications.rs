//! `notifications:send`: the emails of W10.5 (D-228). The scheduler runs it
//! every minute for who wants them at once, and every morning with `--daily`
//! (`super::schedule`).

use laravel::console::command;
use laravel::db;

use crate::notifications::{self, Emails};

/// Send the emails about new notifications.
#[command("notifications:send")]
pub async fn send(
    /// To those who want one a day, and remove what is too old to show.
    #[arg(long)]
    daily: bool,
) -> laravel::Result<u8> {
    if !daily {
        notifications::send(Emails::AtOnce).await?;
        return Ok(0);
    }
    notifications::send(Emails::Daily).await?;
    let companies = db::query!("SELECT id FROM console_companies() WHERE deleted_at IS NULL")
        .select()
        .await?;
    for company in companies {
        notifications::forget_old(company.try_get("id")?).await?;
    }
    Ok(0)
}
