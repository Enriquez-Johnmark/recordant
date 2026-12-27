//! W2.1 (D-149): the core Document model in the database. A Version takes
//! its number from its Document and never reuses one; it cannot exist
//! without its Original file; a Derived file names a Version of its own
//! company, one of each kind, and is made again rather than changed. Each
//! company sees only its own. Refusals are checked as the app's role, by
//! reason; the write-once rules are in `tests/tenancy.rs`.

use app::tenancy;
use app::testing::{fixtures, stored};
use app::versions::{self, Version};
use laravel::db::{self, Transaction};
use laravel::str::{self, Ulid};
use laravel::testing::prelude::*;

fn refused<T: std::fmt::Debug>(result: laravel::Result<T>, reason: &str) {
    match result {
        Ok(value) => panic!("expected a refusal containing {reason:?}, got {value:?}"),
        Err(error) => assert!(
            error.to_string().contains(reason),
            "expected a refusal containing {reason:?}, got: {error}"
        ),
    }
}

struct Two {
    acme: Ulid,
    bravo: Ulid,
    acme_doc: Ulid,
    bravo_doc: Ulid,
    alice: i64,
}

/// Two companies with a Document each, and the same kind of data.
async fn two_companies() -> laravel::Result<Two> {
    let acme = fixtures::company("Acme Law", "acme").await?;
    let bravo = fixtures::company("Acme Law Partners", "acme-partners").await?;
    let alice = fixtures::user("Alice", "alice@acme.test").await?;
    let bob = fixtures::user("Bob", "bob@acme-partners.test").await?;
    fixtures::member(acme, alice.id, "Admin").await?;
    fixtures::member(bravo, bob.id, "Admin").await?;
    Ok(Two {
        acme,
        bravo,
        acme_doc: fixtures::document(acme, "Lease, Unit 3B", alice.id).await?,
        bravo_doc: fixtures::document(bravo, "Lease, Unit 3B", bob.id).await?,
        alice: alice.id,
    })
}

/// Record the next Version of `document` as the app does.
async fn add(company: Ulid, document: Ulid, user: i64) -> laravel::Result<Version> {
    tenancy::within(company, async |tx| {
        let file = stored(tx, company, &"a".repeat(64), 10).await?;
        versions::add(tx, company, document, &file, "lease.pdf", Some(user)).await
    })
    .await
}

/// Run the checks a commit would run (the test's transaction never commits).
async fn commit_checks(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    db::query!(tx, "SET CONSTRAINTS ALL IMMEDIATE")
        .statement()
        .await?;
    Ok(())
}

async fn derived(
    tx: &mut Transaction<'_>,
    company: Ulid,
    version: Ulid,
    kind: &str,
) -> laravel::Result<Ulid> {
    let id = str::ulid();
    db::query!(
        tx,
        "INSERT INTO derived_files (company_id, id, version_id, kind, storage_key, sha256, size_bytes, media_type)
         VALUES ({company}, {id}, {version}, {kind}, (SELECT storage_folder || '/d' FROM companies WHERE id = {company}), repeat('b', 64), 5, 'image/png')"
    )
    .insert()
    .await?;
    Ok(id)
}

/// v1, v2 in the order they are added, counted per Document; a Version
/// removed by the purge role (D-101) leaves its number used, so after v2 goes
/// the next is v3, never v2 again.
#[laravel::test]
async fn versions_are_numbered_by_their_document_and_never_twice(
    _app: Application,
) -> laravel::Result<()> {
    let t = two_companies().await?;

    let first = add(t.acme, t.acme_doc, t.alice).await?;
    let second = add(t.acme, t.acme_doc, t.alice).await?;
    assert_eq!((first.number, second.number), (1, 2));
    // Another company's Document counts on its own.
    let bob: i64 = db::query!("SELECT created_by FROM documents WHERE id = {t.bravo_doc}")
        .scalar()
        .await?
        .expect("Bob made Bravo's document");
    assert_eq!(add(t.bravo, t.bravo_doc, bob).await?.number, 1);

    // The purge role removes v2, the way a permanent delete will.
    let acme = t.acme.to_string();
    let removed = second.id;
    db::query!(
        "INSERT INTO deletions_due (company_id, id, kind, item_id, category)
         VALUES ({acme}, new_ulid(), 'version', {removed}, 'clean_up')"
    )
    .insert()
    .await?;
    db::transaction(async |tx| {
        db::query!(tx, "SET LOCAL ROLE recordant_purge")
            .statement()
            .await?;
        db::query!(
            tx,
            "SELECT set_config('app.company_id', {acme}::text, true)"
        )
        .select()
        .await?;
        db::query!(
            tx,
            "DELETE FROM original_files WHERE version_id = {removed}"
        )
        .delete()
        .await?;
        db::query!(tx, "DELETE FROM versions WHERE id = {removed}")
            .delete()
            .await?;
        db::query!(tx, "SET LOCAL ROLE NONE").statement().await?;
        Ok(())
    })
    .await?;

    // The log's "v2" can never come to mean another file.
    assert_eq!(add(t.acme, t.acme_doc, t.alice).await?.number, 3);
    Ok(())
}

