//! Merging duplicate Contacts and Projects (W14.13, D-225).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0079_merged_records.sql"))
        .unprepared()
        .await?;

    Ok(())
}
