//! Reports (W10.7, D-232).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0090_reports.sql"))
        .unprepared()
        .await?;

    Ok(())
}
