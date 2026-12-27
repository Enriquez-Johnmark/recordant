//! A word, or what it says in the other language (W9.4, D-211).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0065_words_that_will_do.sql"))
        .unprepared()
        .await?;

    Ok(())
}
