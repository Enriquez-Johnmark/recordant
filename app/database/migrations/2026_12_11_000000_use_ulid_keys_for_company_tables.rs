//! Company tables get ULID keys (W1.2, D-075). Refuses to run on a database
//! that already holds company data.

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0004_ulid_keys.sql"))
        .unprepared()
        .await?;

    Ok(())
}
