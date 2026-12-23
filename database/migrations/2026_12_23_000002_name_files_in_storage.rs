//! Names for files in storage that say nothing (W3.1, D-188).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0049_storage_names.sql"))
        .unprepared()
        .await?;

    Ok(())
}
