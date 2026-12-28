//! Whether a signed PDF is as it was signed (W14.9, D-227).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0081_signature_state.sql"))
        .unprepared()
        .await?;

    Ok(())
}
