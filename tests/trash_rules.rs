//! W2.10 (D-155, D-041, D-101): what the database itself refuses about
//! Trash and permanent delete, whatever the code does. Checked as the app's
//! role, inside the company guard, by reason.

mod support;

use app::ledger::{self, Item};
use app::tenancy;
use app::testing::{fixtures, stored};
use app::trash::Category;
use app::versions;
use laravel::db;
use laravel::str::{self, Ulid};
use laravel::testing::prelude::*;
use support::folders::office;
use support::trash::{filed, lease, left_of, trash_document, trash_version, whole};

fn refused<T: std::fmt::Debug>(result: laravel::Result<T>, reason: &str) {
    match result {
        Ok(value) => panic!("expected a refusal containing {reason:?}, got {value:?}"),
        Err(error) => assert!(
            format!("{error:#}").contains(reason),
            "expected a refusal containing {reason:?}, got: {error:#}"
        ),
    }
}

/// Run one statement as the app's role in `company`.
async fn as_app(company: Ulid, sql: &str) -> laravel::Result<()> {
    let sql: &'static str = sql.to_owned().leak();
    tenancy::within(company, async |tx| {
        tx.query(sql).unprepared().await.map(|_| ())
    })
    .await
}

/// Purge as the app does; gives how many files the rows named.
async fn purge_document(company: Ulid, document: Ulid, erase: bool) -> laravel::Result<usize> {
    tenancy::within(company, async |tx| {
        ledger::note(tx, company, Item::Document(document), Category::CleanUp).await?;
        Ok(db::query!(
            tx,
            "SELECT storage_key FROM purge_trashed_document({document}, {erase})"
        )
        .select()
        .await?
        .len())
    })
    .await
}

async fn purge_version(company: Ulid, version: Ulid, erase: bool) -> laravel::Result<usize> {
    tenancy::within(company, async |tx| {
        ledger::note(tx, company, Item::Version(version), Category::CleanUp).await?;
        Ok(db::query!(
            tx,
            "SELECT storage_key FROM purge_trashed_version({version}, {erase})"
        )
        .select()
        .await?
        .len())
    })
    .await
}

const DOCUMENT_STAYS: &str = "a Document in Trash stays as it was";
const VERSION_STAYS: &str = "a Version in Trash stays as it was";
const ONLY_FROM_TRASH: &str = "only what is in Trash can be deleted permanently";
const NOT_YET: &str =
    "only what is in Trash, or was out of the Inbox for 30 days, can be deleted permanently";

#[laravel::test]
async fn what_is_in_trash_stays_as_it_was(_app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let maria = office.pair.both.id;
    let (document, v1, v2) = lease(&office);

    // A mark is who and when, never one alone.
    refused(
        as_app(
            a,
            &format!("UPDATE documents SET trashed_at = now() WHERE id = '{document}'"),
        )
        .await,
        "documents_trashed_by_someone",
    );
    // An Inbox item is discarded instead (W3.7).
    let inbox = office.pair.a.documents[0];
    refused(
        as_app(
            a,
            &format!(
                "UPDATE documents SET trashed_at = now(), trashed_by = {maria} WHERE id = '{inbox}'"
            ),
        )
        .await,
        "documents_trashed_once_filed",
    );
    // Nothing else changes on the way in.
    refused(
        as_app(a, &format!("UPDATE documents SET trashed_at = now(), trashed_by = {maria}, title = 'x' WHERE id = '{document}'")).await,
        DOCUMENT_STAYS,
    );

    trash_document(a, document, maria).await?;
    let before = whole(document).await?;
    for change in [
        "title = 'x'".to_owned(),
        format!("folder_id = '{}'", office.general),
        "trashed_at = now()".to_owned(),
        "trashed_at = NULL, trashed_by = NULL, title = 'x'".to_owned(),
    ] {
        refused(
            as_app(
                a,
                &format!("UPDATE documents SET {change} WHERE id = '{document}'"),
            )
            .await,
            DOCUMENT_STAYS,
        );
    }
    // No Version is added to it, and none of its Versions changes.
    refused(
        tenancy::within(a, async |tx| {
            let file = stored(tx, a, &"b".repeat(64), 1).await?;
            versions::add(tx, a, document, &file, "new.pdf", Some(maria), None).await
        })
        .await,
        DOCUMENT_STAYS,
    );
    refused(
        as_app(
            a,
            &format!("UPDATE version_states SET state = 'official' WHERE version_id = '{v2}'"),
        )
        .await,
        DOCUMENT_STAYS,
    );
    refused(
        as_app(a, &format!("UPDATE version_states SET trashed_at = now(), trashed_by = {maria} WHERE version_id = '{v2}'")).await,
        DOCUMENT_STAYS,
    );
    assert_eq!(whole(document).await?, before);

    // It comes back with nothing but the mark gone.
    as_app(
        a,
        &format!(
            "UPDATE documents SET trashed_at = NULL, trashed_by = NULL WHERE id = '{document}'"
        ),
    )
    .await?;

    // The same for a Version: the Official never goes alone, a Draft may,
    // and in Trash it cannot be marked Official or changed.
    refused(
        as_app(a, &format!("UPDATE version_states SET trashed_at = now(), trashed_by = {maria} WHERE version_id = '{v1}'")).await,
        "the Official Version does not go to Trash alone",
    );
    trash_version(a, v2, maria).await?;
    for change in [
        "state = 'official'",
        "reason = 'x'",
        "trashed_at = now()",
        "trashed_at = NULL, trashed_by = NULL, state = 'official'",
    ] {
        refused(
            as_app(
                a,
                &format!("UPDATE version_states SET {change} WHERE version_id = '{v2}'"),
            )
            .await,
            VERSION_STAYS,
        );
    }
    Ok(())
}

