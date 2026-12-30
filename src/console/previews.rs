//! `previews:make`: have the worker make what is shown of the files that have
//! nothing yet, or not all of it (W3.6, D-192).
//!
//! Each file is asked for once it is accepted. The scheduler runs this every
//! night (`super::schedule`) for those where that failed, and it is how files
//! that were here before get theirs.

use laravel::console::{Console, command};
use laravel::db;
use laravel::str::Ulid;

use crate::jobs::MakePictures;
use crate::previews::MOST_PAGES;
use crate::tenancy;

/// Make the pictures of files that have none yet, or not all of them.
#[command("previews:make")]
pub async fn make(
    /// The company's id; every company when left out.
    company: Option<String>,
    /// Try the files again that could not be shown, as after a new version of
    /// the file tools.
    #[arg(long)]
    again: bool,
    console: &mut Console,
) -> laravel::Result<u8> {
    let companies = db::query!(
        "SELECT id, leaving_at IS NOT NULL OR deleted_at IS NOT NULL AS done FROM console_companies()
         WHERE {company}::text IS NULL OR id = {company}"
    )
    .select()
    .await?;
    if let (Some(company), true) = (&company, companies.is_empty()) {
        console.error(format!("No company has the id {company}."));
        return Ok(1);
    }
    let mut asked = 0;
    for company in &companies {
        // The files of one that is leaving are as they are (D-200).
        if company.try_get("done")? {
            continue;
        }
        let company_id = company.try_get::<Ulid>("id")?;
        for version_id in unfinished(company_id, again).await? {
            MakePictures {
                company_id,
                version_id,
                again,
                later: true,
            }
            .send()
            .await?;
            asked += 1;
        }
    }
    console.success(format!(
        "Asked the worker for the pictures of {asked} {}.",
        if asked == 1 { "file" } else { "files" }
    ));
    Ok(0)
}

/// The Versions of `company` with pages still to come. A file that has just
/// arrived is left to the job it already has, and nothing is made of one that
/// nobody could look into (D-193) or that is damaged (D-196).
async fn unfinished(company: Ulid, again: bool) -> laravel::Result<Vec<Ulid>> {
    let most = MOST_PAGES.cast_signed();
    let since = laravel::now().timestamp().as_second() - 60 * 60;
    tenancy::within(company, async |tx| {
        db::query!(
            tx,
            "SELECT v.id FROM versions v
             JOIN original_files o ON o.company_id = v.company_id AND o.version_id = v.id
             LEFT JOIN previews p ON p.company_id = v.company_id AND p.version_id = v.id
             WHERE v.created_at < to_timestamp({since})
               AND file_is_sound(v.company_id, v.id)
               AND virus_in_file(v.company_id, v.id) IS NULL
               AND (o.unchecked IS NULL OR EXISTS (
                   SELECT FROM unlockings u
                   WHERE u.company_id = v.company_id AND u.version_id = v.id AND u.state = 'ready'))
               AND CASE WHEN p.problem IS NOT NULL THEN {again}
                        ELSE p.ready IS NULL OR p.ready < least(p.pages, {most}) END
             ORDER BY v.id"
        )
        .select()
        .await?
        .iter()
        .map(|row| row.try_get("id"))
        .collect()
    })
    .await
}
