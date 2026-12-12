//! The core Document model: Versions numbered by their Document, one
//! write-once Original file each, and Derived files (W2.1, D-149).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0020_core_document_model.sql"))
        .unprepared()
        .await?;

    Ok(())
}
