//! Whether an Original file is a digitally signed PDF, and no PDF made from
//! one (W2.11, D-159).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0032_signed_pdfs.sql"))
        .unprepared()
        .await?;

    Ok(())
}
