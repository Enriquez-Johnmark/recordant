//! Version states, Official marking and Drafts (W2.2, D-150): a state for
//! every Version, the moves the database allows, what a later Version is
//! based on, and the filing choice moved from documents.file_as.

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0023_version_states.sql"))
        .unprepared()
        .await?;

    Ok(())
}
