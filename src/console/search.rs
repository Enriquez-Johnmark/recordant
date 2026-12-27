//! `search:measure`: write down how much text every company has to search
//! (W4.7, D-205), for the staff console's Search page. The scheduler runs it
//! every night (`super::schedule`).

use laravel::console::{Console, command};
use laravel::db;
use laravel::str::Ulid;

use crate::search::watch;
use crate::tenancy;

/// Write down how much text every company has to search.
#[command("search:measure")]
pub async fn measure(console: &mut Console) -> laravel::Result<()> {
    let companies = db::query!("SELECT id FROM console_companies() WHERE deleted_at IS NULL")
        .select()
        .await?;
    for company in &companies {
        let company = company.try_get::<Ulid>("id")?;
        tenancy::within(company, async |tx| watch::measure_text(tx).await).await?;
    }
    console.success("Measured the text every company has to search.");
    Ok(())
}
