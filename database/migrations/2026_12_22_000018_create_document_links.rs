//! Links between Documents, Contacts and Projects (W6.3, D-179).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0045_document_links.sql"))
        .unprepared()
        .await?;

    Ok(())
}
