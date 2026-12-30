//! W14.7 (D-219): a file that opens only with a password is unlocked by
//! someone who knows it. The Original file stays as it came; beside it is a
//! copy without the password, which was checked for viruses, is found by
//! search and can be downloaded. The password itself is nowhere.

mod support;

use app::jobs::{MakePictures, ReadVersion, UnlockFile};
use app::mail::VirusUnlocked;
use app::models::User;
use app::quarantine::Unchecked;
use app::search::Postgres;
use app::storage::{Folder, Marks};
use app::testing::{fixtures, reentered as proof};
use app::tools::Tools;
use app::trash::Category;
use app::unlocking::{self, NOT_FOR_THIS, SIGNED};
use app::viruses::INFECTED;
use app::{abilities, tenancy, trash, versions};
use laravel::db;
use laravel::mail;
use laravel::queue::{self, QueueFake};
use laravel::str::Ulid;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::antivirus::stand_in_with;
use support::folders::{Office, in_a, logged, office};
use support::logs::Logs;
use support::reading::{pages, progress, read, read_whole, sample, storage, version_of};
use support::storage::{
    app_with_storage, app_without_scanner, configure_with_storage, storage_running,
};
use support::tools::tools_ready;
use support::trash::{lease, trash_version};

const PDF: &str = "application/pdf";
const OFFICE: &str = "application/x-ole-storage";
const DOCX: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.document";
/// What opens each file in `tests/files/unlocking/`.
const PASSWORD: &str = "Blue Lamp 7";

/// A Version of the Lease contract whose file has a password, which an admin
/// let in, and its number.
async fn locked(office: &Office, name: &str) -> laravel::Result<(Ulid, i32)> {
    let pdf = name.ends_with(".pdf");
    let marks = Marks {
        digitally_signed: pdf.then_some(false),
        signature: None,
        unchecked: Some(Unchecked::Password),
    };
    let kind = if pdf { PDF } else { OFFICE };
    with_marks(office, &format!("unlocking/{name}"), kind, marks).await
}

async fn with_marks(
    office: &Office,
    name: &str,
    kind: &'static str,
    marks: Marks,
) -> laravel::Result<(Ulid, i32)> {
    let version = version_of(&office.pair, &sample(name), kind, marks).await?;
    let number: Option<i32> = db::query!("SELECT number FROM versions WHERE id = {version}")
        .scalar()
        .await?;
    Ok((version, number.expect("a number")))
}

fn address(office: &Office, number: i32) -> String {
    let (document, ..) = lease(office);
    format!("/documents/{document}/versions/{number}/unlocked-copy")
}

async fn give(
    app: &Application,
    office: &Office,
    user: &User,
    number: i32,
    password: &str,
) -> TestResponse {
    app.post(address(office, number))
        .acting_as(user)
        .with_session(in_a(office))
        .form(json!({ "password": password }))
        .await
}

