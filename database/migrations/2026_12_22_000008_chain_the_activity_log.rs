//! The hash chain over each company's Activity log (W5.1, D-161).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0035_hash_chain.sql"))
        .unprepared()
        .await?;

    Ok(())
}
