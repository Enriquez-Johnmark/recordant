//! Access entries name the Version they opened, views are grouped per
//! Version, and only access entries record where they came from (W2.4,
//! D-147).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0017_access_entries.sql"))
        .unprepared()
        .await?;

    Ok(())
}
