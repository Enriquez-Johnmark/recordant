//! The framework's tables store times with a time zone (W1.12, D-063).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0006_time_zones.sql"))
        .unprepared()
        .await?;

    Ok(())
}
