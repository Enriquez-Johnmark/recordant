//! Details (W2.5, D-156): each Document's amount with its currency, expiry
//! date and event date, and the count of changes to its details.

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0028_document_details.sql"))
        .unprepared()
        .await?;

    Ok(())
}