/// The number is the Document's to give: code cannot choose one, nor count
/// the Document back down to give one again.
#[laravel::test]
async fn a_number_cannot_be_chosen_or_counted_back(_app: Application) -> laravel::Result<()> {
    let t = two_companies().await?;
    add(t.acme, t.acme_doc, t.alice).await?;
    let (company, document) = (t.acme, t.acme_doc);

    let chosen = tenancy::within(company, async |tx| {
        let id = str::ulid();
        db::query!(
            tx,
            "INSERT INTO versions (company_id, id, document_id, number) VALUES ({company}, {id}, {document}, 7)"
        )
        .insert()
        .await
    })
    .await;
    refused(chosen, "a Version's number comes from its Document");

    let counted_back = tenancy::within(company, async |tx| {
        db::query!(
            tx,
            "UPDATE documents SET versions_made = 0 WHERE id = {document}"
        )
        .update()
        .await
    })
    .await;
    refused(counted_back, "a Document's Version count never goes down");
    Ok(())
}

/// A Version is written with its Original file or not at all: a Version
/// alone is refused as it is written, and an Original file whose Version
/// never comes is refused at commit.
#[laravel::test]
async fn a_version_and_its_original_file_come_together(_app: Application) -> laravel::Result<()> {
    let t = two_companies().await?;
    let (company, document) = (t.acme, t.acme_doc);

    let version_alone = tenancy::within(company, async |tx| {
        let id = str::ulid();
        db::query!(
            tx,
            "INSERT INTO versions (company_id, id, document_id) VALUES ({company}, {id}, {document})"
        )
        .insert()
        .await
    })
    .await;
    refused(version_alone, "has no Original file");

    let original_alone = tenancy::within(company, async |tx| {
        let id = str::ulid();
        db::query!(
            tx,
            "INSERT INTO original_files (company_id, version_id, storage_key, sha256, size_bytes, media_type, filename)
             VALUES ({company}, {id}, (SELECT storage_folder || '/k' FROM companies WHERE id = {company}), repeat('a', 64), 1, 'application/pdf', 'lease.pdf')"
        )
        .insert()
        .await?;
        commit_checks(tx).await
    })
    .await;
    refused(original_alone, "original_files_company_id_version_id_fkey");
    Ok(())
}

/// In production the app signs in to the database as `recordant_app`, and
/// `tenancy::within` clears the company before the transaction commits. The
/// checks a commit runs must pass then too: 0020's commit-time check queried
/// the Original files with no company set and refused every Version, which
/// tests that never commit as the app could not see (fixed in 0021).
#[laravel::test]
async fn a_new_version_passes_the_commit_checks_as_the_app(
    _app: Application,
) -> laravel::Result<()> {
    let t = two_companies().await?;
    add(t.acme, t.acme_doc, t.alice).await?;

    db::transaction(async |tx| {
        db::query!(tx, "SET LOCAL ROLE recordant_app")
            .statement()
            .await?;
        let company: Option<String> =
            db::query!(tx, "SELECT current_setting('app.company_id', true)")
                .scalar()
                .await?;
        assert_eq!(
            company.as_deref(),
            Some(""),
            "the guard has cleared the company"
        );
        let checked = commit_checks(tx).await;
        db::query!(tx, "SET LOCAL ROLE NONE").statement().await?;
        checked
    })
    .await?;
    Ok(())
}

