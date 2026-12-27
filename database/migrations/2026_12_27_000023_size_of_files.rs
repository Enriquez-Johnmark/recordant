//! An index for what a company's files take (W7.2, D-207).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0064_size_of_files.sql"))
        .unprepared()
        .await?;

    Ok(())
}
