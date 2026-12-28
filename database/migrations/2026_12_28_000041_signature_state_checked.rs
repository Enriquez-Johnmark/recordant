//! The rule of the migration before this, for the rows that were there (W14.9,
//! D-227).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0082_signature_state_checked.sql"))
        .unprepared()
        .await?;

    Ok(())
}
