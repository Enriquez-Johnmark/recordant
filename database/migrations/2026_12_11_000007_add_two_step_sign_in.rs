//! Two-step sign-in: recovery codes and passkeys (W1.6, D-144).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0011_two_step_sign_in.sql"))
        .unprepared()
        .await?;

    Ok(())
}
