//! Links through which someone without an account sends files (W12.3, D-254).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0109_upload_links.sql"))
        .unprepared()
        .await?;

    Ok(())
}
