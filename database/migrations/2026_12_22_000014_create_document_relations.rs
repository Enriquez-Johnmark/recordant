//! Related documents (W9.2, D-040, D-166).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0041_document_relations.sql"))
        .unprepared()
        .await?;

    Ok(())
}
