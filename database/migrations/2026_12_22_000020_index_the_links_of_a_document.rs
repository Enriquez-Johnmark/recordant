//! An index for the Links of one Document (W6.3, Q5).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0047_links_of_a_document.sql"))
        .unprepared()
        .await?;

    Ok(())
}
