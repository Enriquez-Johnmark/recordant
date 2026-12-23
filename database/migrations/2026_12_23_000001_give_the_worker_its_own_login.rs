//! The processing server's own database login, `recordant_worker` (W3.5,
//! D-189).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0048_processing_login.sql"))
        .unprepared()
        .await?;

    Ok(())
}
