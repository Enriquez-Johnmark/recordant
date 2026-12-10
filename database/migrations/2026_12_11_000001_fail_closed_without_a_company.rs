//! A company query with no company set raises an error (W1.2, F1.8).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0005_fail_closed.sql"))
        .unprepared()
        .await?;

    Ok(())
}
