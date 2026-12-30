//! W3.1 (D-075, D-098c, D-188): what a file is called in storage, what each
//! key may do there, and what is left of a file after a permanent delete and
//! after the nightly sweep, in a look-alike pair of companies.
//!
//! The storage is `scripts/storage-server.py`, which holds each key to what
//! `scripts/storage_layout.py` lets it do, as AWS would.

mod support;

use std::collections::BTreeSet;

use app::jobs::{RemoveFiles, SweepStorage};
use app::storage::{Folder, Kept, Marks, Storage, Stored};
use app::testing::{fixtures, look_alike, reentered};
use app::trash::{self, Category};
use app::{abilities, holds, tenancy, versions};
use aws_sdk_s3::Client;
use aws_sdk_s3::error::{ProvideErrorMetadata, SdkError};
use laravel::db;
use laravel::queue;
use laravel::str::{self, Ulid};
use laravel::testing::prelude::*;
use serde_json::json;
use support::storage::{ENDPOINT, app_with_storage, pdf, put_part, storage_running};
use support::trash::{trash_document, trash_version};

const ORIGINALS: &str = "recordant-originals";
const DERIVED: &str = "recordant-derived";
const QUARANTINE: &str = "recordant-quarantine";

/// The web app's own keys, and none that writes to the originals bucket.
fn web() -> Application {
    app::testing::configure()
        .with_envs([
            ("STORAGE_ENDPOINT", ENDPOINT),
            ("QUARANTINE_ACCESS_KEY_ID", "dev-web-quarantine"),
            ("QUARANTINE_SECRET_ACCESS_KEY", "dev-web-quarantine"),
            ("ORIGINALS_ACCESS_KEY_ID", ""),
            ("ORIGINALS_SECRET_ACCESS_KEY", ""),
            ("ORIGINALS_READ_ACCESS_KEY_ID", "dev-web-originals"),
            ("ORIGINALS_READ_SECRET_ACCESS_KEY", "dev-web-originals"),
            ("DIGESTS_ACCESS_KEY_ID", "dev-web-digests"),
            ("DIGESTS_SECRET_ACCESS_KEY", "dev-web-digests"),
            ("SECURITY_ACCESS_KEY_ID", "dev-web-security"),
            ("SECURITY_SECRET_ACCESS_KEY", "dev-web-security"),
            ("LEDGER_ACCESS_KEY_ID", "dev-web-ledger"),
            ("LEDGER_SECRET_ACCESS_KEY", "dev-web-ledger"),
            ("DERIVED_ACCESS_KEY_ID", "dev-web-derived"),
            ("DERIVED_SECRET_ACCESS_KEY", "dev-web-derived"),
            ("EXPORTS_ACCESS_KEY_ID", "dev-web-exports"),
            ("EXPORTS_SECRET_ACCESS_KEY", "dev-web-exports"),
        ])
        .create()
}

/// The worker's own keys, one for each bucket.
fn worker() -> Application {
    app::testing::configure()
        .with_envs([
            ("STORAGE_ENDPOINT", ENDPOINT),
            ("QUARANTINE_ACCESS_KEY_ID", "dev-worker-quarantine"),
            ("QUARANTINE_SECRET_ACCESS_KEY", "dev-worker-quarantine"),
            ("ORIGINALS_ACCESS_KEY_ID", "dev-worker-originals"),
            ("ORIGINALS_SECRET_ACCESS_KEY", "dev-worker-originals"),
            ("DERIVED_ACCESS_KEY_ID", "dev-worker-derived"),
            ("DERIVED_SECRET_ACCESS_KEY", "dev-worker-derived"),
            ("EXPORTS_ACCESS_KEY_ID", "dev-worker-exports"),
            ("EXPORTS_SECRET_ACCESS_KEY", "dev-worker-exports"),
            ("SCAN_MAIL_ACCESS_KEY_ID", "dev-worker-mail"),
            ("SCAN_MAIL_SECRET_ACCESS_KEY", "dev-worker-mail"),
        ])
        .create()
}

fn storage() -> Storage {
    laravel::config().section::<Storage>().clone()
}

async fn folder_of(company: Ulid) -> laravel::Result<Folder> {
    tenancy::within(company, async |tx| Folder::of(tx, company).await).await
}

/// Store `bytes` as a file of `document`, with no row that names it.
async fn store(company: Ulid, document: Ulid, bytes: &[u8]) -> laravel::Result<Stored> {
    let folder = folder_of(company).await?;
    let file = tempfile::NamedTempFile::new()?;
    std::fs::write(file.path(), bytes)?;
    let size = i64::try_from(bytes.len()).expect("a size");
    storage()
        .put_original(
            (&folder, document),
            file.path(),
            "a".repeat(64),
            size,
            "application/pdf",
            Marks::clean(Some(false)),
        )
        .await
}

