//! Time-stamps on the digests of the Activity logs (W11.6, D-226).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0080_time_stamps.sql"))
        .unprepared()
        .await?;

    Ok(())
}
