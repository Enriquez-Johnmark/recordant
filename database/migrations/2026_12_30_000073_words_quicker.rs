//! The words of a text, worked out in a quarter of the time (Q5).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0114_words_quicker.sql"))
        .unprepared()
        .await?;

    Ok(())
}
