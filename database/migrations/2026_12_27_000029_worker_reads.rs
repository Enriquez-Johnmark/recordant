//! The worker's login on the queues it reads files from (W4.1, D-189).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0070_worker_reads.sql"))
        .unprepared()
        .await?;

    Ok(())
}
