//! Contacts and their contact persons (W6.1, D-163).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0038_contacts.sql"))
        .unprepared()
        .await?;

    Ok(())
}
