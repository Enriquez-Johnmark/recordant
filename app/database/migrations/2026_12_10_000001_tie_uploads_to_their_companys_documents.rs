//! An upload may point only at a document of its own company (D-122
//! criterion 6). The column had no foreign key, so an upload could name any
//! document id, including another company's: row-level security checks the
//! upload's own company, not the row it points at.

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "ALTER TABLE uploads
             ADD CONSTRAINT uploads_document_fkey
             FOREIGN KEY (company_id, document_id) REFERENCES documents (company_id, id)",
    )
    .statement()
    .await?;

    Ok(())
}
