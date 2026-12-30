//! The details AI proposes for an item in the Inbox (W14.2, D-262).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0118_ai_readings.sql"))
        .unprepared()
        .await?;

    Ok(())
}
