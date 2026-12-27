//! A company that leaves: read-only, then deleted (W7.3, D-200).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0057_leaving.sql"))
        .unprepared()
        .await?;

    Ok(())
}