/// A Version of `document` with its file in storage.
async fn add(
    company: Ulid,
    document: Ulid,
    by: i64,
    bytes: &[u8],
) -> laravel::Result<(Ulid, String)> {
    let stored = store(company, document, bytes).await?;
    let version = tenancy::within(company, async |tx| {
        versions::add(tx, company, document, &stored, "lease.pdf", Some(by), None).await
    })
    .await?;
    Ok((version.id, stored.key().to_owned()))
}

/// How many copies storage has of what starts with `prefix`, the old ones
/// and the marks of removal too.
async fn copies(prefix: &str) -> usize {
    let page = storage()
        .originals()
        .expect("the worker's key")
        .list_object_versions()
        .bucket(ORIGINALS)
        .prefix(prefix)
        .send()
        .await
        .expect("the list");
    page.versions().len() + page.delete_markers().len()
}

async fn is_there(key: &str) -> laravel::Result<bool> {
    Ok(storage().original(key).await?.is_some())
}

/// Delete `document` permanently: its rows, and then its files by the job,
/// which runs at once in tests.
async fn delete(company: Ulid, by: i64, document: Ulid, why: Category) -> laravel::Result<()> {
    trash_document(company, document, by).await?;
    let held = abilities::of(company, by).await?;
    trash::delete_document(
        &reentered(),
        company,
        by,
        held,
        document,
        why,
        "No longer needed",
    )
    .await
}

/// Storage must refuse, and because of the key.
fn refused<T, E: ProvideErrorMetadata, R>(answer: Result<T, SdkError<E, R>>, what: &str) {
    let error = answer.err().unwrap_or_else(|| panic!("{what} was allowed"));
    let code = error.as_service_error().and_then(E::code);
    // An answer to HEAD has no body to give a code in.
    assert!(matches!(code, Some("AccessDenied")), "{what}: {code:?}");
}

/// Everything a key could try with a file in `bucket`.
async fn may_do_nothing_in(client: &Client, bucket: &str, except: &[&str]) {
    for what in ["put", "start", "get", "delete", "list", "versions"] {
        if except.contains(&what) {
            continue;
        }
        let name = format!("{what} in {bucket}");
        match what {
            "put" => refused(
                client.put_object().bucket(bucket).key("f/x").send().await,
                &name,
            ),
            "start" => refused(
                client
                    .create_multipart_upload()
                    .bucket(bucket)
                    .key("f/x")
                    .send()
                    .await,
                &name,
            ),
            "get" => refused(
                client.get_object().bucket(bucket).key("f/x").send().await,
                &name,
            ),
            "delete" => refused(
                client
                    .delete_object()
                    .bucket(bucket)
                    .key("f/x")
                    .send()
                    .await,
                &name,
            ),
            "list" => refused(client.list_objects_v2().bucket(bucket).send().await, &name),
            _ => refused(
                client.list_object_versions().bucket(bucket).send().await,
                &name,
            ),
        }
    }
}

const OTHERS: [&str; 6] = [
    "recordant-derived",
    "recordant-exports",
    "recordant-digests",
    "recordant-security",
    "recordant-ledger",
    "recordant-mail",
];

/// D-122 criterion 2: someone who takes over the web app cannot put a file
/// among the checked ones, change or list them, or read what is still
/// unchecked. It reads a checked one by its name, for a download (W3.6).
#[laravel::test(app = web)]
async fn the_web_apps_keys_start_uploads_read_checked_files_and_nothing_else(
    _app: Application,
) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let storage = storage();
    assert!(storage.originals().is_err(), "it has no key that writes");
    let reader = storage.originals_reader()?;
    may_do_nothing_in(&reader, ORIGINALS, &["get"]).await;
    may_do_nothing_in(&reader, QUARANTINE, &[]).await;
    for bucket in OTHERS {
        may_do_nothing_in(&reader, bucket, &[]).await;
    }
    // It adds a digest and lists them (W5.2), adds to the Security log's
    // copy (W5.5), adds what was deleted for good and lists it (W7.4), makes
    // exports and gives them out (W9.6), gives out a searchable copy (W9.5),
    // and can take nothing away.
    let (digests, security) = (storage.digests()?, storage.security()?);
    let (ledger, exports) = (storage.ledger()?, storage.exports()?);
    let derived = storage.derived()?;
    for (key, its, may) in [
        (
            &digests,
            "recordant-digests",
            &["put", "start", "versions"][..],
        ),
        (&security, "recordant-security", &["put", "start"]),
        (&ledger, "recordant-ledger", &["put", "start", "versions"]),
        (&exports, "recordant-exports", &["put", "start", "get"]),
        (&derived, "recordant-derived", &["get"]),
    ] {
        for bucket in [ORIGINALS, QUARANTINE].into_iter().chain(OTHERS) {
            let may = if bucket == its { may } else { &[] };
            may_do_nothing_in(key, bucket, may).await;
        }
    }
    let key = storage.quarantine()?;
    may_do_nothing_in(&key, ORIGINALS, &[]).await;
    may_do_nothing_in(&key, QUARANTINE, &["put", "start", "list"]).await;
    for bucket in OTHERS {
        may_do_nothing_in(&key, bucket, &[]).await;
    }
    Ok(())
}