async fn take_back(app: &Application, office: &Office, user: &User, number: i32) -> TestResponse {
    app.delete(address(office, number))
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

async fn fetch_original(
    app: &Application,
    office: &Office,
    user: &User,
    number: i32,
) -> TestResponse {
    let (document, ..) = lease(office);
    app.get(format!("/documents/{document}/versions/{number}/download"))
        .acting_as(user)
        .with_session(in_a(office))
        .await
}

async fn fetch_page(app: &Application, office: &Office, user: &User, number: i32) -> TestResponse {
    let (document, ..) = lease(office);
    app.get(format!("/documents/{document}/versions/{number}/pages/1"))
        .acting_as(user)
        .with_session(in_a(office))
        .await
}

/// Do what the job that was sent does, as the worker.
async fn work(app: &Application, office: &Office, version: Ulid) {
    app.job(UnlockFile {
        company_id: office.pair.a.company,
        version_id: version,
    })
    .await
    .assert_succeeded();
}

/// What the Document page says of the file of Version `number`, to `user`.
async fn shown(app: &Application, office: &Office, user: &User, number: i32) -> Value {
    let (document, ..) = lease(office);
    let page = app
        .get(format!("/documents/{document}"))
        .acting_as(user)
        .with_session(in_a(office))
        .await;
    let page = page.assert_inertia();
    if let Some(all) = page.prop("versions.all").and_then(Value::as_array) {
        let one = all.iter().find(|one| one["number"] == number);
        return one.expect("the Version")["file"]["unlock"].clone();
    }
    page.prop("versions.official.file.unlock")
        .cloned()
        .expect("the Official Version")
}

fn said(state: &str, reason: Option<&str>) -> Value {
    json!({ "state": state, "reason": reason, "virus": null, "signed": false })
}

/// The state and reason of `version`, and whether a password waits.
async fn row(version: Ulid) -> laravel::Result<Option<(String, Option<String>, bool)>> {
    let row = db::query!(
        "SELECT state, reason, sealed IS NOT NULL AS waits FROM unlockings WHERE version_id = {version}"
    )
    .select_one()
    .await?;
    row.map(|row| {
        Ok((
            row.try_get("state")?,
            row.try_get("reason")?,
            row.try_get("waits")?,
        ))
    })
    .transpose()
}

fn failed(reason: &str) -> Option<(String, Option<String>, bool)> {
    Some(("failed".to_owned(), Some(reason.to_owned()), false))
}

/// The names of the Derived files of `version`, and those that storage has
/// of the company.
async fn copies(company: Ulid, version: Ulid) -> laravel::Result<(Vec<String>, Vec<String>)> {
    let rows = db::query!("SELECT storage_key FROM derived_files WHERE version_id = {version}")
        .select()
        .await?;
    let named: Vec<String> = rows
        .iter()
        .map(|row| row.try_get("storage_key"))
        .collect::<Result<_, _>>()?;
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
    let there = page.contents().iter();
    let there = there.filter_map(|file| file.key().map(ToOwned::to_owned));
    Ok((named, there.collect()))
}

async fn found(office: &Office, words: &str) -> laravel::Result<usize> {
    let company = office.pair.a.company;
    let titles = support::search::titles(&Postgres, company, office.jose.id, words).await?;
    Ok(titles.len())
}

/// Mark it Official: then someone with View knows of it.
async fn official(office: &Office, version: Ulid) -> laravel::Result<()> {
    let maria = office.pair.both.id;
    versions::mark_official(office.pair.a.company, maria, version, None).await?;
    Ok(())
}

/// Someone of company A whose role downloads, with View on the Folder.
async fn reader(office: &Office) -> laravel::Result<User> {
    let a = office.pair.a.company;
    fixtures::role(a, "Reader", &["use", "download"]).await?;
    let user = fixtures::user("Rosa Diaz", "rosa@delacruz.test").await?;
    fixtures::member(a, user.id, "Reader").await?;
    fixtures::grant_person(a, office.contracts, user.id, "view").await?;
    Ok(user)
}

fn sent(queue: &QueueFake, times: usize) {
    queue.assert_pushed_times::<UnlockFile>(times);
}

#[laravel::test(app = app_with_storage)]
async fn whoever_knows_the_password_unlocks_a_pdf(app: Application) -> laravel::Result<()> {
    if !storage_running() || !tools_ready() {
        return Ok(());
    }
    let office = office().await?;
    let (version, number) = locked(&office, "invoice.pdf").await?;
    let (a, jose) = (office.pair.a.company, &office.jose);
    let (document, ..) = lease(&office);
    let queue = queue::fake();
    assert_eq!(shown(&app, &office, jose, number).await, said("none", None));
    fetch(&app, &office, jose, number).await.assert_not_found();

    // A wrong one: nothing comes of it, and it can be tried again.
    give(&app, &office, jose, number, "blue lamp 7")
        .await
        .assert_redirect_to(format!("/documents/{document}"));
    assert_eq!(
        shown(&app, &office, jose, number).await,
        said("waiting", None)
    );
    sent(&queue, 1);
    queue.assert_pushed_where::<UnlockFile>(|job| {
        job.company_id == a && job.version_id == version && job.queue() == "read"
    });
    work(&app, &office, version).await;
    assert_eq!(row(version).await?, failed("wrong_password"));
    let wrong = said("failed", Some("wrong_password"));
    assert_eq!(shown(&app, &office, jose, number).await, wrong);
    assert_eq!(copies(a, version).await?.0.len(), 0);
    assert!(logged(a, "version.unlocked").await?.is_empty());

    // The right one. Whoever asks again while it waits changes nothing.
    for password in [PASSWORD, "blue lamp 7"] {
        give(&app, &office, jose, number, password)
            .await
            .assert_redirect();
    }
    sent(&queue, 2);
    fetch(&app, &office, jose, number).await.assert_not_found();
    work(&app, &office, version).await;
    assert_eq!(row(version).await?, Some(("ready".to_owned(), None, false)));
    assert_eq!(
        shown(&app, &office, jose, number).await,
        said("ready", None)
    );
    give(&app, &office, jose, number, PASSWORD)
        .await
        .assert_redirect();
    sent(&queue, 2);
    let unlocked = logged(a, "version.unlocked").await?;
    assert_eq!(unlocked, [(version, jose.id, json!({ "number": number }))]);

    // It is read now, and found by its words.
    queue.assert_pushed_where::<ReadVersion>(|job| job.version_id == version && !job.later);
    assert_eq!(found(&office, "Rizal Avenue").await?, 0);
    let waits: Option<i64> =
        db::query!("SELECT count(*) FROM version_texts WHERE version_id = {version}")
            .scalar()
            .await?;
    assert_eq!(waits, Some(1), "it waits to be read");
    read(&office.pair, version).await?;
    assert_eq!(progress(version).await?, read_whole(1));
    assert!(pages(version).await?[0].0.contains("Rizal Avenue"));
    assert_eq!(found(&office, "Rizal Avenue").await?, 1);

    // The copy opens without a password; the file itself is as it came.
    let copy = fetch(&app, &office, jose, number).await;
    copy.assert_ok()
        .assert_header("content-type", PDF)
        .assert_header("content-security-policy", "sandbox; default-src 'none'")
        .assert_header_contains("content-disposition", "attachment; ")
        .assert_header_contains("content-disposition", "file (unlocked)");
    let text = copy.text();
    assert!(text.starts_with("%PDF-") && !text.contains("/Encrypt"));
    let downloaded = logged(a, "document.unlocked_downloaded").await?;
    assert_eq!(downloaded.len(), 1);
    let original = fetch_original(&app, &office, jose, number).await;
    let before = String::from_utf8_lossy(&sample("unlocking/invoice.pdf")).into_owned();
    assert!(original.text() == before, "another file");
    Ok(())
}

#[laravel::test(app = app_with_storage)]
async fn an_office_file_is_unlocked_too(app: Application) -> laravel::Result<()> {
    if !storage_running() || !tools_ready() {
        return Ok(());
    }
    let office = office().await?;
    let (version, number) = locked(&office, "contract.docx").await?;
    let jose = &office.jose;
    let _queue = queue::fake();
    give(&app, &office, jose, number, "Blue Lamp 7 ")
        .await
        .assert_redirect();
    work(&app, &office, version).await;
    // A space at the end is part of it.
    assert_eq!(row(version).await?, failed("wrong_password"));
    give(&app, &office, jose, number, PASSWORD)
        .await
        .assert_redirect();
    work(&app, &office, version).await;
    let copy = fetch(&app, &office, jose, number).await;
    copy.assert_ok().assert_header("content-type", DOCX);
    assert!(copy.text() == String::from_utf8_lossy(&sample("formats/letter.docx")));
    read(&office.pair, version).await?;
    assert_eq!(progress(version).await?.expect("a row").0, "read");
    assert!(!pages(version).await?[0].0.is_empty());
    Ok(())
}

/// Where a job waits for the worker, as on a server.
fn app_with_a_queue() -> Application {
    configure_with_storage()
        .with_env("QUEUE_CONNECTION", "database")
        .create()
}

/// Every row of every table, as text.
async fn everything() -> laravel::Result<String> {
    let tables = db::query!(
        "SELECT table_name::text AS name FROM information_schema.tables
         WHERE table_schema = 'public' AND table_type = 'BASE TABLE'"
    )
    .select()
    .await?;
    let mut all = String::new();
    for table in tables {
        let name: String = table.try_get("name")?;
        let rows: Option<String> = db::transaction(async |tx| {
            let sql = format!("SELECT coalesce(string_agg(t::text, E'\\n'), '') FROM \"{name}\" t");
            tx.query(db::AssertSqlSafe(sql)).scalar().await
        })
        .await?;
        all.push_str(&rows.unwrap_or_default());
    }
    Ok(all)
}

/// Not while it waits, not after, and not when it was refused.
#[laravel::test(app = app_with_a_queue)]
async fn the_password_is_nowhere(app: Application) -> laravel::Result<()> {
    if !storage_running() || !tools_ready() {
        return Ok(());
    }
    let office = office().await?;
    let (version, number) = locked(&office, "invoice.pdf").await?;
    let (_, _, plain) = lease(&office);
    let plain: Option<i32> = db::query!("SELECT number FROM versions WHERE id = {plain}")
        .scalar()
        .await?;
    let hidden = [PASSWORD.to_owned(), hex::encode(PASSWORD)];
    let logs = Logs::start();
    let nowhere = async |when: &str| {
        let (kept, lines) = (everything().await?, logs.text());
        assert!(kept.contains(&version.to_string()) && lines.len() > 100);
        for one in &hidden {
            assert!(!kept.contains(one), "in the database {when}");
            assert!(!lines.contains(one), "in the log {when}");
        }
        Ok::<_, laravel::Error>(())
    };
    // The job as it is in the queue, not a fake one.
    give(&app, &office, &office.jose, number, PASSWORD)
        .await
        .assert_redirect();
    assert!(row(version).await?.expect("a row").2);
    Box::pin(nowhere("while it waits")).await?;
    work(&app, &office, version).await;
    assert_eq!(row(version).await?, Some(("ready".to_owned(), None, false)));
    Box::pin(nowhere("after")).await?;

    // Sent back to the form, it is not typed in there again.
    let refused = give(&app, &office, &office.jose, plain.expect("one"), PASSWORD).await;
    refused.assert_invalid(&["password"]);
    refused.assert_session_missing_input("password");
    Box::pin(nowhere("when it was refused")).await?;

    // The web app can write one there, and not read it.
    let read = tenancy::within(office.pair.a.company, async |tx| {
        db::query!(tx, "SET LOCAL ROLE recordant_app")
            .statement()
            .await?;
        tx.query("SELECT sealed FROM unlockings").select().await
    })
    .await;
    let read = read.expect_err("refused").to_string();
    assert!(read.contains("permission denied"), "{read}");
    Ok(())
}

/// It fits the one Version it was given for, and the key of these servers.
#[laravel::test(app = app_with_storage)]
async fn a_waiting_password_opens_nowhere_else(app: Application) -> laravel::Result<()> {
    if !storage_running() || !tools_ready() {
        return Ok(());
    }
    let office = office().await?;
    let (version, number) = locked(&office, "invoice.pdf").await?;
    let (other, other_number) = locked(&office, "invoice.pdf").await?;
    let _queue = queue::fake();
    for number in [number, other_number] {
        give(&app, &office, &office.jose, number, PASSWORD)
            .await
            .assert_redirect();
    }
    db::query!(
        "UPDATE unlockings SET sealed = (SELECT sealed FROM unlockings WHERE version_id = {other})
         WHERE version_id = {version}"
    )
    .update()
    .await?;
    let config = laravel::config();
    let settings = (
        &storage(),
        config.section::<Tools>(),
        config.section::<app::antivirus::Antivirus>(),
        config.section::<unlocking::Sealing>(),
    );
    let a = office.pair.a.company;
    let moved = unlocking::work(settings, (a, version)).await;
    let moved = moved.expect_err("moved").to_string();
    assert!(moved.contains("does not open"), "{moved}");
    let another = unlocking::Sealing {
        key: Some("another-key-than-these-servers-have".to_owned()),
    };
    let with = (settings.0, settings.1, settings.2, &another);
    let elsewhere = unlocking::work(with, (a, other)).await;
    assert!(elsewhere.is_err(), "with another key");
    let (none, password) = (unlocking::Sealing { key: None }, PASSWORD.into());
    let none = unlocking::ask(
        &none,
        a,
        office.jose.id,
        (lease(&office).0, number),
        &password,
    );
    assert!(none.await.is_ok(), "it waits already, so nothing is sealed");
    unlocking::work(settings, (a, other)).await?;
    assert_eq!(row(other).await?, Some(("ready".to_owned(), None, false)));
    Ok(())
}

/// Changing the Document and downloading are both needed to give a password
/// or to take the copy away; having the copy needs what the file itself does.
#[laravel::test(app = app_with_storage)]
async fn who_unlocks_and_who_downloads(app: Application) -> laravel::Result<()> {
    if !storage_running() || !tools_ready() {
        return Ok(());
    }
    let office = office().await?;
    let rosa = reader(&office).await?;
    let (version, number) = locked(&office, "contract.docx").await?;
    let queue = queue::fake();
    // A Draft is not there for someone with View.
    give(&app, &office, &rosa, number, PASSWORD)
        .await
        .assert_forbidden();
    fetch(&app, &office, &rosa, number).await.assert_not_found();
    official(&office, version).await?;
    give(&app, &office, &rosa, number, PASSWORD)
        .await
        .assert_forbidden();
    let without = async |on: bool| {
        db::query!(
            "UPDATE roles SET abilities = CASE WHEN {on} THEN abilities || '{{download}}'::text[]
                                               ELSE array_remove(abilities, 'download') END
             WHERE company_id = {office.pair.a.company} AND name = 'Staff'"
        )
        .update()
        .await
    };
    without(false).await?;
    give(&app, &office, &office.jose, number, PASSWORD)
        .await
        .assert_forbidden();
    without(true).await?;
    sent(&queue, 0);

    give(&app, &office, &office.jose, number, "wrong")
        .await
        .assert_redirect();
    work(&app, &office, version).await;
    // How someone's try went is not for a reader.
    assert_eq!(
        shown(&app, &office, &rosa, number).await,
        said("none", None)
    );
    give(&app, &office, &office.jose, number, PASSWORD)
        .await
        .assert_redirect();
    work(&app, &office, version).await;
    assert_eq!(
        shown(&app, &office, &rosa, number).await,
        said("ready", None)
    );
    fetch(&app, &office, &rosa, number).await.assert_ok();
    take_back(&app, &office, &rosa, number)
        .await
        .assert_forbidden();
    without(false).await?;
    fetch(&app, &office, &office.jose, number)
        .await
        .assert_forbidden();
    take_back(&app, &office, &office.jose, number)
        .await
        .assert_forbidden();
    assert_eq!(row(version).await?, Some(("ready".to_owned(), None, false)));
    Ok(())
}

#[laravel::test(app = app_with_storage)]
async fn only_a_locked_file_without_a_signature_is_unlocked(
    app: Application,
) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let office = office().await?;
    let queue = queue::fake();
    let marks = |digitally_signed, unchecked| Marks {
        digitally_signed,
        signature: None,
        unchecked,
    };
    let password = Some(Unchecked::Password);
    for (kind, marks, told) in [
        (PDF, marks(Some(true), password), SIGNED),
        // Nobody looked for a signature.
        (PDF, marks(None, password), SIGNED),
        (PDF, marks(Some(false), None), NOT_FOR_THIS),
        (
            PDF,
            marks(Some(false), Some(Unchecked::Unfinished)),
            NOT_FOR_THIS,
        ),
        ("application/zip", marks(None, password), NOT_FOR_THIS),
    ] {
        let (version, number) = with_marks(&office, "unlocking/invoice.pdf", kind, marks).await?;
        let refused = give(&app, &office, &office.jose, number, PASSWORD).await;
        refused.assert_invalid_messages(&[("password", told)]);
        assert_eq!(row(version).await?, None);
        let shown = shown(&app, &office, &office.jose, number).await;
        if told == SIGNED {
            assert_eq!(shown["signed"], true);
        } else {
            assert_eq!(shown, Value::Null);
        }
    }
    let (_, number) = locked(&office, "invoice.pdf").await?;
    give(&app, &office, &office.jose, number, "")
        .await
        .assert_invalid(&["password"]);
    sent(&queue, 0);
    Ok(())
}

