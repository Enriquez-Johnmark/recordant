//! The same file twice in a company is stored once (W3.8, D-194).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0051_shared_files.sql"))
        .unprepared()
        .await?;

    Ok(())
}
