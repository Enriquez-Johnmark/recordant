//! W9.5 (D-213): a searchable copy of a scan, as PDF/A. Whoever may download
//! a Version asks for it on the Document page; the worker makes it and the
//! Original file stays the record. None is made of a signed PDF.

mod support;

use app::activity::DOWNLOAD_NOT_LOGGED;
use app::jobs::{MakeSearchable, RemoveFiles, SweepStorage};
use app::models::User;
use app::quarantine::Unchecked;
use app::searchable::{self, NOT_FOR_THIS};
use app::storage::{Folder, Marks};
use app::testing::{fixtures, reentered as proof};
use app::tools::Tools;
use app::trash::Category;
use app::{abilities, tenancy, trash};
use laravel::db;
use laravel::queue::{self, QueueFake};
use laravel::str::{self, Ulid};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::Value;
use support::folders::{Office, in_a, office};
use support::pdfs::{assert_pdf_a, place, shapes, words};
use support::reading::{copied_scan, read, sample, storage, tools, version_of};
use support::storage::{app_with_storage, storage_running};
use support::tools::tools_ready;
use support::trash::{lease, trash_version};

const PDF: &str = "application/pdf";

/// A Version of the Lease contract with `sample` as its file, read, and its
/// number.
async fn scanned(
    office: &Office,
    name: &str,
    kind: &'static str,
    marks: Marks,
) -> laravel::Result<(Ulid, i32)> {
    let version = version_of(&office.pair, &sample(name), kind, marks).await?;
    read(&office.pair, version).await?;
    let number: Option<i32> = db::query!("SELECT number FROM versions WHERE id = {version}")
        .scalar()
        .await?;
    Ok((version, number.expect("a number")))
}

async fn mixed(office: &Office) -> laravel::Result<(Ulid, i32)> {
    scanned(office, "reading/mixed.pdf", PDF, Marks::clean(Some(false))).await
}

fn address(office: &Office, number: i32) -> String {
    let (document, ..) = lease(office);
    format!("/documents/{document}/versions/{number}/searchable-copy")
}

async fn ask(app: &Application, office: &Office, user: &User, number: i32) -> TestResponse {
    app.post(address(office, number))
        .acting_as(user)
        .with_session(in_a(office))
        .await
}

async fn fetch(app: &Application, office: &Office, user: &User, number: i32) -> TestResponse {
    app.get(format!("{}/download", address(office, number)))
        .acting_as(user)
        .with_session(in_a(office))
        .await
}

/// What the Document page says of the copy of Version `number`.
async fn shown(app: &Application, office: &Office, number: i32) -> Value {
    let (document, ..) = lease(office);
    let page = app
        .get(format!("/documents/{document}"))
        .acting_as(&office.jose)
        .with_session(in_a(office))
        .await;
    let all = page
        .assert_inertia()
        .prop("versions.all")
        .cloned()
        .expect("every Version");
    let one = all
        .as_array()
        .expect("a list")
        .iter()
        .find(|one| one["number"] == number)
        .expect("the Version")
        .clone();
    one["file"]["copy"].clone()
}

/// Run the job that was sent, as the worker does.
async fn make(app: &Application, office: &Office, version: Ulid) {
    app.job(MakeSearchable {
        company_id: office.pair.a.company,
        version_id: version,
    })
    .await
    .assert_succeeded();
}

/// Every file in the bucket of the company's Derived files.
async fn kept(company: Ulid) -> laravel::Result<Vec<String>> {
    let storage = storage();
    let folder = tenancy::within(company, async |tx| Folder::of(tx, company).await).await?;
    let page = storage
        .derived()?
        .list_objects_v2()
        .bucket(&storage.derived_bucket)
        .prefix(folder.prefix())
        .send()
        .await
        .expect("the tests' key lists");
    Ok(page
        .contents()
        .iter()
        .filter_map(|file| file.key().map(ToOwned::to_owned))
        .collect())
}

