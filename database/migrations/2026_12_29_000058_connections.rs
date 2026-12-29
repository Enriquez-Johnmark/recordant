//! Connections of other software (W15.1, D-240).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0099_connections.sql"))
        .unprepared()
        .await?;

    Ok(())
}
