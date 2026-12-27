//! Which pages were hard to read, without what they say (W9.4, D-211).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0066_how_sure_the_reader_was.sql"))
        .unprepared()
        .await?;

    Ok(())
}
