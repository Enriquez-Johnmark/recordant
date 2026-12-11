//! A company's shorter idle time (W1.7, D-141).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0010_company_idle_time.sql"))
        .unprepared()
        .await?;

    Ok(())
}
