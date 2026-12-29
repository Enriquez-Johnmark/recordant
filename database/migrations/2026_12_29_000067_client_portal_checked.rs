//! The checks of the migration before this one (W12.2, D-250).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0108_client_portal_checked.sql"))
        .unprepared()
        .await?;

    Ok(())
}