/// Each of the worker's keys is for its own bucket, and none may change how
/// long a removed file is kept.
#[laravel::test(app = worker)]
async fn each_of_the_workers_keys_is_for_one_bucket(_app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let storage = storage();
    let (unchecked, checked) = (storage.quarantine()?, storage.originals()?);
    // It removes an export that was withdrawn (W9.6), which it can't read,
    // and adds and removes searchable copies (W9.5) and unlocked ones, which
    // it reads instead of their files (W14.7).
    let (exports, derived) = (storage.exports()?, storage.derived()?);
    for bucket in [ORIGINALS, QUARANTINE].into_iter().chain(OTHERS) {
        let may: &[_] = if bucket == "recordant-exports" {
            &["delete", "list"]
        } else {
            &[]
        };
        may_do_nothing_in(&exports, bucket, may).await;
        let may: &[_] = if bucket == "recordant-derived" {
            &["put", "start", "get", "delete", "list"]
        } else {
            &[]
        };
        may_do_nothing_in(&derived, bucket, may).await;
    }
    // And the mail that arrived, where it puts nothing itself (W10.4).
    let mail = storage.arrived()?;
    for bucket in [ORIGINALS, QUARANTINE].into_iter().chain(OTHERS) {
        let may: &[_] = if bucket == "recordant-mail" {
            &["get", "delete", "list"]
        } else {
            &[]
        };
        may_do_nothing_in(&mail, bucket, may).await;
    }
    may_do_nothing_in(&unchecked, ORIGINALS, &[]).await;
    may_do_nothing_in(&unchecked, QUARANTINE, &["get", "delete", "list"]).await;
    may_do_nothing_in(&checked, QUARANTINE, &[]).await;
    for bucket in OTHERS {
        may_do_nothing_in(&unchecked, bucket, &[]).await;
        may_do_nothing_in(&checked, bucket, &[]).await;
    }
    refused(
        checked
            .delete_bucket_lifecycle()
            .bucket(ORIGINALS)
            .send()
            .await,
        "ending the 35 days",
    );

    let rules = checked
        .get_bucket_lifecycle_configuration()
        .bucket(ORIGINALS)
        .send()
        .await
        .expect("the rules");
    let kept: Vec<_> = rules
        .rules()
        .iter()
        .filter_map(|rule| rule.noncurrent_version_expiration()?.noncurrent_days())
        .collect();
    assert_eq!(kept, [35]);
    Ok(())
}

/// The names of what one company uploads, in both buckets, hold nothing of
/// the company, the person, the Document or the file.
#[laravel::test(app = app_with_storage)]
async fn a_name_in_storage_says_nothing(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let pair = look_alike::create().await?;
    let company = pair.a.company;
    let file = pdf(400);
    let mut names = Vec::new();
    for _ in 0..2 {
        let started = app
            .post("/uploads")
            .acting_as(&pair.both)
            .with_session(json!({ "company_id": company.to_string() }))
            .json(json!({ "filename": "lease.pdf", "mime_type": "application/pdf", "size": file.len() }))
            .await;
        started.assert_ok();
        let id = started.json()["id"].as_str().expect("id").to_owned();
        let signed = app
            .post(format!("/uploads/{id}/parts"))
            .acting_as(&pair.both)
            .with_session(json!({ "company_id": company.to_string() }))
            .json(json!({ "parts": [1] }))
            .await;
        let url = signed.json()["parts"][0]["url"]
            .as_str()
            .expect("url")
            .to_owned();
        put_part(&url, file.clone()).await?;
        app.post(format!("/uploads/{id}/complete"))
            .acting_as(&pair.both)
            .with_session(json!({ "company_id": company.to_string() }))
            .await
            .assert_ok();
        let row = db::query!(
            "SELECT u.storage_key AS sent, o.storage_key AS kept, u.document_id, o.version_id, o.sha256, c.slug, c.tin
             FROM uploads u
             JOIN companies c ON c.id = u.company_id
             JOIN versions v ON v.document_id = u.document_id
             JOIN original_files o ON o.version_id = v.id
             WHERE u.id = {id}"
        )
        .select_one()
        .await?
        .expect("the upload became a Version");
        let mut says: Vec<String> = ["document_id", "version_id", "sha256", "slug", "tin"]
            .iter()
            .filter_map(|column| row.try_get::<Option<String>>(*column).ok().flatten())
            .collect();
        says.extend([
            company.to_string(),
            id,
            "lease".to_owned(),
            ".pdf".to_owned(),
        ]);
        for name in [row.try_get::<String>("sent")?, row.try_get("kept")?] {
            for said in &says {
                assert!(
                    !name.to_lowercase().contains(&said.to_lowercase()),
                    "{name} holds {said}"
                );
            }
            assert!(
                name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'/'),
                "{name}"
            );
            names.push(name);
        }
    }
    // The same file twice has two names on its way in, and is kept once
    // (D-070): all in the company's folder.
    assert_eq!(names.iter().collect::<BTreeSet<_>>().len(), 3, "{names:?}");
    assert_eq!(names[1], names[3]);
    let (ours, theirs) = (folder_of(company).await?, folder_of(pair.b.company).await?);
    assert!(
        names
            .iter()
            .all(|name| ours.holds(name) && !theirs.holds(name))
    );
    assert_ne!(ours, theirs);
    Ok(())
}