/// The file of the copy of `version`, as storage has it.
async fn copy_of(version: Ulid) -> laravel::Result<Vec<u8>> {
    let key: Option<String> = db::query!(
        "SELECT storage_key FROM derived_files WHERE version_id = {version} AND kind = 'searchable'"
    )
    .scalar()
    .await?;
    let storage = storage();
    let object = storage
        .derived()?
        .get_object()
        .bucket(&storage.derived_bucket)
        .key(key.expect("its row"))
        .send()
        .await
        .map_err(app::storage::s3_error)?;
    Ok(object.body.collect().await?.to_vec())
}

fn sent(queue: &QueueFake, times: usize) {
    queue.assert_pushed_times::<MakeSearchable>(times);
}

/// Asked for, made, downloaded: each page as it looks, with its words, those
/// it had and those that were read. The Original file is as it came.
#[laravel::test(app = app_with_storage)]
async fn a_scan_gets_a_searchable_copy_as_pdf_a(app: Application) -> laravel::Result<()> {
    if !storage_running() || !tools_ready() {
        return Ok(());
    }
    let office = office().await?;
    let (version, number) = mixed(&office).await?;
    let (a, jose) = (office.pair.a.company, &office.jose);
    let (document, ..) = lease(&office);
    let original = |company: Ulid| async move {
        let row: Option<String> = db::query!(
            "SELECT json_agg(o ORDER BY version_id)::text FROM original_files o WHERE company_id = {company}"
        )
        .scalar()
        .await?;
        Ok::<_, laravel::Error>(row)
    };
    let before = original(a).await?;
    let queue = queue::fake();
    assert_eq!(shown(&app, &office, number).await, "none");
    fetch(&app, &office, jose, number).await.assert_not_found();

    // Whoever asks again while it is made, or after, gets the same one.
    for _ in 0..2 {
        ask(&app, &office, jose, number)
            .await
            .assert_redirect_to(format!("/documents/{document}"));
        assert_eq!(shown(&app, &office, number).await, "making");
    }
    fetch(&app, &office, jose, number).await.assert_not_found();
    sent(&queue, 1);
    queue.assert_pushed_where::<MakeSearchable>(|job| {
        job.company_id == a && job.version_id == version
    });
    make(&app, &office, version).await;
    assert_eq!(shown(&app, &office, number).await, "ready");
    ask(&app, &office, jose, number).await.assert_redirect();
    sent(&queue, 1);

    let copy = fetch(&app, &office, jose, number).await;
    copy.assert_ok()
        .assert_header("content-type", PDF)
        .assert_header("x-content-type-options", "nosniff")
        .assert_header("content-security-policy", "sandbox; default-src 'none'")
        .assert_header_contains("content-disposition", "attachment; ")
        .assert_header_contains("content-disposition", "file (searchable).pdf");
    let pdf = &copy_of(version).await?;
    assert!(copy.text() == String::from_utf8_lossy(pdf), "another file");
    copy.assert_header("content-length", &pdf.len().to_string());
    assert_pdf_a(pdf);
    let pages = words(pdf);
    assert_eq!(pages.len(), 3, "{pages:?}");
    for (page, word) in [(0, "KASUNDUAN"), (1, "umuupa")] {
        assert!(
            pages[page].to_lowercase().contains(&word.to_lowercase()),
            "{word} on page {page}: {}",
            pages[page]
        );
    }
    assert_eq!(pages[2].trim(), "");
    // Each word stands where the page shows it: those of the first page as in
    // the file itself, those of the second as on the picture.
    let there = |page: u32, word: &str, expected: &[f64]| {
        for (found, expected) in place(pdf, page, word).iter().zip(expected) {
            assert!(
                (found - expected).abs() < 12.0,
                "{word}: {found} is not {expected}"
            );
        }
    };
    let file = sample("reading/mixed.pdf");
    for word in ["KASUNDUAN", "deposito", "pahintulot."] {
        there(1, word, &place(&file, 1, word));
    }
    // Measured on the picture.
    there(2, "KASUNDUAN", &[17.5, 23.5, 82.0, 34.0]);
    there(2, "PAGPAPAUPA", &[98.0, 23.0, 164.0, 34.0]);

    // The record is untouched, and the log says what left.
    assert_eq!(original(a).await?, before);
    let row = db::query!(
        "SELECT action, version, actor_id FROM activity_log WHERE company_id = {a} ORDER BY id DESC LIMIT 1"
    )
    .select_one()
    .await?
    .expect("an entry");
    assert_eq!(row.try_get::<String>("action")?, "document.copy_downloaded");
    assert_eq!(row.try_get::<i32>("version")?, number);
    assert_eq!(row.try_get::<i64>("actor_id")?, jose.id);
    let stored = db::query!(
        "SELECT sha256, size_bytes FROM derived_files WHERE version_id = {version} AND kind = 'searchable'"
    )
    .select_one()
    .await?
    .expect("its row");
    use sha2::Digest;
    assert_eq!(
        stored.try_get::<String>("sha256")?,
        hex::encode(sha2::Sha256::digest(pdf))
    );

    // Nothing goes out that is not logged.
    db::query!("REVOKE INSERT ON activity_log FROM recordant_app")
        .statement()
        .await?;
    let answer = fetch(&app, &office, jose, number).await;
    answer.assert_status(503).assert_see(DOWNLOAD_NOT_LOGGED);
    assert!(!answer.text().contains("%PDF"));
    Ok(())
}

