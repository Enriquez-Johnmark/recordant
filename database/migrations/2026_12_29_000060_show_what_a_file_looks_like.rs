//! Pictures of a file's pages, made by the processing server (W3.6, D-192).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0101_previews.sql"))
        .unprepared()
        .await?;

    Ok(())
}