/// A folder's name is not enough: the name must go on with a slash.
#[laravel::test]
async fn a_name_is_in_a_folder_only_with_all_of_it(_app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let folder = folder_of(pair.a.company).await?;
    let prefix = folder.prefix();
    let bare = prefix.trim_end_matches('/');
    assert!(folder.holds(&folder.new_upload()));
    for outside in [
        format!("{bare}x/file"),
        bare.to_owned(),
        format!("x{prefix}file"),
    ] {
        assert!(!folder.holds(&outside), "{outside}");
    }
    Ok(())
}

/// The largest file, as a person is told it.
#[laravel::test(app = web)]
async fn the_largest_file_is_said_in_gb_or_mb(_app: Application) -> laravel::Result<()> {
    let mut storage = storage();
    assert_eq!(storage.max_size_said(), "1 GB");
    storage.max_mib = 1500;
    assert_eq!(storage.max_size_said(), "1500 MB");
    Ok(())
}

/// Nobody learns the look-alike company's folder, by its id either: not the
/// app, not the scan worker.
#[laravel::test]
async fn a_company_finds_its_own_folder_only(_app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let (a, b) = (pair.a.company, pair.b.company);
    folder_of(a).await?;
    tenancy::within_for_worker(a, async |tx| Folder::of(tx, a).await).await?;
    for refused in [
        tenancy::within(a, async |tx| Folder::of(tx, b).await).await,
        tenancy::within_for_worker(a, async |tx| Folder::of(tx, b).await).await,
    ] {
        let why = refused.map(|_| ()).expect_err("no folder").to_string();
        assert!(why.contains("this company has no folder"), "{why}");
    }
    Ok(())
}

/// The database refuses a row that names a file of the look-alike company,
/// in every table that names one, and the app cannot change the folder.
#[laravel::test]
async fn a_row_names_a_file_of_its_own_company(_app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let (a, b) = (pair.a.company, pair.b.company);
    let by = pair.both.id;
    let (document, version) = (pair.a.documents[0], pair.a.versions[0]);
    for (whose, taken) in [(a, true), (b, false)] {
        let key = folder_of(whose).await?.new_file(document);
        let answers = [
            tenancy::within(a, async |tx| {
                let id = str::ulid();
                db::query!(
                    tx,
                    "INSERT INTO uploads (company_id, id, user_id, filename, mime_type, size_bytes, storage_key, s3_upload_id)
                     VALUES ({a}, {id}, {by}, 'a.pdf', 'application/pdf', 1, {key}, 'u')"
                )
                .insert()
                .await
                .map(drop)
            })
            .await,
            tenancy::within_for_worker(a, async |tx| {
                let id = str::ulid();
                db::query!(
                    tx,
                    "INSERT INTO derived_files (company_id, id, version_id, kind, storage_key, sha256, size_bytes, media_type)
                     VALUES ({a}, {id}, {version}, 'preview', {key}, repeat('b', 64), 5, 'image/webp')"
                )
                .insert()
                .await
                .map(drop)
            })
            .await,
            tenancy::within(a, async |tx| {
                let id = str::ulid();
                db::query!(
                    tx,
                    "INSERT INTO original_files (company_id, version_id, storage_key, sha256, size_bytes, media_type, filename)
                     VALUES ({a}, {id}, {key}, repeat('a', 64), 1, 'application/pdf', 'a.pdf')"
                )
                .insert()
                .await?;
                db::query!(
                    tx,
                    "INSERT INTO versions (company_id, id, document_id, created_by) VALUES ({a}, {id}, {document}, {by})"
                )
                .insert()
                .await
                .map(drop)
            })
            .await,
        ];
        for (at, answer) in answers.into_iter().enumerate() {
            match answer {
                Ok(()) => assert!(taken, "table {at} took another company's file"),
                Err(error) => {
                    let why = format!("{error:#}");
                    assert!(
                        !taken && why.contains("inside its company's own folder"),
                        "table {at}: {why}"
                    );
                }
            }
        }
    }

    let moved = tenancy::within(a, async |tx| {
        db::query!(
            tx,
            "UPDATE companies SET storage_folder = repeat('0', 32) WHERE id = {a}"
        )
        .update()
        .await
    })
    .await;
    let why = format!("{:#}", moved.expect_err("the folder was changed"));
    assert!(why.contains("permission denied"), "{why}");
    Ok(())
}

