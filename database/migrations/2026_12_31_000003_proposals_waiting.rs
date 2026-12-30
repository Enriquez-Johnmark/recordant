//! The proposed Facts that wait, apart from the Documents they are of (Q5, W14.15).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0122_proposals_waiting.sql"))
        .unprepared()
        .await?;

    Ok(())
}