/// A photo and a TIFF with several pages are scans too.
#[laravel::test(app = app_with_storage)]
async fn photos_get_one_too(app: Application) -> laravel::Result<()> {
    if !storage_running() || !tools_ready() {
        return Ok(());
    }
    let office = office().await?;
    let _queue = queue::fake();
    for (name, kind, expected) in [
        (
            "reading/invoice-straight.jpg",
            "image/jpeg",
            &["invoice"][..],
        ),
        (
            "reading/two-scans.tiff",
            "image/tiff",
            &["invoice", "kasunduan"],
        ),
    ] {
        let (version, number) = scanned(&office, name, kind, Marks::clean(None)).await?;
        ask(&app, &office, &office.jose, number)
            .await
            .assert_redirect();
        make(&app, &office, version).await;
        fetch(&app, &office, &office.jose, number).await.assert_ok();
        let copy = copy_of(version).await?;
        assert_pdf_a(&copy);
        let found = words(&copy);
        assert_eq!(found.len(), expected.len(), "{name}");
        for (page, word) in found.iter().zip(expected) {
            assert!(page.to_lowercase().contains(word), "{name}: {page}");
        }
        // The two scans differ in shape, so each page shows its own.
        if kind == "image/tiff" {
            let shapes = shapes(&copy);
            for (shape, own) in shapes.iter().zip([600.0 / 1125.0, 675.0 / 1125.0]) {
                assert!((shape - own).abs() < 0.01, "{shapes:?}");
            }
            assert_eq!(shapes.len(), 2);
        }
    }
    Ok(())
}

