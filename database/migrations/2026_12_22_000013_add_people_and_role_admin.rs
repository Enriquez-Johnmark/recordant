//! Deactivating people, roles a company makes its own, and its idle time
//! (W7.1, D-165).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0040_people_and_roles.sql"))
        .unprepared()
        .await?;

    Ok(())
}
