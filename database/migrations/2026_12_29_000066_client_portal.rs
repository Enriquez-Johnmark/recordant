//! The client portal: people outside the company (W12.2, D-250).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0107_client_portal.sql"))
        .unprepared()
        .await?;

    Ok(())
}
