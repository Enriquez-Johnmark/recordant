//! The checks of 0112, of the rows that were there already (W10.4).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0113_scan_to_email_checked.sql"))
        .unprepared()
        .await?;

    Ok(())
}