/// D-098c: what was deleted by mistake is gone for the app and still in
/// storage, whole.
#[laravel::test(app = worker)]
async fn a_file_deleted_by_mistake_can_be_brought_back(_app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let pair = look_alike::create().await?;
    let (a, maria) = (pair.a.company, pair.both.id);
    let document = fixtures::document(a, "Lease contract", maria).await?;
    fixtures::file(
        a,
        document,
        fixtures::folder(a, None, "Leases", false).await?,
    )
    .await?;
    let (_, key) = add(a, document, maria, b"%PDF the lease").await?;

    delete(a, maria, document, Category::CleanUp).await?;

    assert!(!is_there(&key).await?);
    assert_eq!(copies(&key).await, 2, "the file, and the mark of removal");
    let client = storage().originals()?;
    let page = client
        .list_object_versions()
        .bucket(ORIGINALS)
        .prefix(&key)
        .send()
        .await
        .expect("the copies");
    client
        .delete_object()
        .bucket(ORIGINALS)
        .key(&key)
        .version_id(page.delete_markers()[0].version_id().expect("its id"))
        .send()
        .await
        .expect("the mark is taken away");
    let back = storage().original(&key).await?.expect("it is back");
    let back = back.collect().await.expect("its body").into_bytes();
    assert_eq!(back.as_ref(), b"%PDF the lease");
    Ok(())
}

/// D-188: after a disposal or an erasure no copy stays, nor one of a Version
/// deleted by mistake from the same Document before. Another Document, and
/// the look-alike company, keep theirs.
#[laravel::test(app = worker)]
async fn what_is_erased_leaves_no_copy(_app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let pair = look_alike::create().await?;
    let (a, maria) = (pair.a.company, pair.both.id);
    let leases = fixtures::folder(a, None, "Leases", false).await?;
    for why in [Category::Disposal, Category::Erasure] {
        let (mut documents, mut keys) = (Vec::new(), Vec::new());
        for _ in 0..2 {
            let document = fixtures::document(a, "Lease contract", maria).await?;
            fixtures::file(a, document, leases).await?;
            let (first, first_key) = add(a, document, maria, b"%PDF one").await?;
            let (_, second_key) = add(a, document, maria, b"%PDF two").await?;
            // Version 1 went by mistake, some time ago.
            trash_version(a, first, maria).await?;
            let held = abilities::of(a, maria).await?;
            trash::delete_version(
                &reentered(),
                a,
                maria,
                held,
                first,
                Category::CleanUp,
                "Twice",
            )
            .await?;
            documents.push(document);
            keys.push([first_key, second_key]);
        }

        // What was made from its files and no row names any more, such as a
        // copy whose Version is gone.
        let folder = folder_of(a).await?;
        let made = tempfile::NamedTempFile::new()?;
        let mut copies_made = Vec::new();
        for document in &documents {
            let of = (&folder, *document);
            copies_made.push(storage().put_derived(of, made.path(), "text/plain").await?);
        }

        delete(a, maria, documents[0], why).await?;

        let left = [
            storage().derived_file(&copies_made[0]).await?.is_some(),
            storage().derived_file(&copies_made[1]).await?.is_some(),
        ];
        assert_eq!(left, [false, true], "{why:?}");
        assert_eq!(
            copies(&folder.of_document(documents[0])).await,
            0,
            "{why:?}"
        );
        for (key, left) in keys[0].iter().chain(&keys[1]).zip([0, 0, 2, 1]) {
            assert_eq!(copies(key).await, left, "{why:?} {key}");
        }
    }
    Ok(())
}

