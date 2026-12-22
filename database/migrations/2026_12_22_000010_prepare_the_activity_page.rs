//! The Activity page: who acted, and where an export came from (W5.4, D-162).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0037_activity_page.sql"))
        .unprepared()
        .await?;

    Ok(())
}
