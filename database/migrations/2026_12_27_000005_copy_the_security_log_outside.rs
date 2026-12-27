//! A copy of our Security log outside the database (W5.5, D-102, D-198).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0055_security_log_copy.sql"))
        .unprepared()
        .await?;

    Ok(())
}