/// Then nobody is given the file: not the copy, and not the file itself.
#[laravel::test(app = app_with_storage)]
async fn a_virus_inside_closes_the_file(app: Application) -> laravel::Result<()> {
    if !storage_running() || !tools_ready() {
        return Ok(());
    }
    let office = office().await?;
    let rosa = reader(&office).await?;
    let (version, number) = locked(&office, "virus.docx").await?;
    official(&office, version).await?;
    let (a, pia) = (office.pair.a.company, &office.jose);
    let (document, ..) = lease(&office);
    let (_queue, mail) = (queue::fake(), mail::fake());
    fetch_original(&app, &office, pia, number).await.assert_ok();
    give(&app, &office, pia, number, PASSWORD)
        .await
        .assert_redirect();
    work(&app, &office, version).await;
    assert_eq!(row(version).await?, failed("virus"));
    assert_eq!(copies(a, version).await?.0.len(), 0);
    let name = "Eicar-Test-Signature";
    let entry = json!({ "number": number, "virus": name });
    assert_eq!(
        logged(a, "version.virus_found").await?,
        [(version, pia.id, entry)]
    );

    let mut confirmed = in_a(&office);
    confirmed["reentry.confirmed_at"] = json!(laravel::now().timestamp().as_second());
    let closed = async |when: &str| {
        // Someone who only reads is told too: they may have it already.
        for user in [pia, &rosa] {
            let shown = shown(&app, &office, user, number).await;
            assert_eq!(shown["virus"], name, "{when}");
            let answer = fetch_original(&app, &office, user, number).await;
            answer.assert_status(503).assert_see(INFECTED);
            fetch(&app, &office, user, number).await.assert_not_found();
        }
        let pack = app
            .post(format!(
                "/documents/{document}/versions/{number}/evidence-pack"
            ))
            .acting_as(&office.pair.both)
            .with_session(confirmed.clone())
            .await;
        pack.assert_status(503).assert_see(INFECTED);
    };
    closed("found").await;

    // Maria is the admin and Jose gave the password: one email each, once.
    for _ in 0..2 {
        unlocking::tell_of_viruses(a).await?;
    }
    mail.assert_queued_times::<VirusUnlocked>(2);
    for email in mail.queued::<VirusUnlocked>() {
        let own = email.has_to(&pia.email);
        assert!(own || email.has_to(&office.pair.both.email));
        let html = email.html().expect("a page");
        assert!(html.contains(name) && html.contains("Nobody can download"));
        assert_eq!(html.contains("You gave the password"), own);
        assert!(!html.contains("Lease"), "which file it is");
    }

    // A try that finds nothing out changes nothing.
    give(&app, &office, pia, number, "wrong")
        .await
        .assert_redirect();
    closed("while another waits").await;
    work(&app, &office, version).await;
    assert_eq!(row(version).await?, failed("wrong_password"));
    closed("after a wrong password").await;
    give(&app, &office, pia, number, PASSWORD)
        .await
        .assert_redirect();
    work(&app, &office, version).await;
    unlocking::tell_of_viruses(a).await?;
    mail.assert_queued_times::<VirusUnlocked>(2);

    // Another virus than the one they were told of is news.
    db::query!("UPDATE unlockings SET virus = 'Another' WHERE version_id = {version}")
        .update()
        .await?;
    unlocking::tell_of_viruses(a).await?;
    mail.assert_queued_times::<VirusUnlocked>(2);
    give(&app, &office, pia, number, PASSWORD)
        .await
        .assert_redirect();
    work(&app, &office, version).await;
    unlocking::tell_of_viruses(a).await?;
    mail.assert_queued_times::<VirusUnlocked>(4);

    // One that finds it clean opens it: the scanner was wrong.
    let (good, good_number) = locked(&office, "contract.docx").await?;
    db::query!(
        "INSERT INTO unlockings (company_id, version_id, state, reason, virus, asked_by, told_at)
         VALUES ({a}, {good}, 'failed', 'virus', 'Wrong', {pia.id}, now())"
    )
    .insert()
    .await?;
    fetch_original(&app, &office, pia, good_number)
        .await
        .assert_status(503);
    give(&app, &office, pia, good_number, PASSWORD)
        .await
        .assert_redirect();
    work(&app, &office, good).await;
    fetch_original(&app, &office, pia, good_number)
        .await
        .assert_ok();
    fetch(&app, &office, pia, good_number).await.assert_ok();
    Ok(())
}

