//! Support access (W9.1, D-234).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0094_support_access.sql"))
        .unprepared()
        .await?;

    Ok(())
}
