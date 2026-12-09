//! Fields the Inbox filing panel fills in (D-036, D-112).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "ALTER TABLE documents
             ADD COLUMN file_as text NOT NULL DEFAULT 'official' CHECK (file_as IN ('official', 'draft')),
             ADD COLUMN document_date date,
             ADD COLUMN reference text,
             ADD COLUMN paper_location text,
             ADD COLUMN filed_by bigint REFERENCES users (id),
             ADD COLUMN filed_at timestamptz",
    )
    .statement()
    .await?;

    Ok(())
}
