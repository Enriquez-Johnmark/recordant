//! `text:catch-up`: have the worker read the text of files that nobody read
//! yet (W4.1, D-201): those from before there was a reader, and those whose
//! job was lost. The scheduler runs it every night (`super::schedule`).

use laravel::console::{Console, command};
use laravel::db;
use laravel::str::Ulid;

use crate::jobs::ReadMissing;

/// Have the worker read the text of files that were not read yet.
#[command("text:catch-up")]
pub async fn catch_up(
    /// The company's id; every company when left out.
    company: Option<String>,
    /// Read again what was read, after the reader became better.
    #[arg(long)]
    again: bool,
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
        ReadMissing {
            company_id: company.try_get::<Ulid>("id")?,
            again,
        }
        .dispatch()
        .await?;
    }
    console.success("Asked the worker to read the files nobody read yet.");
    Ok(0)
}