/// Storage lists a thousand at a time; an erasure asks for the rest too.
#[laravel::test(app = worker)]
async fn every_name_is_found_past_the_first_page(_app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let pair = look_alike::create().await?;
    let (folder, document) = (folder_of(pair.a.company).await?, str::ulid());
    let prefix = folder.of_document(document);
    let client = storage().originals()?.clone();
    let mut sending = tokio::task::JoinSet::new();
    // Each a file of its own: of many copies of one, sent at the same time,
    // the stand-in for S3 loses some.
    let expected: BTreeSet<String> = (0..1002).map(|n| format!("{prefix}{n:04}")).collect();
    for (n, key) in expected.iter().enumerate() {
        let put = client.put_object().bucket(ORIGINALS).key(key);
        sending.spawn(put.body(b"%PDF".to_vec().into()).send());
        if n % 20 == 19 {
            while let Some(sent) = sending.join_next().await {
                sent?.expect("stored");
            }
        }
    }
    while let Some(sent) = sending.join_next().await {
        sent?.expect("stored");
    }
    // Of the first only the mark is left that it was removed.
    let first = expected.first().expect("a name");
    let kept = client.head_object().bucket(ORIGINALS).key(first).send();
    let kept = kept.await.expect("there").version_id;
    for version in [None, kept] {
        let gone = client.delete_object().bucket(ORIGINALS).key(first);
        gone.set_version_id(version).send().await.expect("removed");
    }
    assert_eq!(storage().every_name(&prefix).await?, expected);
    storage().remove_every_copy(&prefix).await?;
    assert_eq!(storage().every_name(&prefix).await?, BTreeSet::new());

    // The same of what was made from files, where nothing removed is kept.
    let client = storage().derived()?.clone();
    for (n, key) in expected.iter().enumerate() {
        let put = client.put_object().bucket(DERIVED).key(key);
        sending.spawn(put.body(b"%PDF".to_vec().into()).send());
        if n % 20 == 19 {
            while let Some(sent) = sending.join_next().await {
                sent?.expect("stored");
            }
        }
    }
    while let Some(sent) = sending.join_next().await {
        sent?.expect("stored");
    }
    storage().drop_derived(&prefix).await?;
    let left = client.list_objects_v2().bucket(DERIVED).prefix(&prefix);
    assert_eq!(left.send().await.expect("a list").key_count(), Some(0));
    Ok(())
}

/// A file is used again only when storage says it is there, whole. A refusal
/// is an error, never "not there".
#[laravel::test(app = worker)]
async fn a_file_is_used_again_only_when_it_is_there(_app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let pair = look_alike::create().await?;
    let stored = store(pair.a.company, str::ulid(), b"%PDF one").await?;
    let again = async |storage: Storage, key: String, size: i64| {
        let marks = Marks::clean(Some(false));
        storage
            .use_again(&key, "a".repeat(64), size, "application/pdf", marks)
            .await
            .map(|file| file.map(|file| file.key().to_owned()))
    };
    let key = stored.key().to_owned();
    assert_eq!(again(storage(), key.clone(), 8).await?, Some(key.clone()));
    assert_eq!(again(storage(), key.clone(), 9).await?, None);
    assert_eq!(again(storage(), format!("{key}x"), 8).await?, None);
    let mut closed = storage();
    QUARANTINE.clone_into(&mut closed.originals_bucket);
    assert!(again(closed, key, 8).await.is_err());
    Ok(())
}

/// An upload that was given up twice, or that storage ended itself after its
/// days, is given up; one that storage does not let go of is not.
#[laravel::test(app = worker)]
async fn parts_that_are_gone_are_no_error_and_a_refusal_is(
    _app: Application,
) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let key = format!("{}/x", str::random(32));
    storage().drop_parts(&key, "no-such-upload").await?;
    let mut closed = storage();
    ORIGINALS.clone_into(&mut closed.quarantine_bucket);
    assert!(closed.drop_parts(&key, "no-such-upload").await.is_err());
    Ok(())
}

/// The same of a file made of one, which the worker reads to make something
/// else (W14.7).
#[laravel::test(app = worker)]
async fn a_derived_file_that_is_gone_is_no_error_and_a_refusal_is(
    _app: Application,
) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let pair = look_alike::create().await?;
    let folder = folder_of(pair.a.company).await?;
    let file = tempfile::NamedTempFile::new()?;
    std::fs::write(file.path(), b"%PDF made")?;
    let key = storage()
        .put_derived((&folder, str::ulid()), file.path(), "application/pdf")
        .await?;
    let there = storage().derived_file(&key).await?.expect("the file");
    let bytes = there.collect().await.expect("its bytes");
    assert_eq!(bytes.into_bytes().as_ref(), b"%PDF made");
    assert!(storage().derived_file(&format!("{key}x")).await?.is_none());
    let mut closed = storage();
    QUARANTINE.clone_into(&mut closed.derived_bucket);
    assert!(closed.derived_file(&key).await.is_err());
    storage().drop_derived(&key).await?;
    assert!(storage().derived_file(&key).await?.is_none());
    Ok(())
}