#[laravel::test]
async fn a_documents_last_version_outside_trash_stays(_app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let maria = office.pair.both.id;
    let document = filed(a, office.contracts, "Deed of sale", maria).await?;
    let second = fixtures::version(a, document, maria).await?;
    let first: Ulid =
        db::query!("SELECT id FROM versions WHERE document_id = {document} AND number = 1")
            .scalar()
            .await?
            .expect("Version 1");
    let trash = |version: Ulid| {
        format!(
            "UPDATE version_states SET trashed_at = now(), trashed_by = {maria} WHERE version_id = '{version}'"
        )
    };

    as_app(a, &trash(second)).await?;
    refused(
        as_app(a, &trash(first)).await,
        "the last Version not in Trash stays",
    );
    // Both in one statement cannot leave it with none either.
    as_app(a, &format!("UPDATE version_states SET trashed_at = NULL, trashed_by = NULL WHERE version_id = '{second}'")).await?;
    refused(
        as_app(a, &format!("UPDATE version_states SET trashed_at = now(), trashed_by = {maria} WHERE document_id = '{document}'")).await,
        "the last Version not in Trash stays",
    );
    Ok(())
}

#[laravel::test]
async fn only_what_is_in_this_companys_trash_is_purged(_app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, b) = (office.pair.a.company, office.pair.b.company);
    let maria = office.pair.both.id;
    let (document, v1, v2) = lease(&office);
    let theirs = *office.pair.b.documents.last().expect("B's Lease");
    let their_v2 = *office.pair.b.versions.last().expect("B's Draft");

    // Not in Trash: refused, and so are the Official and the Draft alone.
    refused(purge_document(a, document, false).await, NOT_YET);
    refused(purge_version(a, v1, false).await, ONLY_FROM_TRASH);
    refused(purge_version(a, v2, false).await, ONLY_FROM_TRASH);

    // In company B's Trash: refused for A, whatever id it gives.
    trash_version(b, their_v2, maria).await?;
    refused(purge_version(a, their_v2, false).await, ONLY_FROM_TRASH);
    trash_document(b, theirs, maria).await?;
    refused(purge_document(a, theirs, true).await, NOT_YET);

    // A Version of a trashed Document goes with it, never alone.
    trash_version(a, v2, maria).await?;
    trash_document(a, document, maria).await?;
    refused(purge_version(a, v2, false).await, ONLY_FROM_TRASH);

    let kept = filed(a, office.contracts, "Deed of sale", maria).await?;
    let (kept_before, theirs_before) = (whole(kept).await?, whole(theirs).await?);
    // In Trash here: everything of it goes, and nothing of anything else.
    assert_eq!(purge_document(a, document, false).await?, 2);
    assert_eq!(left_of(document, &[v1, v2]).await?, 0);
    assert_eq!(whole(kept).await?, kept_before);
    assert_eq!(whole(theirs).await?, theirs_before);
    // It is gone, so a second time is refused too.
    refused(purge_document(a, document, false).await, NOT_YET);
    Ok(())
}

