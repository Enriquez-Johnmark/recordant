//! Our Security log is kept for 2 years (W5.5, D-062, D-168).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0042_security_log_retention.sql"))
        .unprepared()
        .await?;

    Ok(())
}
