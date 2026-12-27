//! How our servers are, and alerts that last (W7.6, D-208).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0063_servers.sql"))
        .unprepared()
        .await?;

    Ok(())
}