/// One Version alone: only its own file goes, for good or to be brought back.
#[laravel::test(app = worker)]
async fn erasing_one_version_leaves_the_others(_app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let pair = look_alike::create().await?;
    let (a, maria) = (pair.a.company, pair.both.id);
    let document = fixtures::document(a, "Lease contract", maria).await?;
    fixtures::file(
        a,
        document,
        fixtures::folder(a, None, "Leases", false).await?,
    )
    .await?;
    let (first, first_key) = add(a, document, maria, b"%PDF one").await?;
    let (second, second_key) = add(a, document, maria, b"%PDF two").await?;
    trash_version(a, first, maria).await?;
    let held = abilities::of(a, maria).await?;
    trash::delete_version(
        &reentered(),
        a,
        maria,
        held,
        first,
        Category::Erasure,
        "Asked",
    )
    .await?;
    assert_eq!(copies(&first_key).await, 0);
    assert!(is_there(&second_key).await?);

    // Deleted to clean up, it may have been a mistake.
    add(a, document, maria, b"%PDF three").await?;
    trash_version(a, second, maria).await?;
    let why = Category::CleanUp;
    trash::delete_version(&reentered(), a, maria, held, second, why, "Double").await?;
    assert!(!is_there(&second_key).await?);
    assert_eq!(copies(&second_key).await, 2, "it can be brought back");
    Ok(())
}

/// What is on legal hold cannot be deleted in storage either, by any key we
/// have, and can again once the hold is released (W11.2, D-235).
#[laravel::test(app = worker)]
async fn a_held_file_cannot_be_deleted_in_storage(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let pair = look_alike::create().await?;
    let (a, maria) = (pair.a.company, pair.both.id);
    let document = fixtures::document(a, "Lease contract", maria).await?;
    let folder = fixtures::folder(a, None, "Leases", false).await?;
    fixtures::file(a, document, folder).await?;
    let (_, first) = add(a, document, maria, b"%PDF one").await?;
    let free = fixtures::document(a, "Free", maria).await?;
    let (_, free) = add(a, free, maria, b"%PDF free").await?;
    let typed = holds::Typed {
        name: Some("Cruz case".to_owned()),
        reason: Some("They sued us".to_owned()),
        what: holds::What::Folder,
        id: Some(folder.to_string()),
    };
    // The job runs at once in tests.
    let hold = holds::place(a, maria, &typed).await?;
    // One that is added later is found by the scheduler.
    let (_, second) = add(a, document, maria, b"%PDF two").await?;
    let delete = async |key: &str| {
        let client = storage().originals().expect("the worker's key").clone();
        let asked = client.head_object().bucket(ORIGINALS).key(key).send();
        let version = asked.await.expect("there").version_id;
        let gone = client.delete_object().bucket(ORIGINALS).key(key);
        gone.set_version_id(version).send().await
    };
    app.command("holds:lock").await.assert_successful();
    for key in [&first, &second] {
        let refused = delete(key).await.expect_err("held");
        assert_eq!(refused.code(), Some("AccessDenied"));
        assert!(is_there(key).await?);
        // Nor does what erases take it, were it asked by mistake.
        assert!(storage().remove_every_copy(key).await.is_err());
        assert!(is_there(key).await?);
    }
    delete(&free).await.expect("what no hold is about");
    let held = async || {
        // In the order of the bytes, as Rust sorts them.
        db::query!(
            "SELECT storage_key FROM held_files WHERE company_id = {a} ORDER BY storage_key COLLATE \"C\""
        )
            .select_as::<(String,)>()
            .await
    };
    let mut both = vec![(first.clone(),), (second.clone(),)];
    both.sort_unstable();
    assert_eq!(held().await?, both);

    // Restored from a backup from before, the hold is told again.
    storage().hold(&first, false).await?;
    app.command("holds:lock").await.assert_successful();
    app.command(&format!("holds:lock {a} --again"))
        .await
        .assert_successful();
    assert!(delete(&first).await.is_err());

    holds::release(&reentered(), a, maria, hold, Some("It is over")).await?;
    assert_eq!(held().await?, []);
    for key in [&first, &second] {
        delete(key).await.expect("nothing holds it");
        assert_eq!(copies(key).await, 0);
    }
    // A file to hold that is not there is an error, never passed over.
    assert!(storage().hold(&first, true).await.is_err());
    storage().hold(&first, false).await
}

/// A Document deleted just before it could be let go in storage goes all the
/// same: whoever removes the file lifts the hold first.
#[laravel::test(app = worker)]
async fn removing_a_file_lifts_what_held_it(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let pair = look_alike::create().await?;
    let (a, maria) = (pair.a.company, pair.both.id);
    let document = fixtures::document(a, "Lease contract", maria).await?;
    let key = store(a, document, b"%PDF one").await?.key().to_owned();
    storage().hold(&key, true).await?;
    db::query!("INSERT INTO held_files (company_id, storage_key) VALUES ({a}, {key})")
        .insert()
        .await?;
    app.job(RemoveFiles {
        company_id: a,
        keys: vec![key.clone()],
        every_copy: true,
        erased_document: None,
    })
    .await
    .assert_succeeded();
    assert_eq!(copies(&key).await, 0);
    let left: Option<i64> = db::query!("SELECT count(*) FROM held_files")
        .scalar()
        .await?;
    assert_eq!(left, Some(0));
    Ok(())
}

