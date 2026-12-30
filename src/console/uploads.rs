//! Commands about uploads on their way in (W3.3, D-193). The scheduler runs
//! the first three (`super::schedule`).

use laravel::config::Section;
use laravel::console::{Console, command};
use laravel::db;
use laravel::str::Ulid;

use crate::alerts::{self, Alerts};
use crate::jobs::{AskScanner, ClearQuarantine};
use crate::{quarantine, scan_mail, trash, unlocking, upload_links};

async fn companies() -> laravel::Result<Vec<Ulid>> {
    db::query!("SELECT id FROM console_companies()")
        .select()
        .await?
        .iter()
        .map(|company| company.try_get("id"))
        .collect()
}

/// Tell people about viruses found, and us when files wait too long or the scanner is in trouble.
#[command("uploads:watch")]
pub async fn watch(alerts: Section<Alerts>) -> laravel::Result<u8> {
    let companies = companies().await?;
    for &company in &companies {
        // One company's failure keeps no other from being told.
        if let Err(error) = quarantine::tell_of_viruses(company).await {
            laravel::report(error);
        }
        if let Err(error) = unlocking::tell_of_viruses(company).await {
            laravel::report(error);
        }
    }
    alerts::look(&alerts.to, &companies).await?;
    Ok(0)
}

/// Have the scan worker ask the virus scanner how it is.
#[command("scanner:ask")]
pub async fn ask_scanner() -> laravel::Result<u8> {
    AskScanner {}.dispatch().await?;
    Ok(0)
}

/// Remove what does not stay in quarantine, by the scan worker, what was taken out of an Inbox 30 days ago, emails held for 30 days, and the names on upload links and emails nobody needs.
#[command("uploads:clear")]
pub async fn clear(console: &mut Console) -> laravel::Result<u8> {
    let mut gone = 0;
    for company_id in companies().await? {
        ClearQuarantine { company_id }.dispatch().await?;
        match trash::clear_put_aside(company_id).await {
            Ok(deleted) => gone += deleted,
            // One company's failure keeps no other from being cleared.
            Err(error) => laravel::report(error),
        }
        if let Err(error) = upload_links::forget(company_id).await {
            laravel::report(error);
        }
        if let Err(error) = scan_mail::forget(company_id).await {
            laravel::report(error);
        }
    }
    console.success(format!(
        "Asked the worker to clear what does not stay in quarantine. Out of the Inbox for 30 days and deleted: {gone}."
    ));
    Ok(0)
}

/// Let through a file that the scanner takes for a virus, after checking that it is none.
#[command("upload:release")]
pub async fn release(
    /// The company's id.
    company: Ulid,
    /// The upload's id, which the company's Activity log has.
    upload: Ulid,
    /// Why it is safe. The company's Activity log says it.
    #[arg(long)]
    reason: String,
    console: &mut Console,
) -> laravel::Result<u8> {
    let reason = reason.trim();
    if reason.is_empty() || reason.chars().count() > 500 {
        console.error("Give a reason of at most 500 characters.");
        return Ok(1);
    }
    if !quarantine::release(company, upload, reason).await? {
        console.error(
            "That company has no such file with a virus, or it is more than 30 days old and gone.",
        );
        return Ok(1);
    }
    console
        .success("The file is checked again and let through. The company's Activity log says so.");
    Ok(0)
}
