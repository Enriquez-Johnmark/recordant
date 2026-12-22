//! Filters of the Folder list people keep under a name (W2.12, D-160).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0033_saved_filters.sql"))
        .unprepared()
        .await?;

    Ok(())
}
