//! The Document an uploaded new Version is for (W2.13, D-158).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0036_version_uploads.sql"))
        .unprepared()
        .await?;

    Ok(())
}
