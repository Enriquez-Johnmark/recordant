//! What the regular checks of stored files found (W5.3, D-196).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0053_fixity_checks.sql"))
        .unprepared()
        .await?;

    Ok(())
}