/// Whoever gave the password and was deactivated since hears nothing more of
/// the company, and nobody hears the same twice.
#[laravel::test(app = app_with_storage)]
async fn only_those_who_work_there_are_told_and_once(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let office = office().await?;
    let (a, pia) = (office.pair.a.company, office.jose.id);
    let mail = mail::fake();
    let (version, _) = locked(&office, "invoice.pdf").await?;
    db::query!(
        "INSERT INTO unlockings (company_id, version_id, state, reason, virus, asked_by)
         VALUES ({a}, {version}, 'failed', 'virus', 'Eicar', {pia})"
    )
    .insert()
    .await?;
    db::query!(
        "UPDATE memberships SET deactivated_at = now(), deactivated_by = {office.pair.both.id}
         WHERE company_id = {a} AND user_id = {pia}"
    )
    .update()
    .await?;
    unlocking::tell_of_viruses(a).await?;
    mail.assert_queued_times::<VirusUnlocked>(1);
    mail.assert_queued_where::<VirusUnlocked>(|one| one.has_to(&office.pair.both.email));

    // An admin who gave the password is told once, not twice.
    let (another, _) = locked(&office, "contract.docx").await?;
    db::query!(
        "INSERT INTO unlockings (company_id, version_id, state, reason, virus, asked_by)
         VALUES ({a}, {another}, 'failed', 'virus', 'Eicar', {office.pair.both.id})"
    )
    .insert()
    .await?;
    // What was not told at once is told by the command that looks every minute.
    for _ in 0..2 {
        app.command("uploads:watch").await.assert_successful();
    }
    mail.assert_queued_times::<VirusUnlocked>(2);
    Ok(())
}

