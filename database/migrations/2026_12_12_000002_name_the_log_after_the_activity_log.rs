//! The log's table takes the glossary's name, the Activity log (W2.4, D-147).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0014_activity_log.sql"))
        .unprepared()
        .await?;

    Ok(())
}
