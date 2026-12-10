//! Companies, documents, versions and logs with forced row-level security,
//! write-once triggers and the restricted database roles (D-122 criterion 5).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0002_tenancy.sql")).unprepared().await?;

    Ok(())
}
