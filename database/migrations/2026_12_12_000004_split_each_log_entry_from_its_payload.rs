//! Each Activity log entry is split from its erasable payload, and access
//! events get their IP address, device and 10-minute bucket (W2.4, D-147).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0016_activity_payloads.sql"))
        .unprepared()
        .await?;

    Ok(())
}
