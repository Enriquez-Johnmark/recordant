//! Importing many files at once (W15.4, D-220).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0075_bulk_import.sql"))
        .unprepared()
        .await?;

    Ok(())
}
