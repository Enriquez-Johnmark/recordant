//! `company:export`: a company's records, all of them, in a folder (W7.3,
//! D-033, D-181).
//!
//! For whoever operates the servers, on the worker: it alone has the keys of
//! the originals bucket. An admin of the company must have asked, and the
//! company's Activity log says who and why. How the folder reaches them is
//! settled with hosting (CT-08); until then it stays on an encrypted disk
//! and is deleted once handed over.

use std::path::PathBuf;

use laravel::console::{Console, command};
use laravel::db;
use laravel::str::Ulid;

use crate::export::{self, Exported};
use crate::storage::Storage;

/// Export every record of a company into an empty folder.
#[command("company:export")]
pub async fn run(
    /// The company's id.
    company: String,
    /// The folder to fill: empty, or not there yet.
    folder: String,
    /// The email address of the company's admin who asked for it.
    asked_by: String,
    /// Why, in one line. The company's admins read it in their Activity log.
    reason: String,
    console: &mut Console,
) -> laravel::Result<u8> {
    let name: Option<String> = db::query!(
        "SELECT name FROM console_companies() WHERE deleted_at IS NULL AND id = {company}"
    )
    .scalar()
    .await?;
    let (Some(name), Ok(id)) = (name, company.parse::<Ulid>()) else {
        console.error(format!("No company has the id {company}."));
        return Ok(1);
    };
    let config = laravel::config();
    let storage = config.section::<Storage>();
    let folder = PathBuf::from(folder);
    let Exported {
        documents,
        files,
        deleted,
        problems,
    } = match export::run(id, storage, &folder, &asked_by, &reason).await? {
        Ok(exported) => exported,
        Err(refusal) => {
            console.error(refusal.sentence());
            return Ok(1);
        }
    };
    console.line(format!(
        "{name} ({id}): {documents} Documents and {files} files, in {}.",
        folder.display()
    ));
    if !deleted.is_empty() {
        console.line(format!(
            "{} Versions were deleted for good meanwhile; the manifest names them.",
            deleted.len()
        ));
    }
    for problem in &problems {
        console.error(format!("{}: {}", problem.path, problem.problem));
    }
    if problems.is_empty() {
        console.success("Every file is the one that was accepted.");
        return Ok(0);
    }
    console.error(format!(
        "{} files are missing or different. The manifest says which: find out why before handing it over.",
        problems.len()
    ));
    Ok(1)
}
