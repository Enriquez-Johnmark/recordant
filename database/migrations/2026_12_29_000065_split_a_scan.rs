//! Splitting one scan that holds several papers (W14.4, D-249).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0106_split_scans.sql"))
        .unprepared()
        .await?;

    Ok(())
}