/// A Derived file always names a Version, and one of its own company.
#[laravel::test]
async fn a_derived_file_names_a_version_of_its_own_company(
    _app: Application,
) -> laravel::Result<()> {
    let t = two_companies().await?;
    let bob: i64 = db::query!("SELECT created_by FROM documents WHERE id = {t.bravo_doc}")
        .scalar()
        .await?
        .expect("Bob made Bravo's document");
    let bravo_version = add(t.bravo, t.bravo_doc, bob).await?.id;
    let company = t.acme;

    let without = tenancy::within(company, async |tx| {
        let id = str::ulid();
        db::query!(
            tx,
            "INSERT INTO derived_files (company_id, id, kind, storage_key, sha256, size_bytes, media_type)
             VALUES ({company}, {id}, 'text', (SELECT storage_folder || '/d' FROM companies WHERE id = {company}), repeat('b', 64), 5, 'text/plain')"
        )
        .insert()
        .await
    })
    .await;
    refused(without, "null value in column \"version_id\"");

    let foreign = tenancy::within(company, async |tx| {
        derived(tx, company, bravo_version, "preview").await
    })
    .await;
    refused(foreign, "derived_files_company_id_version_id_fkey");
    Ok(())
}

/// One of each kind per Version, from a fixed list; removed and made again,
/// never changed in place.
#[laravel::test]
async fn a_derived_file_is_made_again_never_changed(_app: Application) -> laravel::Result<()> {
    let t = two_companies().await?;
    let version = add(t.acme, t.acme_doc, t.alice).await?.id;
    let company = t.acme;

    let preview = tenancy::within(company, async |tx| {
        derived(tx, company, version, "preview").await
    })
    .await?;
    let second = tenancy::within(company, async |tx| {
        derived(tx, company, version, "preview").await
    })
    .await;
    refused(second, "derived_files_one_of_each_kind");
    let unknown = tenancy::within(company, async |tx| {
        derived(tx, company, version, "ocr").await
    })
    .await;
    refused(unknown, "derived_files_kind_check");

    let changed = tenancy::within(company, async |tx| {
        db::query!(tx, "UPDATE derived_files SET size_bytes = 6")
            .update()
            .await
    })
    .await;
    refused(changed, "permission denied for table derived_files");
    let owner_changed = db::transaction(async |tx| {
        db::query!(tx, "UPDATE derived_files SET size_bytes = 6")
            .update()
            .await
    })
    .await;
    refused(
        owner_changed,
        "derived_files is write-once: UPDATE is not allowed",
    );

    // Made again: the old one goes, a new one takes its place.
    let remade = tenancy::within(company, async |tx| {
        db::query!(tx, "DELETE FROM derived_files WHERE id = {preview}")
            .delete()
            .await?;
        derived(tx, company, version, "preview").await
    })
    .await?;
    assert_ne!(remade, preview);
    Ok(())
}

/// Inside a company, only its own Versions and files are there at all.
#[laravel::test]
async fn each_company_sees_only_its_own_versions_and_files(
    _app: Application,
) -> laravel::Result<()> {
    let t = two_companies().await?;
    let bob: i64 = db::query!("SELECT created_by FROM documents WHERE id = {t.bravo_doc}")
        .scalar()
        .await?
        .expect("Bob made Bravo's document");
    for (company, document, user) in [(t.acme, t.acme_doc, t.alice), (t.bravo, t.bravo_doc, bob)] {
        let version = add(company, document, user).await?.id;
        tenancy::within(company, async |tx| {
            derived(tx, company, version, "text").await
        })
        .await?;
    }

    for company in [t.acme, t.bravo] {
        let seen: Vec<String> = tenancy::within(company, async |tx| {
            let rows = db::query!(
                tx,
                "SELECT company_id FROM versions
                 UNION ALL SELECT company_id FROM original_files
                 UNION ALL SELECT company_id FROM derived_files"
            )
            .select()
            .await?;
            rows.iter()
                .map(|row| row.try_get::<String>("company_id"))
                .collect()
        })
        .await?;
        assert_eq!(seen, vec![company.to_string(); 3]);
    }
    Ok(())
}

/// A permanent delete looks for the Versions that name a file before it
/// removes it. Recording one holds the file until its transaction ends, so
/// the delete waits and then sees it (W2.10, D-155).
#[laravel::test]
async fn recording_a_version_holds_its_file(_app: Application) -> laravel::Result<()> {
    let two = two_companies().await?;
    let version = add(two.acme, two.acme_doc, two.alice).await?;
    let held: Option<bool> = db::query!(
        "SELECT EXISTS (
             SELECT 1 FROM pg_locks
             WHERE locktype = 'advisory' AND pid = pg_backend_pid() AND granted
               AND (classid::bigint << 32 | objid::bigint)
                   = hashtextextended('recordant.file:' || o.storage_key, 0))
         FROM original_files o WHERE o.version_id = {version.id}"
    )
    .scalar()
    .await?;
    assert_eq!(held, Some(true));
    Ok(())
}