/// A signed PDF never has a copy, nor has one nobody could check for a
/// signature: not when someone asks, not from the job, not in the database.
#[laravel::test(app = app_with_storage)]
async fn no_copy_is_made_of_a_signed_pdf(app: Application) -> laravel::Result<()> {
    if !storage_running() || !tools_ready() {
        return Ok(());
    }
    let office = office().await?;
    let a = office.pair.a.company;
    let queue = queue::fake();
    for signed in [Some(true), None] {
        // As the scan of a contract somebody signed on a screen.
        let marks = Marks::clean(signed);
        let (version, number) = scanned(&office, "reading/scan.pdf", PDF, marks).await?;
        assert_eq!(shown(&app, &office, number).await, Value::Null);
        ask(&app, &office, &office.jose, number)
            .await
            .assert_invalid_messages(&[("copy", NOT_FOR_THIS)]);
        sent(&queue, 0);

        db::query!(
            "INSERT INTO searchable_copies (company_id, version_id) VALUES ({a}, {version})"
        )
        .insert()
        .await?;
        make(&app, &office, version).await;
        fetch(&app, &office, &office.jose, number)
            .await
            .assert_not_found();
        assert_eq!(state(version).await?.as_deref(), Some("failed"));
        assert_eq!(kept(a).await?, Vec::<String>::new());

        let id = str::ulid();
        let by_hand = tenancy::within_for_worker(a, async |tx| {
            db::query!(
                tx,
                "INSERT INTO derived_files (company_id, id, version_id, kind, storage_key, sha256, size_bytes, media_type)
                 VALUES ({a}, {id}, {version}, 'searchable', (SELECT storage_folder FROM companies) || '/x', repeat('a', 64), 1, 'application/pdf')"
            )
            .insert()
            .await
        })
        .await;
        let error = format!("{:#}", by_hand.expect_err("refused"));
        assert!(
            error.contains("no PDF is made from a signed or unchecked PDF"),
            "{error}"
        );
    }
    Ok(())
}

async fn state(version: Ulid) -> laravel::Result<Option<String>> {
    db::query!("SELECT state FROM searchable_copies WHERE version_id = {version}")
        .scalar()
        .await
}

/// None is offered of a file that has nothing to gain by it, or that we
/// cannot make it of.
#[laravel::test(app = app_with_storage)]
async fn what_can_have_none_is_offered_none(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let (document, ..) = lease(&office);
    let queue = queue::fake();
    let mut number = 2;
    for (what, change) in [
        ("nothing is wrong with it", ""),
        (
            "every page has words of its own",
            "UPDATE page_texts SET read_from = 'file', sure = NULL",
        ),
        (
            "it was read before we kept the places",
            "DELETE FROM page_places",
        ),
        (
            "a page of it was",
            "INSERT INTO page_texts (company_id, version_id, page, body, read_from, sure)
             SELECT company_id, version_id, 2, 'x', 'picture', 90 FROM page_places",
        ),
        (
            "it is being read",
            "UPDATE version_texts SET state = 'reading'",
        ),
        (
            "it is longer than we read",
            "UPDATE version_texts SET pages = 2",
        ),
        (
            "it is too long for a copy",
            "UPDATE version_texts SET pages = 501, pages_done = 501",
        ),
        (
            "nothing is wrong with it",
            "UPDATE version_texts SET pages = 500, pages_done = 500",
        ),
        (
            "it is no longer what was stored",
            "INSERT INTO fixity_checks (company_id, version_id, checked_at, outcome)
             SELECT company_id, version_id, now(), 'changed' FROM page_places",
        ),
        (
            "a virus was found in it since",
            "INSERT INTO virus_checks (company_id, version_id, checked_at, virus, found_at)
             SELECT company_id, version_id, now(), 'Eicar', now() FROM page_places",
        ),
    ] {
        let version = copied_scan(a, document, office.jose.id).await?;
        number += 1;
        if !change.is_empty() {
            let sql = format!("{change} WHERE version_id = '{version}'");
            db::transaction(async |tx| tx.query(db::AssertSqlSafe(sql)).unprepared().await).await?;
        }
        let has_one = what == "nothing is wrong with it";
        let expected = if has_one { "ready".into() } else { Value::Null };
        assert_eq!(shown(&app, &office, number).await, expected, "{what}");
        if has_one {
            continue;
        }
        ask(&app, &office, &office.jose, number)
            .await
            .assert_invalid_messages(&[("copy", NOT_FOR_THIS)]);
        fetch(&app, &office, &office.jose, number)
            .await
            .assert_not_found();
    }
    sent(&queue, 0);

    // Let in by an admin without a whole check (D-193): not even looked at.
    let marks = Marks {
        digitally_signed: Some(false),
        signature: None,
        unchecked: Some(Unchecked::Unfinished),
    };
    if storage_running() {
        let version = version_of(&office.pair, b"%PDF-1.7", PDF, marks).await?;
        db::query!(
            "INSERT INTO version_texts (company_id, version_id, state, pages, pages_done) VALUES ({a}, {version}, 'read', 1, 1)"
        )
        .insert()
        .await?;
        db::query!(
            "WITH page AS (INSERT INTO page_texts (company_id, version_id, page, body, read_from, sure)
                 VALUES ({a}, {version}, 1, 'x', 'picture', 90) RETURNING company_id, version_id, page)
             INSERT INTO page_places (company_id, version_id, page, places) SELECT *, '[]' FROM page"
        )
        .insert()
        .await?;
        assert_eq!(shown(&app, &office, number + 1).await, Value::Null);
    }
    Ok(())
}

