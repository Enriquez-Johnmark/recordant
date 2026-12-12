//! Invitations: a company admin invites people, our staff invite a new
//! company's first admin (W1.4, D-145).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0012_invitations.sql"))
        .unprepared()
        .await?;

    Ok(())
}
