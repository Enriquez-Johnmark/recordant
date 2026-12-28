//! Reminders (W10.2, D-229).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0084_reminders.sql"))
        .unprepared()
        .await?;

    Ok(())
}
