//! Retention (W11.1, D-236).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0096_retention.sql"))
        .unprepared()
        .await?;

    Ok(())
}
