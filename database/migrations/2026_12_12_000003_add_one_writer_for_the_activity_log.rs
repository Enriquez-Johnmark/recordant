//! One writer adds every Activity log entry (W2.4, D-147).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0015_one_log_writer.sql"))
        .unprepared()
        .await?;

    Ok(())
}
