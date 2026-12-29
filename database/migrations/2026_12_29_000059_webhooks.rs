//! What other software is told of (W15.2, D-241).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0100_webhooks.sql"))
        .unprepared()
        .await?;

    Ok(())
}