/// It is for whoever may download, of what they may know of: the same rules
/// as the file itself.
#[laravel::test(app = app_with_storage)]
async fn only_whoever_may_download_the_version_may(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let (document, ..) = lease(&office);
    let version = copied_scan(a, document, office.jose.id).await?;
    fixtures::role(a, "Reader", &["use", "download"]).await?;
    fixtures::role(a, "Looker", &["use"]).await?;
    let rico = fixtures::user("Rico Yap", "rico@delacruz.test").await?;
    let lita = fixtures::user("Lita Go", "lita@delacruz.test").await?;
    fixtures::member(a, rico.id, "Reader").await?;
    fixtures::member(a, lita.id, "Looker").await?;
    let _queue = queue::fake();

    // Nobody hears of a Folder they can't open, and with View of no Draft.
    ask(&app, &office, &rico, 3).await.assert_not_found();
    for person in [&rico, &lita] {
        fixtures::grant_person(a, office.contracts, person.id, "view").await?;
    }
    ask(&app, &office, &rico, 3).await.assert_not_found();
    fetch(&app, &office, &rico, 3).await.assert_not_found();
    fixtures::state(a, version, "official").await?;
    ask(&app, &office, &rico, 3).await.assert_redirect();
    // There is no such file in storage, which comes after the check.
    fetch(&app, &office, &rico, 3).await.assert_status(503);

    // Without the ability, never.
    ask(&app, &office, &lita, 3).await.assert_forbidden();
    fetch(&app, &office, &lita, 3).await.assert_forbidden();

    // From Trash, nothing.
    fixtures::state(a, version, "withdrawn").await?;
    trash_version(a, version, office.jose.id).await?;
    ask(&app, &office, &office.jose, 3).await.assert_not_found();
    fetch(&app, &office, &office.jose, 3)
        .await
        .assert_not_found();

    // Another company's is nowhere, for someone who works for both.
    let b = office.pair.b.company;
    let theirs = *office.pair.b.documents.last().expect("one");
    copied_scan(b, theirs, office.pair.both.id).await?;
    for call in [
        app.post(format!("/documents/{theirs}/versions/3/searchable-copy")),
        app.get(format!(
            "/documents/{theirs}/versions/3/searchable-copy/download"
        )),
    ] {
        call.acting_as(&office.pair.both)
            .with_session(in_a(&office))
            .await
            .assert_not_found();
    }
    Ok(())
}

