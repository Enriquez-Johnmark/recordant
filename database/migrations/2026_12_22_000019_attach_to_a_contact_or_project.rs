//! Attaching a file on a Contact's or a Project's page (W6.4, D-180).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!(
        "../sql/0046_attach_to_a_contact_or_project.sql"
    ))
    .unprepared()
    .await?;

    Ok(())
}
