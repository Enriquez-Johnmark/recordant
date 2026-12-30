//! Things in Trash (W2.10), the way the app puts them there, and what a
//! company holds of a Document.

use app::testing::fixtures;
use laravel::db;
use laravel::str::Ulid;

use super::folders::Office;

/// The filed Lease contract in Contracts, its Official Version 1 and its
/// Draft Version 2, both added by the shared person.
pub fn lease(office: &Office) -> (Ulid, Ulid, Ulid) {
    let side = &office.pair.a;
    let versions = &side.versions;
    (
        side.documents[side.documents.len() - 1],
        versions[versions.len() - 2],
        versions[versions.len() - 1],
    )
}

/// Put a Document in Trash, as the test's superuser. The clock, not `now()`,
/// says when: a test is one transaction, and the page is in order of time.
pub async fn trash_document(company: Ulid, document: Ulid, by: i64) -> laravel::Result<()> {
    db::query!(
        "UPDATE documents SET trashed_at = clock_timestamp(), trashed_by = {by}
         WHERE company_id = {company} AND id = {document}"
    )
    .update()
    .await?;
    Ok(())
}

/// Put a Version in Trash, as the test's superuser.
pub async fn trash_version(company: Ulid, version: Ulid, by: i64) -> laravel::Result<()> {
    db::query!(
        "UPDATE version_states SET trashed_at = clock_timestamp(), trashed_by = {by}
         WHERE company_id = {company} AND version_id = {version}"
    )
    .update()
    .await?;
    Ok(())
}

/// A Document filed in `folder` with one Version, added by `by`.
pub async fn filed(company: Ulid, folder: Ulid, title: &str, by: i64) -> laravel::Result<Ulid> {
    let document = fixtures::document(company, title, by).await?;
    fixtures::file(company, document, folder).await?;
    fixtures::version(company, document, by).await?;
    Ok(document)
}

/// The Document, its Versions, their states and file records, as text,
/// without the times a change stamps.
pub async fn whole(document: Ulid) -> laravel::Result<String> {
    let whole: Option<String> = db::query!(
        "SELECT json_build_object(
            'document', (SELECT to_jsonb(d) - 'updated_at' FROM documents d WHERE d.id = {document}),
            'versions', (SELECT json_agg(v ORDER BY v.number) FROM versions v WHERE v.document_id = {document}),
            'states', (SELECT json_agg(s ORDER BY s.version_id) FROM version_states s WHERE s.document_id = {document}),
            'originals', (SELECT json_agg(o ORDER BY o.version_id) FROM original_files o
                          JOIN versions v ON v.id = o.version_id WHERE v.document_id = {document}),
            'words', (SELECT json_agg(p ORDER BY p.version_id, p.page) FROM page_texts p
                      JOIN versions v ON v.id = p.version_id WHERE v.document_id = {document})
         )::text"
    )
    .scalar()
    .await?;
    Ok(whole.expect("a Document"))
}

/// How many rows of the Document are left in each table that held some.
pub async fn left_of(document: Ulid, versions: &[Ulid]) -> laravel::Result<i64> {
    let left: Option<i64> = db::query!(
        "SELECT (SELECT count(*) FROM documents WHERE id = {document})
              + (SELECT count(*) FROM notifications WHERE document_id = {document})
              + (SELECT count(*) FROM uploads WHERE document_id = {document})
              + (SELECT count(*) FROM versions WHERE id IN ({...versions}))
              + (SELECT count(*) FROM version_states WHERE version_id IN ({...versions}))
              + (SELECT count(*) FROM original_files WHERE version_id IN ({...versions}))
              + (SELECT count(*) FROM version_texts WHERE version_id IN ({...versions}))
              + (SELECT count(*) FROM page_texts WHERE version_id IN ({...versions}))
              + (SELECT count(*) FROM page_places WHERE version_id IN ({...versions}))
              + (SELECT count(*) FROM previews WHERE version_id IN ({...versions}))
              + (SELECT count(*) FROM searchable_copies WHERE version_id IN ({...versions}))
              + (SELECT count(*) FROM unlockings WHERE version_id IN ({...versions}))
              + (SELECT count(*) FROM virus_checks WHERE version_id IN ({...versions}))
              + (SELECT count(*) FROM derived_files WHERE version_id IN ({...versions}))"
    )
    .scalar()
    .await?;
    Ok(left.unwrap_or_default())
}