/// Text that was read again is on the next copy, which takes the place of
/// the one before.
#[laravel::test(app = app_with_storage)]
async fn text_read_again_makes_it_anew(app: Application) -> laravel::Result<()> {
    if !storage_running() || !tools_ready() {
        return Ok(());
    }
    let office = office().await?;
    let a = office.pair.a.company;
    let (version, number) = mixed(&office).await?;
    let queue = queue::fake();
    ask(&app, &office, &office.jose, number)
        .await
        .assert_redirect();
    make(&app, &office, version).await;
    let first = kept(a).await?;
    assert_eq!(first.len(), 1);

    db::query!(
        "UPDATE version_texts SET updated_at = updated_at + interval '1 microsecond' WHERE version_id = {version}"
    )
    .update()
    .await?;
    db::query!(
        r#"UPDATE page_places SET places = '[["Pagbabago", 1000, 1000, 0, 2000, 300]]' WHERE version_id = {version}"#
    )
    .update()
    .await?;
    assert_eq!(shown(&app, &office, number).await, "none");
    fetch(&app, &office, &office.jose, number)
        .await
        .assert_not_found();
    ask(&app, &office, &office.jose, number)
        .await
        .assert_redirect();
    sent(&queue, 2);
    make(&app, &office, version).await;
    let second = kept(a).await?;
    assert_eq!(second.len(), 1);
    assert_ne!(first, second);
    let copy = copy_of(version).await?;
    assert_eq!(words(&copy)[1].trim(), "Pagbabago");
    // Sent twice, made once.
    make(&app, &office, version).await;
    assert_eq!(kept(a).await?, second);
    Ok(())
}

fn with_broken_tools() -> Application {
    support::storage::configure_with_storage()
        .with_envs([("READER_IMAGE", "recordant/no-such-image")])
        .create()
}

/// What cannot be made says so, and can be asked for again.
#[laravel::test(app = app_with_storage)]
async fn one_that_cannot_be_made_says_so(app: Application) -> laravel::Result<()> {
    if !storage_running() || !tools_ready() {
        return Ok(());
    }
    let office = office().await?;
    let a = office.pair.a.company;
    let (version, number) = mixed(&office).await?;
    let queue = queue::fake();
    ask(&app, &office, &office.jose, number)
        .await
        .assert_redirect();
    // Another file lies there now, which would make a copy as well as the one
    // that was stored: nothing is made of it.
    let key: Option<String> =
        db::query!("SELECT storage_key FROM original_files WHERE version_id = {version}")
            .scalar()
            .await?;
    let (storage, key) = (storage(), key.expect("a key"));
    let put = async |content: Vec<u8>| {
        storage
            .originals()?
            .put_object()
            .bucket(&storage.originals_bucket)
            .key(&key)
            .body(content.into())
            .send()
            .await
            .map_err(app::storage::s3_error)
    };
    let mut other = sample("reading/mixed.pdf");
    other.extend_from_slice(b"\n% not what was stored\n");
    put(other).await?;
    make(&app, &office, version).await;
    assert_eq!(shown(&app, &office, number).await, "failed");
    fetch(&app, &office, &office.jose, number)
        .await
        .assert_not_found();
    assert_eq!(kept(a).await?, Vec::<String>::new());

    // Once it is back, whoever asks again gets it.
    put(sample("reading/mixed.pdf")).await?;
    ask(&app, &office, &office.jose, number)
        .await
        .assert_redirect();
    sent(&queue, 2);
    assert_eq!(shown(&app, &office, number).await, "making");
    make(&app, &office, version).await;
    assert_eq!(shown(&app, &office, number).await, "ready");
    Ok(())
}

