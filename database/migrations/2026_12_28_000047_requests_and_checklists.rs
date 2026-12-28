//! Document requests and checklists (W10.3, D-231).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0088_requests_and_checklists.sql"))
        .unprepared()
        .await?;

    Ok(())
}
