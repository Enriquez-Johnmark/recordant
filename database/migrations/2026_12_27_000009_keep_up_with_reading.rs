//! The reading of files keeps up, and is counted (W4.3, D-203).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0059_reading_queue.sql"))
        .unprepared()
        .await?;

    Ok(())
}
