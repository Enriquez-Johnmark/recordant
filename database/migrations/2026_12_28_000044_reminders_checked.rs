//! The checks of the migration before (W10.2, D-229).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0085_reminders_checked.sql"))
        .unprepared()
        .await?;

    Ok(())
}
