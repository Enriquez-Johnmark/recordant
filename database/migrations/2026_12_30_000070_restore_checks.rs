//! What the checks of restored copies found (W7.5, D-255).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0111_restore_checks.sql"))
        .unprepared()
        .await?;

    Ok(())
}