/// Without a container the job tries again, and after the last time says it
/// could not be made.
#[laravel::test(app = with_broken_tools)]
async fn without_the_tools_it_is_tried_again(app: Application) -> laravel::Result<()> {
    if !storage_running() || !tools_ready() {
        return Ok(());
    }
    let office = office().await?;
    let version = version_of(
        &office.pair,
        &sample("reading/mixed.pdf"),
        PDF,
        Marks::clean(Some(false)),
    )
    .await?;
    let a = office.pair.a.company;
    for sql in [
        format!(
            "INSERT INTO version_texts (company_id, version_id, state, pages, pages_done) VALUES ('{a}', '{version}', 'read', 1, 1)"
        ),
        format!(
            "INSERT INTO page_texts (company_id, version_id, page, body, read_from, sure) VALUES ('{a}', '{version}', 1, 'x', 'picture', 90)"
        ),
        format!(
            "INSERT INTO page_places (company_id, version_id, page, places) VALUES ('{a}', '{version}', 1, '[]')"
        ),
        format!(
            "INSERT INTO searchable_copies (company_id, version_id) VALUES ('{a}', '{version}')"
        ),
    ] {
        db::transaction(async |tx| tx.query(db::AssertSqlSafe(sql)).unprepared().await).await?;
    }
    let broken: Tools = tools();
    assert!(
        searchable::make(&storage(), &broken, (a, version))
            .await
            .is_err()
    );
    assert_eq!(state(version).await?.as_deref(), Some("waiting"));
    let job = || MakeSearchable {
        company_id: a,
        version_id: version,
    };
    app.job(job()).await.assert_failed();
    assert_eq!(state(version).await?.as_deref(), Some("waiting"));
    // Sent in a test, where a job has one try.
    job().dispatch().await.ok();
    assert_eq!(state(version).await?.as_deref(), Some("failed"));
    assert_eq!(kept(a).await?, Vec::<String>::new());
    Ok(())
}

/// A copy goes with its Version: with a permanent delete, even one that comes
/// while it is made, and with the nightly look for what no row names.
#[laravel::test(app = app_with_storage)]
async fn it_goes_with_its_version(app: Application) -> laravel::Result<()> {
    if !storage_running() || !tools_ready() {
        return Ok(());
    }
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, &office.pair.both);
    let queue = queue::fake();
    let (version, number) = mixed(&office).await?;
    ask(&app, &office, &office.jose, number)
        .await
        .assert_redirect();
    make(&app, &office, version).await;
    let copy = kept(a).await?;
    assert_eq!(copy.len(), 1);

    // One that no row names, and one that a row does.
    let stray = tempfile::NamedTempFile::new()?;
    std::fs::write(stray.path(), b"x")?;
    let folder = tenancy::within(a, async |tx| Folder::of(tx, a).await).await?;
    let (document, ..) = lease(&office);
    let stray = storage()
        .put_derived((&folder, document), stray.path(), PDF)
        .await?;
    app.travel(8.days());
    app.job(SweepStorage {
        company_id: a,
        report_only: false,
    })
    .await
    .assert_succeeded();
    assert_eq!(kept(a).await?, copy, "not {stray}");

    trash_version(a, version, maria.id).await?;
    let rights = abilities::of(a, maria.id).await?;
    trash::delete_version(
        &proof(),
        a,
        maria.id,
        rights,
        version,
        Category::Erasure,
        "Asked",
    )
    .await?;
    queue.assert_pushed_where::<RemoveFiles>(|job| job.keys.contains(&copy[0]));
    app.job(RemoveFiles {
        company_id: a,
        keys: copy,
        every_copy: true,
        erased_document: None,
    })
    .await
    .assert_succeeded();
    assert_eq!(kept(a).await?, Vec::<String>::new());

    // Deleted while the copy of it is made: nothing stays behind.
    let (version, number) = mixed(&office).await?;
    ask(&app, &office, &office.jose, number)
        .await
        .assert_redirect();
    let (storage, tools) = (storage(), tools());
    let making = searchable::make(&storage, &tools, (a, version));
    let deleting = async {
        // Once it was asked what to make.
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        trash_version(a, version, maria.id).await?;
        trash::delete_version(
            &proof(),
            a,
            maria.id,
            rights,
            version,
            Category::Erasure,
            "Asked",
        )
        .await
    };
    let (made, deleted) = tokio::join!(making, deleting);
    deleted?;
    made?;
    // On a slow machine the copy may be there before the delete comes, which
    // then names it for the job that removes files.
    for key in kept(a).await? {
        queue.assert_pushed_where::<RemoveFiles>(|job| job.keys.contains(&key));
    }
    let rows: Option<i64> = db::query!(
        "SELECT count(*) FROM derived_files WHERE company_id = {a} AND version_id = {version}"
    )
    .scalar()
    .await?;
    assert_eq!(rows, Some(0));
    Ok(())
}
