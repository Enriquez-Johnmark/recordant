//! Stored files are shown to the virus scanner again (W16.8, D-257).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0115_virus_checks.sql"))
        .unprepared()
        .await?;

    Ok(())
}
