//! Single sign-on (W15.8, D-221).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0076_single_sign_on.sql"))
        .unprepared()
        .await?;

    Ok(())
}
