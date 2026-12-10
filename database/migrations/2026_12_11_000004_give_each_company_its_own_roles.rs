//! Roles with abilities, per company; memberships point at a role (W1.8).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0008_roles.sql"))
        .unprepared()
        .await?;

    Ok(())
}
