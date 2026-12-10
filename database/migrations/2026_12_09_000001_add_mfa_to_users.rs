//! Authenticator-app MFA (D-122 criterion 4). The secret is stored encrypted
//! with the app key; `mfa_last_step` stops a code being used twice.

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "ALTER TABLE users
             ADD COLUMN mfa_secret text,
             ADD COLUMN mfa_confirmed_at timestamptz,
             ADD COLUMN mfa_last_step bigint",
    )
    .statement()
    .await?;

    Ok(())
}
