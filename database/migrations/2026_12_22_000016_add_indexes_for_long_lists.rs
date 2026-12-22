//! Indexes for the main pages in a company with 100,000 Documents (Q5, D-174).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0043_indexes_for_long_lists.sql"))
        .unprepared()
        .await?;

    Ok(())
}
