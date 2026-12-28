//! Facts, what Documents say of a Contact or a Project (W14.12, D-222).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0077_facts.sql"))
        .unprepared()
        .await?;

    Ok(())
}
