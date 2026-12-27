//! Alerts about the Activity logs' nightly check (W5.2, D-197).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0054_activity_log_alerts.sql"))
        .unprepared()
        .await?;

    Ok(())
}
