//! Taking an item out of the Inbox without filing it (W3.8, D-194).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0052_put_aside_in_the_inbox.sql"))
        .unprepared()
        .await?;

    Ok(())
}
