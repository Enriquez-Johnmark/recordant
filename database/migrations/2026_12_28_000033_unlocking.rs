//! Unlocking files that open only with a password (W14.7, D-219).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0074_unlocking.sql"))
        .unprepared()
        .await?;

    Ok(())
}
