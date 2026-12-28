//! `holds:lock`: have the worker keep in storage what is on legal hold, and
//! let go of what no longer is (W11.2, D-235). The scheduler runs it
//! (`super::schedule`), for what was filed or added since a hold was placed.

use laravel::console::{Console, command};
use laravel::db;
use laravel::str::Ulid;

use crate::jobs::HoldFiles;

/// Have the worker lock in storage what is on legal hold, and unlock the rest.
#[command("holds:lock")]
pub async fn lock(
    /// The company's id; every company when left out.
    company: Option<String>,
    /// Tell storage of every file again, as after a restore from backup.
    #[arg(long)]
    again: bool,
    console: &mut Console,
) -> laravel::Result<u8> {
    let companies = db::query!(
        "SELECT c.id FROM console_companies() c
         WHERE c.deleted_at IS NULL AND ({company}::text IS NULL OR c.id = {company})
           AND ({again} OR c.id IN (SELECT w.company_id FROM console_files_to_hold() w))"
    )
    .select()
    .await?;
    for company in &companies {
        HoldFiles {
            again,
            ..HoldFiles::of(company.try_get::<Ulid>("id")?)
        }
        .dispatch()
        .await?;
    }
    console.success(match companies.len() {
        0 => "Storage has what it should.".to_owned(),
        1 => "Asked the worker to look at the files of 1 company.".to_owned(),
        many => format!("Asked the worker to look at the files of {many} companies."),
    });
    Ok(0)
}
