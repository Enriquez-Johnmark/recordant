//! Notifications (W10.5, D-228).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0083_notifications.sql"))
        .unprepared()
        .await?;

    Ok(())
}
