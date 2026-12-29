//! The checks of 0109, of the rows that were there already (W12.3).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0110_upload_links_checked.sql"))
        .unprepared()
        .await?;

    Ok(())
}
