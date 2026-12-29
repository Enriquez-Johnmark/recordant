//! How each file arrived, and what was taken out of the Inbox (W3.7, D-247).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0103_inbox.sql"))
        .unprepared()
        .await?;

    Ok(())
}