/// The job never erases a Document that still has a Version.
#[laravel::test(app = worker)]
async fn a_document_with_versions_is_never_erased(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let pair = look_alike::create().await?;
    let (a, maria) = (pair.a.company, pair.both.id);
    let document = fixtures::document(a, "Lease contract", maria).await?;
    let (_, key) = add(a, document, maria, b"%PDF one").await?;
    let failed = app
        .job(RemoveFiles {
            company_id: a,
            keys: vec![key.clone()],
            every_copy: true,
            erased_document: Some(document),
        })
        .await;
    let why = failed.error().expect("it stops").to_string();
    assert!(why.contains("still has some"), "{why}");
    assert!(is_there(&key).await?);
    Ok(())
}

/// The sweep finds a planted file that no row names. It leaves what is
/// young, what a Version names, and the look-alike company's.
#[laravel::test(app = worker)]
async fn the_sweep_removes_what_no_version_names(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let pair = look_alike::create().await?;
    let (a, b, maria) = (pair.a.company, pair.b.company, pair.both.id);
    let document = fixtures::document(a, "Lease contract", maria).await?;
    let (_, named) = add(a, document, maria, b"%PDF named").await?;
    let planted = store(a, document, b"%PDF planted").await?.key().to_owned();
    let theirs = store(b, document, b"%PDF theirs").await?.key().to_owned();
    let sweep = |report_only| SweepStorage {
        company_id: a,
        report_only,
    };

    // Six days old, and then eight but only looked at.
    app.travel(6.days());
    app.job(sweep(false)).await.assert_succeeded();
    assert!(is_there(&planted).await?, "too young");
    app.travel(2.days());
    app.job(sweep(true)).await.assert_succeeded();
    assert!(is_there(&planted).await?, "only a report");

    app.job(sweep(false)).await.assert_succeeded();
    assert!(!is_there(&planted).await?);
    assert_eq!(copies(&planted).await, 2, "it can be brought back");
    assert!(is_there(&named).await?);
    assert!(is_there(&theirs).await?);
    // Again: there is nothing left to do.
    app.job(sweep(false)).await.assert_succeeded();
    assert_eq!(copies(&planted).await, 2);
    Ok(())
}

/// So many files without a Version are no leftovers: rows were lost.
#[laravel::test(app = worker)]
async fn the_sweep_stops_when_there_are_too_many(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let pair = look_alike::create().await?;
    let a = pair.a.company;
    let folder = folder_of(a).await?;
    let mut last = String::new();
    for _ in 0..101 {
        last = store(a, str::ulid(), b"%PDF").await?.key().to_owned();
    }
    app.travel(8.days());
    let sweep = || SweepStorage {
        company_id: a,
        report_only: false,
    };
    let failed = app.job(sweep()).await;
    let why = failed.error().expect("it stops").to_string();
    assert!(
        why.contains("101 files") && why.contains("too many"),
        "{why}"
    );
    assert_eq!(copies(&folder.prefix()).await, 101, "nothing was removed");

    // With one fewer they are what an ordinary bad week leaves.
    storage().remove_every_copy(&last).await?;
    app.job(sweep()).await.assert_succeeded();
    assert_eq!(
        storage()
            .files_in(&folder, Kept::Originals, None)
            .await?
            .0
            .len(),
        0
    );
    Ok(())
}

/// The command sends the worker one job for each company, or for the one
/// named, and says when there is no such company.
#[laravel::test]
async fn the_sweep_is_sent_company_by_company(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let pair = look_alike::create().await?;
    let (a, b) = (pair.a.company, pair.b.company);

    app.command("storage:sweep --report-only")
        .await
        .assert_successful()
        .assert_error_output_contains("the storage of 2 companies");
    for company in [a, b] {
        queue.assert_pushed_where::<SweepStorage>(|job| {
            job.company_id == company && job.report_only && job.queue() == "scan"
        });
    }

    app.command(&format!("storage:sweep {a}"))
        .await
        .assert_successful()
        .assert_error_output_contains("the storage of 1 company.");
    queue.assert_pushed_times::<SweepStorage>(3);
    queue.assert_pushed_where::<SweepStorage>(|job| job.company_id == a && !job.report_only);

    app.command("storage:sweep nobody")
        .await
        .assert_exit_code(1)
        .assert_error_output_contains("No company has the id nobody.");
    queue.assert_pushed_times::<SweepStorage>(3);
    Ok(())
}

#[laravel::test]
async fn the_sweep_runs_every_night(app: Application) {
    app.command("schedule:list")
        .await
        .assert_successful()
        .assert_output_contains("10 19 * * *")
        .assert_output_contains("storage:sweep");
}