/// A copy that cannot be kept in the end, because the password was given up
/// meanwhile or the database failed, stays nowhere.
#[laravel::test(app = app_with_storage)]
async fn a_copy_that_is_not_kept_leaves_nothing(app: Application) -> laravel::Result<()> {
    if !storage_running() || !tools_ready() {
        return Ok(());
    }
    let office = office().await?;
    let a = office.pair.a.company;
    let _queue = queue::fake();
    let (version, number) = locked(&office, "invoice.pdf").await?;
    let before = copies(a, version).await?;
    give(&app, &office, &office.jose, number, PASSWORD)
        .await
        .assert_redirect();

    // The moment between the copy and its row, held still.
    db::query!(
        "CREATE FUNCTION pg_temp.gone() RETURNS trigger LANGUAGE plpgsql AS 'BEGIN RETURN NULL; END'"
    )
    .statement()
    .await?;
    db::query!(
        "CREATE TRIGGER a_gone BEFORE UPDATE ON unlockings FOR EACH ROW EXECUTE FUNCTION pg_temp.gone()"
    )
    .statement()
    .await?;
    work(&app, &office, version).await;
    assert_eq!(copies(a, version).await?, before, "given up meanwhile");
    assert!(logged(a, "version.unlocked").await?.is_empty());
    db::query!("DROP TRIGGER a_gone ON unlockings")
        .statement()
        .await?;

    db::query!(
        "CREATE FUNCTION pg_temp.fails() RETURNS trigger LANGUAGE plpgsql AS 'BEGIN RAISE EXCEPTION ''no room''; END'"
    )
    .statement()
    .await?;
    db::query!(
        "CREATE TRIGGER a_fails BEFORE INSERT ON derived_files FOR EACH ROW EXECUTE FUNCTION pg_temp.fails()"
    )
    .statement()
    .await?;
    app.job(UnlockFile {
        company_id: a,
        version_id: version,
    })
    .await
    .assert_failed();
    assert_eq!(copies(a, version).await?, before, "the database failed");
    Ok(())
}

