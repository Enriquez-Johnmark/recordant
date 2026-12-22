//! The paper original and sensitivity label of a Document, the settings
//! they add to Document types, the Folder a label suggests, and a Version's
//! revision label and issue status (W2.6, D-157).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!(
        "../sql/0031_paper_sensitivity_and_labels.sql"
    ))
    .unprepared()
    .await?;

    Ok(())
}
