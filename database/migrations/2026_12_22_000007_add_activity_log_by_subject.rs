//! An index to find a Document's Activity log entries by (W2.13, D-158).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0034_activity_log_by_subject.sql"))
        .unprepared()
        .await?;

    Ok(())
}