/// What the scanner cannot look into is not unlocked, nor what we would not
/// have let in, nor what is broken.
#[laravel::test(app = app_with_storage)]
async fn a_copy_passes_the_checks_of_an_upload(app: Application) -> laravel::Result<()> {
    if !storage_running() || !tools_ready() {
        return Ok(());
    }
    let office = office().await?;
    let _queue = queue::fake();
    let a = office.pair.a.company;
    for (name, reason) in [("packed.docx", "too_large"), ("program.docx", "unreadable")] {
        let (version, number) = locked(&office, name).await?;
        give(&app, &office, &office.jose, number, PASSWORD)
            .await
            .assert_redirect();
        work(&app, &office, version).await;
        assert_eq!(row(version).await?, failed(reason), "{name}");
        let (named, there) = copies(a, version).await?;
        assert!(named.is_empty() && there.is_empty(), "{name}: {there:?}");
    }
    // A PDF in name, and an Office file no program opens.
    let cut = &sample("unlocking/contract.docx")[..3000];
    let marks = Marks {
        digitally_signed: None,
        signature: None,
        unchecked: Some(Unchecked::Password),
    };
    let version = version_of(&office.pair, cut, OFFICE, marks).await?;
    let number: Option<i32> = db::query!("SELECT number FROM versions WHERE id = {version}")
        .scalar()
        .await?;
    give(&app, &office, &office.jose, number.expect("one"), PASSWORD)
        .await
        .assert_redirect();
    work(&app, &office, version).await;
    assert_eq!(row(version).await?, failed("unreadable"));

    // Nor is anything made of a file that is not what was stored.
    let (version, number) = locked(&office, "contract.docx").await?;
    let other = "0".repeat(64);
    let hash: Option<String> =
        db::query!("SELECT sha256 FROM original_files WHERE version_id = {version}")
            .scalar()
            .await?;
    let superuser = async |sha256: &str| {
        db::transaction(async |tx| {
            tx.query("SET LOCAL session_replication_role = replica")
                .statement()
                .await?;
            db::query!(
                tx,
                "UPDATE original_files SET sha256 = {sha256} WHERE version_id = {version}"
            )
            .update()
            .await?;
            tx.query("SET LOCAL session_replication_role = origin")
                .statement()
                .await
        })
        .await
    };
    superuser(&other).await?;
    give(&app, &office, &office.jose, number, PASSWORD)
        .await
        .assert_redirect();
    work(&app, &office, version).await;
    assert_eq!(row(version).await?, failed("unreadable"));
    superuser(&hash.expect("a hash")).await?;
    Ok(())
}

/// Without an answer from the scanner nothing is let through: the job tries
/// again, and in the end whoever waits is told and the password goes.
#[laravel::test(app = app_without_scanner)]
async fn without_the_scanner_it_waits(app: Application) -> laravel::Result<()> {
    waits(&app).await
}

