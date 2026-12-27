//! `storage:sweep`: have the worker look for files in storage that no
//! Version names (W3.1, D-188).
//!
//! The scheduler runs it every night (`super::schedule`). It only sends the
//! work: one job for each company, for the worker, which alone may see the
//! originals bucket. What was found and removed is in the worker's log.
//! After a restore of the database run it by hand with `--report-only`,
//! before the scheduler is started again.

use laravel::console::{Console, command};
use laravel::db;
use laravel::str::Ulid;

use crate::jobs::SweepStorage;

/// Remove files from storage that no Version names and that are older than 7 days.
#[command("storage:sweep")]
pub async fn sweep(
    /// The company's id; every company when left out.
    company: Option<String>,
    /// Write to the worker's log what would be removed, and remove nothing.
    #[arg(long)]
    report_only: bool,
    console: &mut Console,
) -> laravel::Result<u8> {
    let companies = db::query!(
        "SELECT id FROM console_companies() WHERE deleted_at IS NULL AND ({company}::text IS NULL OR id = {company})"
    )
    .select()
    .await?;
    if let (Some(company), true) = (&company, companies.is_empty()) {
        console.error(format!("No company has the id {company}."));
        return Ok(1);
    }
    for company in &companies {
        SweepStorage {
            company_id: company.try_get::<Ulid>("id")?,
            report_only,
        }
        .dispatch()
        .await?;
    }
    console.success(match companies.len() {
        1 => "Asked the worker to look through the storage of 1 company.".to_owned(),
        many => format!("Asked the worker to look through the storage of {many} companies."),
    });
    Ok(0)
}
