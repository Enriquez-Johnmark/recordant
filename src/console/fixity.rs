//! Commands about the regular checks of stored files (W5.3, D-196). The
//! scheduler runs the first two (`super::schedule`).

use laravel::config::Section;
use laravel::console::{Console, command};
use laravel::db;
use laravel::str::Ulid;

use crate::alerts::{self, Alerts};
use crate::jobs::CheckFiles;
use crate::{fixity, viruses};

#[derive(db::FromRow)]
pub(super) struct Company {
    pub id: Ulid,
    pub name: String,
}

/// The company with this id, or every one; none when there is no such.
pub(super) async fn companies(id: Option<&str>) -> laravel::Result<Vec<Company>> {
    db::query!(
        "SELECT id, name FROM console_companies() WHERE deleted_at IS NULL AND ({id}::text IS NULL OR id = {id}) ORDER BY name, id"
    )
    .select_as::<Company>()
    .await
}

/// Have the worker check that stored files are still what was stored.
#[command("fixity:check")]
pub async fn check(
    /// The company's id; every company when left out.
    company: Option<String>,
    /// Check every file now, as after a restore of the storage.
    #[arg(long)]
    all: bool,
    console: &mut Console,
) -> laravel::Result<u8> {
    let companies = companies(company.as_deref()).await?;
    if let (Some(company), true) = (&company, companies.is_empty()) {
        console.error(format!("No company has the id {company}."));
        return Ok(1);
    }
    for company in &companies {
        CheckFiles {
            company_id: company.id,
            every: all,
            since: None,
            skipped: Vec::new(),
        }
        .dispatch()
        .await?;
    }
    console.success("Asked the worker to check the stored files.");
    Ok(0)
}

/// Tell us and a company's admins when a stored file is not what was stored or has a virus, and us when checks are late.
#[command("fixity:watch")]
pub async fn watch(to: Section<Alerts>) -> laravel::Result<u8> {
    let (mut failed, mut late, mut virus) = (false, false, false);
    for company in companies(None).await? {
        let report = fixity::report(company.id).await?;
        failed |= report.failed > 0;
        late |= report.late > 0;
        // One company's failure keeps no other from being told.
        if let Err(error) = fixity::tell(company.id, report.failed > 0).await {
            laravel::report(error);
        }
        let report = viruses::report(company.id).await?;
        virus |= report.infected > 0;
        late |= report.late > 0;
        if let Err(error) = viruses::tell(company.id).await {
            laravel::report(error);
        }
    }
    alerts::look_at_stored_files(&to.to, [failed, late, virus]).await?;
    Ok(0)
}

/// Say for each company how many stored files were checked in the last 90 days.
#[command("fixity:report")]
pub async fn report(
    /// The company's id; every company when left out.
    company: Option<String>,
    console: &mut Console,
) -> laravel::Result<u8> {
    let companies = companies(company.as_deref()).await?;
    if let (Some(company), true) = (&company, companies.is_empty()) {
        console.error(format!("No company has the id {company}."));
        return Ok(1);
    }
    let mut well = true;
    for company in companies {
        let is = fixity::report(company.id).await?;
        well &= is.late == 0 && is.failed == 0;
        console.line(format!(
            "{} ({}): {} files, {} not checked for more than {} days, {} new and not checked yet, {} not as they were stored. Oldest last check: {}.",
            company.name,
            company.id,
            is.files,
            is.late,
            fixity::DAYS,
            is.waiting,
            is.failed,
            is.oldest.as_deref().unwrap_or("none"),
        ));
    }
    Ok(u8::from(!well))
}
