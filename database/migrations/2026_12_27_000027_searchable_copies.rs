//! A searchable copy of a scan, as PDF/A (W9.5, D-213).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0068_searchable_copies.sql"))
        .unprepared()
        .await?;

    Ok(())
}