fn app_with_old_signatures() -> Application {
    configure_with_storage()
        .with_env(
            "ANTIVIRUS_SOCKET",
            stand_in_with("Tue Jan 02 00:00:00 2024"),
        )
        .create()
}

/// Nor with one that knows no virus of this week.
#[laravel::test(app = app_with_old_signatures)]
async fn with_old_signatures_it_waits(app: Application) -> laravel::Result<()> {
    waits(&app).await
}

async fn waits(app: &Application) -> laravel::Result<()> {
    if !storage_running() || !tools_ready() {
        return Ok(());
    }
    let office = office().await?;
    let (version, number) = locked(&office, "contract.docx").await?;
    let a = office.pair.a.company;
    let _queue = queue::fake();
    give(app, &office, &office.jose, number, PASSWORD)
        .await
        .assert_redirect();
    app.job(UnlockFile {
        company_id: a,
        version_id: version,
    })
    .await
    .assert_failed();
    assert_eq!(
        row(version).await?,
        Some(("waiting".to_owned(), None, true))
    );
    unlocking::give_up(a, version).await?;
    assert_eq!(row(version).await?, failed("too_late"));
    Ok(())
}

#[laravel::test(app = app_with_storage)]
async fn the_copy_is_taken_away_with_its_text(app: Application) -> laravel::Result<()> {
    if !storage_running() || !tools_ready() {
        return Ok(());
    }
    let office = office().await?;
    let (version, number) = locked(&office, "invoice.pdf").await?;
    let (a, jose) = (office.pair.a.company, &office.jose);
    let queue = queue::fake();
    take_back(&app, &office, jose, number)
        .await
        .assert_redirect();
    sent(&queue, 0);
    assert!(logged(a, "version.locked_again").await?.is_empty());

    give(&app, &office, jose, number, PASSWORD)
        .await
        .assert_redirect();
    // Not while it waits.
    take_back(&app, &office, jose, number)
        .await
        .assert_redirect();
    assert_eq!(
        row(version).await?,
        Some(("waiting".to_owned(), None, true))
    );
    work(&app, &office, version).await;
    read(&office.pair, version).await?;
    let config = laravel::config();
    app::findings::look(&storage(), config.section::<Tools>(), (a, version)).await?;
    let findings = async || {
        db::query!("SELECT count(*) FROM version_findings WHERE version_id = {version}")
            .scalar::<i64>()
            .await
    };
    assert_eq!(findings().await?, Some(1));
    // Its page, made of the copy (W3.6).
    queue.assert_pushed_where::<MakePictures>(|job| job.version_id == version && !job.later);
    app.job(MakePictures {
        company_id: a,
        version_id: version,
        again: false,
        later: false,
    })
    .await
    .assert_succeeded();
    fetch_page(&app, &office, jose, number)
        .await
        .assert_ok()
        .assert_header("content-type", "image/jpeg");
    assert_eq!(copies(a, version).await?.1.len(), 2);
    // Two Facts AI proposes from what it says (W14.15), one of them decided.
    fixtures::proposal(a, version, "Lessee", "Santos").await?;
    let refused = fixtures::proposal(a, version, "Lessor", "Ang").await?;
    db::query!(
        "UPDATE fact_proposals SET state = 'refused', decided_by = {jose.id}, decided_at = now() WHERE id = {refused}"
    )
    .update()
    .await?;

    take_back(&app, &office, jose, number)
        .await
        .assert_redirect();
    sent(&queue, 2);
    assert_eq!(
        logged(a, "version.locked_again").await?,
        [(version, jose.id, json!({ "number": number }))]
    );
    // At once for everyone, before the worker comes to it.
    assert_eq!(
        shown(&app, &office, jose, number).await,
        said("removing", None)
    );
    fetch(&app, &office, jose, number).await.assert_not_found();
    fetch_page(&app, &office, jose, number)
        .await
        .assert_not_found();
    give(&app, &office, jose, number, PASSWORD)
        .await
        .assert_redirect();
    sent(&queue, 2);
    work(&app, &office, version).await;
    assert_eq!(row(version).await?, None);
    let shown: Option<i64> =
        db::query!("SELECT count(*) FROM previews WHERE version_id = {version}")
            .scalar()
            .await?;
    assert_eq!(shown, Some(0));
    assert_eq!(copies(a, version).await?, (Vec::new(), Vec::new()));
    assert_eq!(
        (progress(version).await?, findings().await?),
        (None, Some(0))
    );
    let proposed: Option<Ulid> = db::query!("SELECT id FROM fact_proposals").scalar().await?;
    // What someone decided stays, so that it is not proposed again.
    assert_eq!(proposed, Some(refused));
    let left: Option<i64> = db::query!("SELECT count(*) FROM fact_proposals")
        .scalar()
        .await?;
    assert_eq!(left, Some(1));
    assert_eq!(found(&office, "Rizal Avenue").await?, 0);
    assert!(
        app::reading::unread(a)
            .await?
            .iter()
            .all(|one| *one != version)
    );
    fetch_original(&app, &office, jose, number)
        .await
        .assert_ok();

    // And unlocked again, by who knows the password still.
    give(&app, &office, jose, number, PASSWORD)
        .await
        .assert_redirect();
    work(&app, &office, version).await;
    fetch(&app, &office, jose, number).await.assert_ok();
    Ok(())
}

