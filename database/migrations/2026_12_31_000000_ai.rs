//! Asking AI (W14.1, D-259).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0117_ai.sql"))
        .unprepared()
        .await?;

    Ok(())
}
