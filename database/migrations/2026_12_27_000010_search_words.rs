//! Finding Documents by the words in them (W4.4, W4.5, D-204).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0060_search.sql"))
        .unprepared()
        .await?;

    Ok(())
}
