//! Every file is checked before anyone sees it (W3.3, D-193).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!(
        "../sql/0050_checks_before_anyone_sees_a_file.sql"
    ))
    .unprepared()
    .await?;

    Ok(())
}
