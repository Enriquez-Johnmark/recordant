//! The checks of the migration before this one (W10.3, D-231).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0089_requests_checked.sql"))
        .unprepared()
        .await?;

    Ok(())
}
