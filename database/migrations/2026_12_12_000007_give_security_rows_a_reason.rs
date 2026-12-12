//! Security log rows say why a step failed, was refused or ended, and
//! about whom (W1.10, D-148).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0019_security_reasons.sql"))
        .unprepared()
        .await?;

    Ok(())
}
