//! What was found on the pages of a file: codes and line items (W14.5, D-218).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0073_findings.sql"))
        .unprepared()
        .await?;

    Ok(())
}
