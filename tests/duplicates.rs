//! W3.8 (D-042, D-056, D-070, D-194): the same file twice in a company is
//! stored once, and goes with the last Version that uses it. Two companies
//! never share one.

mod support;

use app::abilities;
use app::duplicates;
use app::jobs::RemoveFiles;
use app::storage::{Folder, Marks, Storage, Stored};
use app::tenancy;
use app::testing::{fixtures, reentered};
use app::trash::{self, Category};
use laravel::db;
use laravel::queue;
use laravel::str::Ulid;
use laravel::testing::prelude::*;
use sha2::{Digest, Sha256};
use support::arriving::{originals, scan, sent};
use support::folders::office;
use support::storage::{app_with_storage, pdf, storage_running};
use support::trash::{lease, trash_document, trash_version};

fn storage() -> Storage {
    laravel::config().section::<Storage>().clone()
}

/// The Document of `upload`, and the Version that names its file, with where
/// the file is.
async fn made(upload: Ulid) -> laravel::Result<(Ulid, Ulid, String)> {
    let row = db::query!(
        "SELECT u.document_id, o.version_id, o.storage_key FROM uploads u
         JOIN versions v ON v.document_id = u.document_id
         JOIN original_files o ON o.version_id = v.id AND o.sha256 = u.sha256
         WHERE u.id = {upload} ORDER BY v.number DESC"
    )
    .select_one()
    .await?
    .expect("a Version");
    Ok((
        row.try_get("document_id")?,
        row.try_get("version_id")?,
        row.try_get("storage_key")?,
    ))
}

/// `content` sent to the Inbox of `company` and through its checks.
async fn arrived(
    app: &Application,
    company: Ulid,
    user: &app::models::User,
    content: &[u8],
) -> laravel::Result<(Ulid, Ulid, String)> {
    let upload = sent(company, user, "Lease.pdf", content, None).await?;
    app.job(scan(company, upload)).await.assert_succeeded();
    made(upload).await
}

/// Whether the file is there now, and how many copies there are with the old
/// ones and the marks of removal.
async fn kept(key: &str) -> laravel::Result<(bool, usize)> {
    let storage = storage();
    let copies = storage
        .originals()?
        .list_object_versions()
        .bucket(&storage.originals_bucket)
        .prefix(key)
        .send()
        .await
        .map_err(app::storage::s3_error)?;
    Ok((
        storage.original(key).await?.is_some(),
        copies.versions().len() + copies.delete_markers().len(),
    ))
}

/// Delete `document` permanently; the job that removes its files runs at once.
async fn delete(company: Ulid, by: i64, document: Ulid, why: Category) -> laravel::Result<()> {
    trash_document(company, document, by).await?;
    let held = abilities::of(company, by).await?;
    trash::delete_document(&reentered(), company, by, held, document, why, "Done").await
}

async fn delete_version(company: Ulid, by: i64, version: Ulid) -> laravel::Result<()> {
    trash_version(company, version, by).await?;
    let held = abilities::of(company, by).await?;
    let why = Category::CleanUp;
    trash::delete_version(&reentered(), company, by, held, version, why, "Twice").await
}

/// The roadmap's first criterion, its second half: one stored file, for
/// however many Documents and Versions of the company.
#[laravel::test(app = app_with_storage)]
async fn a_company_stores_the_same_file_once(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let office = office().await?;
    let a = office.pair.a.company;
    let (first, _, key) = arrived(&app, a, &office.pia, &pdf(40)).await?;
    let (second, _, again) = arrived(&app, a, &office.jose, &pdf(40)).await?;
    assert_ne!(first, second, "each is a Document");
    assert_eq!(key, again);
    let (contract, ..) = lease(&office);
    let version = sent(a, &office.jose, "Signed.pdf", &pdf(40), Some(contract)).await?;
    app.job(scan(a, version)).await.assert_succeeded();
    assert_eq!(made(version).await?.2, key);
    assert_eq!(originals(a).await?, 1);

    let (_, _, other) = arrived(&app, a, &office.pia, &pdf(41)).await?;
    assert_ne!(other, key);
    assert_eq!(originals(a).await?, 2);
    Ok(())
}

/// The second criterion, its first half.
#[laravel::test(app = app_with_storage)]
async fn two_companies_never_share_a_file(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let office = office().await?;
    let (a, b) = (office.pair.a.company, office.pair.b.company);
    // The same person, who works in both.
    let (.., of_a) = arrived(&app, a, &office.pair.both, &pdf(40)).await?;
    let (.., of_b) = arrived(&app, b, &office.pair.both, &pdf(40)).await?;
    for (company, key) in [(a, &of_a), (b, &of_b)] {
        let folder = tenancy::within(company, async |tx| Folder::of(tx, company).await).await?;
        assert!(folder.holds(key));
        assert_eq!(originals(company).await?, 1);
    }
    Ok(())
}

