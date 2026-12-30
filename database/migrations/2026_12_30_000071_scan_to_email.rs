//! Scan-to-email (W10.4, D-256).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0112_scan_to_email.sql"))
        .unprepared()
        .await?;

    Ok(())
}