/// What was taken out of the Inbox goes the same way, after 30 days and not
/// before (W3.7): the database holds the period.
#[laravel::test]
async fn an_inbox_item_is_purged_after_30_days_alone(_app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, office.pair.both.id);
    let item = office.pair.a.documents[0];
    refused(purge_document(a, item, false).await, NOT_YET);
    for (ago, goes) in [("29 days 23 hours", false), ("30 days 1 minute", true)] {
        db::query!(
            "UPDATE documents SET put_aside_at = now() - {ago}::interval, put_aside_by = {maria}, put_aside_for = 'not_needed' WHERE id = {item}"
        )
        .update()
        .await?;
        if goes {
            purge_document(a, item, false).await?;
        } else {
            refused(purge_document(a, item, false).await, NOT_YET);
        }
    }
    Ok(())
}

/// The app deletes a Document, a Version or a file record through the two
/// functions only, and blanks no payload itself.
#[laravel::test]
async fn the_app_deletes_and_blanks_nothing_directly(_app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let (document, _, v2) = lease(&office);
    trash_version(a, v2, office.pair.both.id).await?;

    for (statement, table) in [
        (
            format!("DELETE FROM documents WHERE id = '{document}'"),
            "table documents",
        ),
        (
            format!("DELETE FROM versions WHERE id = '{v2}'"),
            "table versions",
        ),
        (
            format!("DELETE FROM version_states WHERE version_id = '{v2}'"),
            "table version_states",
        ),
        (
            format!("DELETE FROM original_files WHERE version_id = '{v2}'"),
            "table original_files",
        ),
        (
            "UPDATE activity_payloads SET payload = '{}'".to_owned(),
            "table activity_payloads",
        ),
        (
            "SELECT blank_payloads(ARRAY['x']::varchar[])".to_owned(),
            "function blank_payloads",
        ),
    ] {
        refused(
            as_app(a, &statement).await,
            &format!("permission denied for {table}"),
        );
    }
    Ok(())
}

/// A single Version takes the upload it came from with it, unless another
/// Version of the Document holds the same file.
#[laravel::test]
async fn a_purged_version_takes_its_upload_with_it(_app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let maria = office.pair.both.id;
    let (document, _, v2) = lease(&office);
    let (same_file, new_file) = (str::ulid(), str::ulid());
    for (id, sha) in [(same_file, "a"), (new_file, "c")] {
        let sha = sha.repeat(64);
        db::query!(
            "INSERT INTO uploads (company_id, id, user_id, filename, mime_type, size_bytes, storage_key, s3_upload_id, status, document_id, sha256)
             VALUES ({a}, {id}, {maria}, 'lease.pdf', 'application/pdf', 10, (SELECT storage_folder || '/k' FROM companies WHERE id = {a}), 'u', 'clean', {document}, {sha})"
        )
        .insert()
        .await?;
    }
    let uploads = async || -> laravel::Result<Vec<Ulid>> {
        db::query!("SELECT id FROM uploads WHERE document_id = {document} ORDER BY id")
            .select()
            .await?
            .iter()
            .map(|row| row.try_get("id"))
            .collect()
    };

    // Version 2 holds the same file as Version 1: the upload stays.
    trash_version(a, v2, maria).await?;
    assert_eq!(purge_version(a, v2, false).await?, 1);
    assert_eq!(uploads().await?.len(), 2);

    // Version 3's file is its own: its upload, and its name, go with it.
    let v3 = tenancy::within(a, async |tx| {
        let file = stored(tx, a, &"c".repeat(64), 1).await?;
        versions::add(tx, a, document, &file, "new.pdf", Some(maria), None).await
    })
    .await?;
    trash_version(a, v3.id, maria).await?;
    assert_eq!(purge_version(a, v3.id, false).await?, 1);
    assert_eq!(uploads().await?, [same_file]);
    Ok(())
}