/// A job that was lost leaves no password behind, and no copy.
#[laravel::test(app = app_with_storage)]
async fn what_a_lost_job_left_is_finished_at_night(app: Application) -> laravel::Result<()> {
    if !storage_running() || !tools_ready() {
        return Ok(());
    }
    let office = office().await?;
    let a = office.pair.a.company;
    let _queue = queue::fake();
    let mut all = Vec::new();
    for _ in 0..3 {
        let (version, number) = locked(&office, "contract.docx").await?;
        give(&app, &office, &office.jose, number, PASSWORD)
            .await
            .assert_redirect();
        all.push((version, number));
    }
    work(&app, &office, all[0].0).await;
    take_back(&app, &office, &office.jose, all[0].1)
        .await
        .assert_redirect();
    for ((version, _), hours) in [(all[1], 25), (all[2], 23)] {
        db::query!(
            "UPDATE unlockings SET asked_at = now() - make_interval(hours => {hours})
             WHERE version_id = {version}"
        )
        .update()
        .await?;
    }
    app.job(app::jobs::ClearQuarantine { company_id: a })
        .await
        .assert_succeeded();
    assert_eq!(row(all[0].0).await?, None);
    assert_eq!(copies(a, all[0].0).await?, (Vec::new(), Vec::new()));
    assert_eq!(row(all[1].0).await?, failed("too_late"));
    assert_eq!(
        row(all[2].0).await?,
        Some(("waiting".to_owned(), None, true))
    );
    Ok(())
}

/// The copy goes with its Version, for good.
#[laravel::test(app = app_with_storage)]
async fn a_permanent_delete_takes_the_copy(app: Application) -> laravel::Result<()> {
    if !storage_running() || !tools_ready() {
        return Ok(());
    }
    let office = office().await?;
    let (version, number) = locked(&office, "contract.docx").await?;
    let (a, maria) = (office.pair.a.company, &office.pair.both);
    let queue = queue::fake();
    give(&app, &office, &office.jose, number, PASSWORD)
        .await
        .assert_redirect();
    work(&app, &office, version).await;
    trash_version(a, version, maria.id).await?;
    fetch(&app, &office, &office.jose, number)
        .await
        .assert_not_found();
    let (named, _) = copies(a, version).await?;
    let because = (Category::Disposal, "No longer needed");
    let may = abilities::of(a, maria.id).await?;
    trash::delete_version(&proof(), a, maria.id, may, version, because.0, because.1).await?;
    assert_eq!(row(version).await?, None);
    queue.assert_pushed_where::<app::jobs::RemoveFiles>(|job| {
        job.keys == named || named.iter().all(|key| job.keys.contains(key))
    });
    Ok(())
}

/// What the database itself holds to, whoever writes.
#[laravel::test]
async fn the_database_keeps_the_rules(_app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, jose) = (office.pair.a.company, office.jose.id);
    let (_, plain, version) = lease(&office);
    db::transaction(async |tx| {
        tx.query("SET LOCAL session_replication_role = replica").statement().await?;
        db::query!(
            tx,
            "UPDATE original_files SET unchecked = 'password', digitally_signed = false WHERE version_id = {version}"
        )
        .update()
        .await?;
        tx.query("SET LOCAL session_replication_role = origin").statement().await
    })
    .await?;
    let refused = async |sql: String| {
        let tried = db::transaction(async |tx| tx.query(db::AssertSqlSafe(sql)).statement().await);
        tried.await.expect_err("refused").to_string()
    };
    let derived = |version: Ulid, kind: &str| {
        let hash = "a".repeat(64);
        format!(
            "INSERT INTO derived_files (company_id, id, version_id, kind, storage_key, sha256, size_bytes, media_type)
             SELECT company_id, new_ulid(), version_id, '{kind}',
                    substring(storage_key from '^[^/]+/') || md5('{kind}'), '{hash}', 1, 'image/png'
             FROM original_files WHERE version_id = '{version}'"
        )
    };
    let nothing = refused(derived(version, "preview")).await;
    assert!(nothing.contains("not checked completely"), "{nothing}");
    let whole = refused(derived(plain, "unlocked")).await;
    assert!(whole.contains("only a file with a password"), "{whole}");
    db::transaction(async |tx| {
        for kind in ["unlocked", "preview"] {
            tx.query(db::AssertSqlSafe(derived(version, kind)))
                .statement()
                .await?;
        }
        Ok(())
    })
    .await?;

    let row = |columns: &str, values: &str| {
        format!(
            "INSERT INTO unlockings (company_id, version_id, asked_by, {columns})
             VALUES ('{a}', '{version}', {jose}, {values})"
        )
    };
    for (columns, values, rule) in [
        ("state", "'waiting'", "keep_no_password"),
        ("state, sealed", "'ready', 'x'", "keep_no_password"),
        ("state", "'failed'", "say_why"),
        ("state, reason", "'ready', 'unreadable'", "say_why"),
        ("state, reason", "'failed', 'virus'", "name_the_virus"),
        ("state, virus", "'ready', 'Eicar'", "name_the_virus"),
    ] {
        let said = refused(row(columns, values)).await;
        assert!(said.contains(rule), "{columns}: {said}");
    }
    Ok(())
}
