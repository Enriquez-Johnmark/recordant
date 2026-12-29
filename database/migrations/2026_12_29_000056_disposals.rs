//! Disposal with a certificate (W11.3, D-237).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0097_disposals.sql"))
        .unprepared()
        .await?;

    Ok(())
}
