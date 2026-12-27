//! The text of every file, page by page (W4.1, D-201).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0058_page_texts.sql"))
        .unprepared()
        .await?;

    Ok(())
}
