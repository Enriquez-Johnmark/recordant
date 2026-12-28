//! `company:delete`: delete every record of a company that has left, and
//! write its certificate (W7.3, D-200).
//!
//! For whoever operates the servers, on the worker, which alone has the keys
//! of the files, with the web app's database login, as for `company:export`.
//! `docs/planning/EXIT-PROCEDURE.md` has the steps around it.
//!
//! `company:watch`: tell us when that is late. The scheduler runs it.

use std::fs::OpenOptions;
use std::io::Write;

use laravel::config::Section;
use laravel::console::{Console, command};
use laravel::db;
use laravel::str::Ulid;

use crate::alerts::{self, Alerts};
use crate::leaving::{self, Confirmed};
use crate::storage::Storage;

/// Delete a company that has left, for good: every record and every file.
#[command("company:delete")]
pub async fn delete(
    /// The company's id.
    company: String,
    /// Its name, exactly as the staff console shows it.
    name: String,
    /// The file to write its certificate of deletion to. It cannot be there yet.
    certificate: String,
    /// The company does not want an export.
    #[arg(long)]
    without_export: bool,
    /// The company knows that what is on legal hold is deleted too.
    #[arg(long)]
    despite_holds: bool,
    storage: Section<Storage>,
    console: &mut Console,
) -> laravel::Result<u8> {
    let found: Option<String> =
        db::query!("SELECT id FROM console_companies() WHERE id = {company} AND name = {name}")
            .scalar()
            .await?;
    let Some(id) = found.and_then(|id| id.parse::<Ulid>().ok()) else {
        console.error(format!(
            "No company has the id {company} and is called \"{name}\"."
        ));
        return Ok(1);
    };
    // Before anything is deleted, so that a certificate can be written.
    let mut file = match OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&certificate)
    {
        Ok(file) => file,
        Err(error) => {
            console.error(format!("{certificate} cannot be written: {error}."));
            return Ok(1);
        }
    };
    let confirmed = Confirmed {
        without_export,
        despite_holds,
    };
    let deleted = leaving::delete(id, &storage, confirmed).await;
    let refused = match deleted {
        Ok(Ok(deleted)) => {
            file.write_all(leaving::certificate(&deleted)?.as_bytes())?;
            file.sync_all()?;
            console.success(format!(
                "{name} ({id}) is deleted. Its certificate is in {certificate}."
            ));
            return Ok(0);
        }
        Ok(Err(refusal)) => Ok(refusal.sentence()),
        Err(error) => Err(error),
    };
    // No certificate without the delete.
    std::fs::remove_file(&certificate)?;
    console.error(refused?);
    Ok(1)
}

/// Tell us when a company that left should have been deleted by now.
#[command("company:watch")]
pub async fn watch(to: Section<Alerts>) -> laravel::Result<u8> {
    alerts::look_at_who_left(&to.to).await?;
    Ok(0)
}
