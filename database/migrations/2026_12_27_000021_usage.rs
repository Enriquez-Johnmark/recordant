//! What each company uses, for our staff's console (W7.2, D-207).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0062_usage.sql"))
        .unprepared()
        .await?;

    Ok(())
}
