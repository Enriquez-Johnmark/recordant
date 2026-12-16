//! Document types (W2.3, D-153): each company's copies of the 22 presets
//! and its own types, their fields, and the values on each Document.

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0025_document_types.sql"))
        .unprepared()
        .await?;

    Ok(())
}
