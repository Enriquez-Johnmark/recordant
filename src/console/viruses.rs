//! Commands about viruses in stored files (W16.8, D-257). The scheduler runs
//! the first every night (`super::schedule`); `fixity:watch` tells people.

use laravel::console::{Console, command};

use super::fixity::companies;
use crate::jobs::ScanStored;
use crate::viruses;

/// Have the worker show stored files to the virus scanner again.
#[command("viruses:check")]
pub async fn check(
    /// The company's id; every company when left out.
    company: Option<String>,
    /// Show every file now, and not only those that are due.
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
        ScanStored {
            company_id: company.id,
            every: all,
            since: None,
            skipped: Vec::new(),
        }
        .dispatch()
        .await?;
    }
    console.success("Asked the worker to show the stored files to the virus scanner again.");
    Ok(0)
}

/// Say for each company in how many stored files a virus was found.
#[command("viruses:report")]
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
        let is = viruses::report(company.id).await?;
        well &= is.infected == 0 && is.late == 0;
        console.line(format!(
            "{} ({}): {} files with a virus, {} not shown to the scanner for more than {} days.",
            company.name,
            company.id,
            is.infected,
            is.late,
            viruses::DAYS,
        ));
    }
    Ok(u8::from(!well))
}
