//! Our Security log: the app may add rows but not read them, and rows may
//! have no company (W2.4, D-147).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0018_security_log.sql"))
        .unprepared()
        .await?;

    Ok(())
}