/// A row whose file is gone from storage never keeps a new one from being
/// stored: a Version always has its file (D-075).
#[laravel::test(app = app_with_storage)]
async fn a_file_that_is_gone_is_stored_again(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let office = office().await?;
    let a = office.pair.a.company;
    let (.., lost) = arrived(&app, a, &office.pia, &pdf(40)).await?;
    storage().remove_every_copy(&lost).await?;
    let (.., key) = arrived(&app, a, &office.pia, &pdf(40)).await?;
    assert_ne!(key, lost);
    assert!(kept(&key).await?.0);
    Ok(())
}

/// Two scans of the same content at once each store it. The one that records
/// its Version second takes the file of the first, and its own goes.
#[laravel::test(app = app_with_storage)]
async fn two_at_once_leave_one_file(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let office = office().await?;
    let a = office.pair.a.company;
    let content = pdf(40);
    let (document, _, first) = arrived(&app, a, &office.pia, &content).await?;
    let file = tempfile::NamedTempFile::new()?;
    std::fs::write(file.path(), &content)?;
    let storage = storage();
    let folder = tenancy::within(a, async |tx| Folder::of(tx, a).await).await?;
    let second: Stored = storage
        .put_original(
            (&folder, document),
            file.path(),
            hex::encode(Sha256::digest(&content)),
            40,
            "application/pdf",
            Marks::clean(Some(false)),
        )
        .await?;
    let own = second.key().to_owned();
    let used = tenancy::within(a, async |tx| {
        duplicates::store_once(tx, &storage, a, second).await
    })
    .await?;
    assert_eq!(used.key(), first);
    assert_eq!(kept(&own).await?, (false, 0), "it never was a record");
    assert!(kept(&first).await?.0);
    // A job that is run again finds its own file, and has nothing removed.
    let sent = queue::fake();
    let again = tenancy::within(a, async |tx| {
        duplicates::store_once(tx, &storage, a, used).await
    })
    .await?;
    assert_eq!(again.key(), first);
    sent.assert_pushed_times::<RemoveFiles>(0);
    Ok(())
}

/// D-070: the file stays while a Version uses it, whoever's name it is
/// stored under, and goes with the last one: to be brought back after a
/// mistake, for good after an erasure.
#[laravel::test(app = app_with_storage)]
async fn a_shared_file_goes_with_its_last_version(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, office.pair.both.id);
    for (first_goes, last_goes, left) in [
        (Category::CleanUp, Category::CleanUp, 2),
        (Category::Erasure, Category::Erasure, 0),
        (Category::Disposal, Category::CleanUp, 2),
        (Category::CleanUp, Category::Disposal, 0),
    ] {
        // Stored for the first, and used by the second.
        for turned in [false, true] {
            let content = [pdf(40), str_of(first_goes, last_goes, turned)].concat();
            let (one, _, key) = arrived(&app, a, &office.pia, &content).await?;
            let (two, ..) = arrived(&app, a, &office.pia, &content).await?;
            for document in [one, two] {
                fixtures::file(a, document, office.contracts).await?;
            }
            let (first, last) = if turned { (two, one) } else { (one, two) };
            delete(a, maria, first, first_goes).await?;
            assert_eq!(kept(&key).await?, (true, 1), "{first_goes:?} {turned}");
            delete(a, maria, last, last_goes).await?;
            assert_eq!(kept(&key).await?, (false, left), "{last_goes:?} {turned}");
        }
    }
    Ok(())
}

fn str_of(first: Category, last: Category, turned: bool) -> Vec<u8> {
    format!("{} {} {turned}", first.name(), last.name()).into_bytes()
}

/// D-188 with D-070: a Document that is erased leaves no copy of a Version
/// deleted from it before, also when that file was stored for another
/// Document and went by a mistake that could still be undone.
#[laravel::test(app = app_with_storage)]
async fn an_erasure_finds_a_file_that_was_shared(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, office.pair.both.id);
    let (one, _, key) = arrived(&app, a, &office.pia, &pdf(40)).await?;
    let (two, version, _) = arrived(&app, a, &office.pia, &pdf(40)).await?;
    for document in [one, two] {
        fixtures::file(a, document, office.contracts).await?;
    }
    let next = sent(a, &office.jose, "Next.pdf", &pdf(41), Some(two)).await?;
    app.job(scan(a, next)).await.assert_succeeded();
    delete_version(a, maria, version).await?;
    assert_eq!(kept(&key).await?, (true, 1), "the first still uses it");
    delete(a, maria, one, Category::CleanUp).await?;
    assert_eq!(kept(&key).await?, (false, 2), "it can be brought back");

    delete(a, maria, two, Category::Erasure).await?;
    assert_eq!(kept(&key).await?, (false, 0));
    assert_eq!(originals(a).await?, 0);
    Ok(())
}
