//! W9.6 (D-212): an admin whose role has `export` exports every record of
//! the company without our staff. Who may and who hears of it; the ZIP file,
//! read by another program; who can fetch it, how long, and what is logged;
//! and that something erased takes the export along.

mod support;

use std::io::Write;
use std::process::Command;

use app::activity::{DOWNLOAD_NOT_LOGGED, Origin};
use app::exports::{self, GONE, ONE_A_DAY, ONE_AT_A_TIME};
use app::jobs::{ClearExports, MakeExport};
use app::leaving::{self, Refusal};
use app::mail::{ExportAsked, ExportOver};
use app::models::User;
use app::reentry::NEEDED;
use app::storage::{Folder, Marks, Storage};
use app::testing::{fixtures, look_alike};
use app::trash::{self, Category};
use app::{abilities, tenancy, versions};
use laravel::db;
use laravel::mail;
use laravel::queue;
use laravel::str::Ulid;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use support::folders::{Office, in_a, office, refused};
use support::security::rows;
use support::storage::{app_with_storage, app_without_originals, storage_running};
use support::trash::{lease, trash_document, trash_version};

const PAGE: &str = "/company-export";

/// Working in `company`, with the password typed just now.
fn reentered(company: Ulid) -> Value {
    json!({
        "company_id": company.to_string(),
        "reentry.confirmed_at": laravel::now().timestamp().as_second(),
    })
}

fn storage() -> Storage {
    laravel::config().section::<Storage>().clone()
}

/// The actions logged about exports, each with who did it and whether it
/// says where from.
async fn exports_logged(company: Ulid) -> laravel::Result<Vec<(String, Option<i64>, bool)>> {
    let rows = db::query!(
        "SELECT action, actor_id, ip IS NOT NULL AND device IS NOT NULL AS placed
         FROM activity_log WHERE company_id = {company} AND action LIKE 'company.%' ORDER BY id"
    )
    .select()
    .await?;
    rows.iter()
        .map(|row| {
            Ok((
                row.try_get("action")?,
                row.try_get("actor_id")?,
                row.try_get("placed")?,
            ))
        })
        .collect()
}

async fn states(company: Ulid) -> laravel::Result<Vec<String>> {
    let rows = db::query!(
        "SELECT state FROM company_exports WHERE company_id = {company} ORDER BY asked_at, id"
    )
    .select()
    .await?;
    rows.iter().map(|row| row.try_get("state")).collect()
}

/// The last export asked for in `company`.
async fn last(company: Ulid) -> laravel::Result<Ulid> {
    let id: Option<Ulid> = db::query!(
        "SELECT id FROM company_exports WHERE company_id = {company} ORDER BY asked_at DESC, id DESC LIMIT 1"
    )
    .scalar()
    .await?;
    Ok(id.expect("an export"))
}

/// Store `bytes` as Version 1 of a new Document in `folder`.
async fn stored(company: Ulid, folder: Ulid, by: i64, bytes: &[u8]) -> laravel::Result<Ulid> {
    let document = fixtures::document(company, "Deed of sale", by).await?;
    fixtures::file(company, document, folder).await?;
    let room = tenancy::within(company, async |tx| Folder::of(tx, company).await).await?;
    let file = tempfile::NamedTempFile::new()?;
    file.as_file().write_all(bytes)?;
    let stored = storage()
        .put_original(
            (&room, document),
            file.path(),
            hex::encode(Sha256::digest(bytes)),
            i64::try_from(bytes.len())?,
            "application/pdf",
            Marks::clean(Some(false)),
        )
        .await?;
    tenancy::within(company, async |tx| {
        versions::add(tx, company, document, &stored, "Deed, Peña.pdf", Some(by)).await
    })
    .await?;
    Ok(document)
}

/// What is in storage for the last export; none when it is not there.
async fn zip_of(company: Ulid) -> laravel::Result<Option<Vec<u8>>> {
    let id = last(company).await?;
    let key: Option<String> = db::query!(
        "SELECT storage_key FROM company_exports WHERE company_id = {company} AND id = {id}"
    )
    .scalar()
    .await?;
    let key = key.expect("a name in storage");
    let found = storage()
        .exports()?
        .get_object()
        .bucket("recordant-exports")
        .key(&key)
        .send()
        .await;
    match found {
        Ok(object) => Ok(Some(object.body.collect().await?.to_vec())),
        Err(_) => Ok(None),
    }
}

/// Ask for an export as Maria and make it.
async fn made(app: &Application, office: &Office) -> laravel::Result<Ulid> {
    let a = office.pair.a.company;
    let asked = queue::fake();
    app.post(PAGE)
        .acting_as(&office.pair.both)
        .with_session(reentered(a))
        .await
        .assert_redirect_to(PAGE);
    asked.assert_pushed_times::<MakeExport>(1);
    let export = last(a).await?;
    app.job(MakeExport {
        company_id: a,
        export,
    })
    .await
    .assert_succeeded();
    Ok(export)
}

/// Make `person` one of the admins of `company`.
async fn an_admin(company: Ulid, person: i64) -> laravel::Result<()> {
    db::query!(
        "UPDATE memberships SET role_id = (SELECT id FROM roles WHERE company_id = {company} AND name = 'Admin')
         WHERE company_id = {company} AND user_id = {person} /* deactivated_at: either */"
    )
    .update()
    .await?;
    Ok(())
}

#[laravel::test]
async fn only_an_admin_who_may_export_does(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let queue = queue::fake();
    let (a, maria) = (office.pair.a.company, &office.pair.both);
    let theirs = office.pair.a.export;
    let every = [
        ("GET", PAGE.to_owned()),
        ("POST", PAGE.to_owned()),
        ("POST", format!("{PAGE}/{theirs}/open")),
        ("GET", format!("{PAGE}/{theirs}/download")),
    ];
    let send = async |method: &str, path: &str, person: &User, session: Value| {
        let request = if method == "GET" {
            app.get(path)
        } else {
            app.post(path)
        };
        request.acting_as(person).with_session(session).await
    };
    // Someone who may export and is no admin, and an admin who may not.
    let ends = async |name: &str, email: &str, may: &[&str]| -> laravel::Result<i64> {
        fixtures::role(a, name, may).await?;
        let person = fixtures::user(name, email).await?;
        fixtures::member(a, person.id, name).await?;
        for (method, path) in &every {
            send(method, path, &person, reentered(a))
                .await
                .assert_forbidden();
        }
        Ok(person.id)
    };
    let rosa = ends("Exporter", "rosa@delacruz.test", &["use", "export"]).await?;
    let ana = ends("Manager", "ana@delacruz.test", &["use", "admin"]).await?;
    for (reason, person) in [("ability:admin", rosa), ("ability:export", ana)] {
        let found = refused(reason).await?;
        assert_eq!(found, vec![(Some(person), Some(a)); 4], "{reason}");
    }

    // Both, but the password was not typed.
    for (method, path) in &every[1..3] {
        send(method, path, maria, in_a(&office))
            .await
            .assert_invalid_messages(&[("reentry", NEEDED)]);
    }
    queue.assert_nothing_pushed();
    assert_eq!(states(a).await?, ["ready"], "only the one there was");
    assert_eq!(exports_logged(a).await?, []);
    Ok(())
}

/// Jose manages the Confidential folder and is no admin; Pia is one now and
/// manages it too, and gets one email.
#[laravel::test]
async fn asking_is_logged_and_told_to_the_others(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (queue, mail) = (queue::fake(), mail::fake());
    let (a, maria) = (office.pair.a.company, &office.pair.both);
    let pia = office.pia.id;
    an_admin(a, pia).await?;
    fixtures::grant_person(a, office.personnel, pia, "manage").await?;
    // Rosa manages it by their role; Vera only works in it, and manages
    // another Folder.
    fixtures::role(a, "Keeper", &["use"]).await?;
    fixtures::grant_role(a, office.personnel, "Keeper", "manage").await?;
    let rosa = fixtures::user("Rosa Tan", "rosa@delacruz.test").await?;
    fixtures::member(a, rosa.id, "Keeper").await?;
    fixtures::grant_person(a, office.personnel, office.vera.id, "contribute").await?;
    fixtures::grant_person(a, office.general, office.vera.id, "manage").await?;

    app.post(PAGE)
        .acting_as(maria)
        .with_session(reentered(a))
        .await
        .assert_redirect_to(PAGE);
    let export = last(a).await?;
    queue.assert_pushed_where::<MakeExport>(|job| {
        job.company_id == a && job.export == export && job.queue() == "export"
    });
    assert_eq!(
        exports_logged(a).await?,
        [("company.export_asked".to_owned(), Some(maria.id), false)]
    );
    let ours: Vec<_> = rows()
        .await?
        .into_iter()
        .filter(|row| row.event == "company.export_asked")
        .map(|row| (row.actor, row.company))
        .collect();
    assert_eq!(ours, [(Some(maria.id), Some(a))]);
    mail.assert_queued_times::<ExportAsked>(3);
    for person in [&office.jose, &office.pia, &rosa] {
        mail.assert_queued_where::<ExportAsked>(|email| {
            let said = email.mailable();
            email.has_to(&person.email)
                && said.name == person.name
                && said.admin == maria.name
                && said.company == office.pair.a.name
        });
    }

    // One at a time, whoever asks.
    for person in [maria, &office.pia] {
        app.post(PAGE)
            .acting_as(person)
            .with_session(reentered(a))
            .await
            .assert_invalid_messages(&[("export", ONE_AT_A_TIME)]);
    }
    // The other company's is its own matter.
    app.post(PAGE)
        .acting_as(maria)
        .with_session(reentered(office.pair.b.company))
        .await
        .assert_redirect_to(PAGE);
    queue.assert_pushed_times::<MakeExport>(2);

    // A job that was lost does not stop the next for ever.
    app.travel((3 * 24 * 60 - 1).minutes());
    app.post(PAGE)
        .acting_as(&office.pia)
        .with_session(reentered(a))
        .await
        .assert_invalid_messages(&[("export", ONE_AT_A_TIME)]);
    app.travel(2.minutes());
    app.post(PAGE)
        .acting_as(&office.pia)
        .with_session(reentered(a))
        .await
        .assert_redirect_to(PAGE);
    assert_eq!(states(a).await?, ["ready", "failed", "waiting"]);
    Ok(())
}

/// Read by a program that is not ours, as README.txt in it says.
#[laravel::test(app = app_with_storage)]
async fn the_file_holds_every_record_and_checks_out(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let office = office().await?;
    let mail = mail::fake();
    let (a, maria) = (office.pair.a.company, &office.pair.both);
    // In the Confidential folder, which Maria cannot open.
    let secret = stored(a, office.personnel, office.jose.id, b"%PDF the secret deed").await?;
    // More than one part of the upload.
    let large: Vec<u8> = (0..18_000_000_u32).map(|n| (n * 7 % 251) as u8).collect();
    let open = stored(a, office.contracts, maria.id, &large).await?;
    stored(
        office.pair.b.company,
        office.pair.b.folders[1],
        maria.id,
        b"%PDF of company B",
    )
    .await?;
    made(&app, &office).await?;

    let bytes = zip_of(a).await?.expect("the export");
    let file = tempfile::NamedTempFile::new()?;
    file.as_file().write_all(&bytes)?;
    let script = r"
import hashlib, json, sys, zipfile
zip = zipfile.ZipFile(sys.argv[1])
sums = dict(reversed(line.split('  ', 1)) for line in zip.read('SHA256SUMS').decode().splitlines())
for name in zip.namelist():
    if name != 'SHA256SUMS':
        assert hashlib.sha256(zip.read(name)).hexdigest() == sums.pop(name), name
assert not sums, sums
manifest = json.loads(zip.read('manifest.json'))
documents = [json.loads(line) for line in zip.read('lists/documents.jsonl').decode().splitlines()]
everything = b''.join(zip.read(name) for name in zip.namelist() if not name.endswith('Peña.pdf'))
print(json.dumps({
    'files': sorted(name for name in zip.namelist() if name.startswith('files/')),
    'secret': zip.read(sys.argv[2]).decode(),
    'large': hashlib.sha256(zip.read(sys.argv[3])).hexdigest(),
    'documents': sorted(document['id'] for document in documents),
    'made_by': manifest['asked_by'], 'company': manifest['company']['name'],
    'other': sys.argv[4].encode() in everything,
    'problems': len(manifest['problems']),
    'readme': zip.read('README.txt').decode().splitlines()[0],
}))";
    let path = |document: Ulid| format!("files/{document}/v1 - Deed, Peña.pdf");
    let said = Command::new("python3")
        .args(["-I", "-X", "utf8", "-c", script])
        .arg(file.path())
        .args([path(secret), path(open), office.pair.b.company.to_string()])
        .output()?;
    let errors = String::from_utf8_lossy(&said.stderr);
    assert!(said.status.success(), "{errors}");
    let said: Value = serde_json::from_slice(&said.stdout)?;
    let mut files = vec![path(secret), path(open)];
    files.sort();
    assert_eq!(said["files"], json!(files));
    assert_eq!(said["secret"], "%PDF the secret deed");
    assert_eq!(said["large"], hex::encode(Sha256::digest(&large)));
    let mut documents: Vec<String> = office
        .pair
        .a
        .documents
        .iter()
        .chain([&secret, &open])
        .map(ToString::to_string)
        .collect();
    documents.sort();
    assert_eq!(said["documents"], json!(documents));
    assert_eq!(said["made_by"], maria.id);
    assert_eq!(said["company"], office.pair.a.name);
    assert_eq!(said["other"], false);
    assert_eq!(said["readme"], "YOUR RECORDS, EXPORTED FROM RECORDANT");

    // The page says the same, and the fixtures' Versions, which have no
    // file in storage, are told as missing.
    let missing = said["problems"].as_i64().expect("a number");
    assert!(missing > 0);
    let page = app
        .get(PAGE)
        .acting_as(maria)
        .with_session(in_a(&office))
        .await
        .assert_inertia();
    page.equals("exports.0.state", json!("ready"))
        .equals("exports.0.by", json!(maria.name))
        .equals("exports.0.mine", json!(true))
        .equals("exports.0.size_bytes", json!(bytes.len()))
        .equals("exports.0.documents", json!(documents.len()))
        .equals("exports.0.files", json!(2))
        .equals("exports.0.problems", json!(missing));
    mail.assert_queued_where::<ExportOver>(|email| {
        let said = email.mailable();
        email.has_to(&maria.email)
            && said.until.is_some()
            && i64::try_from(said.problems).ok() == Some(missing)
            && said.subject == format!("Your export of {} is ready", office.pair.a.name)
    });
    mail.assert_queued_times::<ExportOver>(1);

    // Asked again within a day: they have one.
    app.travel(23.hours());
    app.post(PAGE)
        .acting_as(maria)
        .with_session(reentered(a))
        .await
        .assert_invalid_messages(&[("export", ONE_A_DAY)]);
    app.travel(2.hours());
    made(&app, &office).await?;
    // Another admin has not had one today.
    an_admin(a, office.pia.id).await?;
    app.post(PAGE)
        .acting_as(&office.pia)
        .with_session(reentered(a))
        .await
        .assert_redirect_to(PAGE);
    Ok(())
}

#[laravel::test(app = app_with_storage)]
async fn only_whoever_asked_can_fetch_it_for_seven_days(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let office = office().await?;
    let _mail = mail::fake();
    let (a, maria) = (office.pair.a.company, &office.pair.both);
    let other = fixtures::user("Ana Cruz", "ana@delacruz.test").await?;
    fixtures::member(a, other.id, "Admin").await?;
    let export = made(&app, &office).await?;
    let bytes = zip_of(a).await?.expect("the export");
    let (open, download) = (
        format!("{PAGE}/{export}/open"),
        format!("{PAGE}/{export}/download"),
    );

    // Another admin sees that there is one, and does not get it.
    app.get(PAGE)
        .acting_as(&other)
        .with_session(in_a(&office))
        .await
        .assert_inertia()
        .equals("exports.0.mine", json!(false));
    app.post(&open)
        .acting_as(&other)
        .with_session(reentered(a))
        .await
        .assert_not_found();
    let mut session = reentered(a);
    session["company_export_opened"] = json!(export.to_string());
    app.get(&download)
        .acting_as(&other)
        .with_session(session.clone())
        .await
        .assert_not_found();
    // Whoever asked: only once the password was typed for this one.
    let mut another = session.clone();
    another["company_export_opened"] = json!(office.pair.a.export.to_string());
    for without in [in_a(&office), another] {
        app.get(&download)
            .acting_as(maria)
            .with_session(without)
            .await
            .assert_forbidden();
    }
    app.post(&open)
        .acting_as(maria)
        .with_session(reentered(a))
        .await
        .assert_redirect_to(PAGE)
        .assert_session_has("company_export_opened", json!(export.to_string()));
    assert_eq!(exports_logged(a).await?.len(), 1, "nothing was fetched yet");

    let day = app::mail::manila(laravel::now().timestamp().as_second());
    assert!(!day.is_empty());
    let whole = app
        .get(&download)
        .acting_as(maria)
        .with_session(session.clone())
        .await;
    whole
        .assert_ok()
        .assert_header("content-type", "application/zip")
        .assert_header("content-length", &bytes.len().to_string())
        .assert_header("accept-ranges", "bytes")
        .assert_header("cache-control", "no-store")
        .assert_header("x-content-type-options", "nosniff")
        .assert_header_contains("content-disposition", "attachment; ")
        .assert_header_contains("content-disposition", " export 20")
        .assert_header_missing("content-range");
    assert_eq!(whole.text(), String::from_utf8_lossy(&bytes));
    // It broke off: the browser goes on where it was.
    let rest = app
        .get(&download)
        .acting_as(maria)
        .with_session(session.clone())
        .header("range", "bytes=1000-")
        .await;
    rest.assert_status(206)
        .assert_header("content-length", &(bytes.len() - 1000).to_string())
        .assert_header(
            "content-range",
            &format!("bytes 1000-{}/{}", bytes.len() - 1, bytes.len()),
        );
    assert_eq!(rest.text(), String::from_utf8_lossy(&bytes[1000..]));
    // What we do not know, or past its end, gets all of it.
    for range in [
        "bytes=0-",
        "bytes=5-9",
        "bytes=-5",
        "bytes=99999999999-",
        "x",
    ] {
        app.get(&download)
            .acting_as(maria)
            .with_session(session.clone())
            .header("range", range)
            .await
            .assert_ok()
            .assert_header("content-length", &bytes.len().to_string());
    }
    let logged = exports_logged(a).await?;
    assert_eq!(logged.len(), 8);
    assert_eq!(
        logged[7],
        ("company.export_downloaded".to_owned(), Some(maria.id), true)
    );

    // Seven days from when it was begun, and not a minute more.
    app.travel((7 * 24 * 60 - 1).minutes());
    app.get(&download)
        .acting_as(maria)
        .with_session(session.clone())
        .await
        .assert_ok();
    app.travel(2.minutes());
    app.get(&download)
        .acting_as(maria)
        .with_session(session)
        .await
        .assert_not_found();
    app.post(&open)
        .acting_as(maria)
        .with_session(reentered(a))
        .await
        .assert_invalid_messages(&[("export", GONE)]);
    app.get(PAGE)
        .acting_as(maria)
        .with_session(in_a(&office))
        .await
        .assert_inertia()
        .equals("exports.0.state", json!("over"));
    Ok(())
}

/// No entry, no file: as with every download (D-147).
#[laravel::test(app = app_with_storage)]
async fn nothing_goes_out_that_is_not_logged(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let office = office().await?;
    let _mail = mail::fake();
    let a = office.pair.a.company;
    let export = made(&app, &office).await?;
    db::query!("REVOKE INSERT ON activity_log FROM recordant_app")
        .statement()
        .await?;
    let mut session = reentered(a);
    session["company_export_opened"] = json!(export.to_string());
    let answer = app
        .get(format!("{PAGE}/{export}/download"))
        .acting_as(&office.pair.both)
        .with_session(session)
        .await;
    answer.assert_status(503).assert_see(DOWNLOAD_NOT_LOGGED);
    assert!(!answer.text().contains("SHA256SUMS"));
    Ok(())
}

/// What is erased stays nowhere: not in an export that is there, nor in one
/// being made.
#[laravel::test(app = app_with_storage)]
async fn something_erased_takes_the_export_along(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let office = office().await?;
    let mail = mail::fake();
    let (a, b, maria) = (
        office.pair.a.company,
        office.pair.b.company,
        office.pair.both.id,
    );
    let mut deeds = Vec::new();
    for _ in 0..3 {
        let deed = stored(a, office.contracts, maria, b"%PDF a deed").await?;
        trash_document(a, deed, maria).await?;
        deeds.push(deed);
    }
    let export = made(&app, &office).await?;
    let held = abilities::of(a, maria).await?;
    let delete = async |document: Ulid, why: Category| {
        let proof = app::testing::reentered();
        trash::delete_document(&proof, a, maria, held, document, why, "Asked").await
    };

    // Cleaning up is no erasure: a mistake can be undone for 35 days.
    let queue = queue::fake();
    delete(deeds[0], Category::CleanUp).await?;
    queue.assert_not_pushed::<ClearExports>();
    assert_eq!(states(a).await?, ["ready", "ready"]);

    delete(deeds[1], Category::Erasure).await?;
    assert_eq!(states(a).await?, ["withdrawn", "withdrawn"]);
    assert_eq!(states(b).await?, ["ready"]);
    queue.assert_pushed_where::<ClearExports>(|job| job.company_id == a && job.queue() == "scan");
    app.post(format!("{PAGE}/{export}/open"))
        .acting_as(&office.pair.both)
        .with_session(reentered(a))
        .await
        .assert_invalid_messages(&[("export", GONE)]);
    assert!(zip_of(a).await?.is_some());
    app.job(ClearExports { company_id: a })
        .await
        .assert_succeeded();
    assert!(zip_of(a).await?.is_none());

    // One Version is enough.
    db::query!("UPDATE company_exports SET state = 'ready' WHERE id = {export}")
        .update()
        .await?;
    let (_, _, draft) = lease(&office);
    trash_version(a, draft, maria).await?;
    let proof = app::testing::reentered();
    trash::delete_version(&proof, a, maria, held, draft, Category::Erasure, "Asked").await?;
    assert_eq!(states(a).await?, ["withdrawn", "withdrawn"]);
    queue.assert_pushed_times::<ClearExports>(2);

    // One being made meanwhile is withdrawn too, whenever it ends.
    app.post(PAGE)
        .acting_as(&office.pair.both)
        .with_session(reentered(a))
        .await
        .assert_redirect_to(PAGE);
    let next = last(a).await?;
    db::query!("UPDATE company_exports SET state = 'running' WHERE id = {next}")
        .update()
        .await?;
    let race = async {
        // Only once the export has read what there is.
        delete(deeds[2], Category::Disposal).await
    };
    let there = storage();
    let make = exports::make(a, next, &there);
    let (finished, deleted) = tokio::join!(make, race);
    finished?;
    deleted?;
    assert_eq!(states(a).await?, ["withdrawn"; 3]);
    // By the erasure, and once there is a file to remove.
    queue.assert_pushed_times::<ClearExports>(4);
    mail.assert_queued_where::<ExportOver>(|email| email.mailable().until.is_none());

    // One made after it stays, whatever is cleared.
    made(&app, &office).await?;
    app.job(ClearExports { company_id: a })
        .await
        .assert_succeeded();
    assert!(zip_of(a).await?.is_some());
    Ok(())
}

/// It could not be made: said once, and the next can be asked for.
#[laravel::test(app = app_without_originals)]
async fn an_export_that_fails_says_so(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (queue, mail) = (queue::fake(), mail::fake());
    let (a, maria) = (office.pair.a.company, &office.pair.both);
    app.post(PAGE)
        .acting_as(maria)
        .with_session(reentered(a))
        .await
        .assert_redirect_to(PAGE);
    let export = last(a).await?;
    exports::give_up(a, export).await?;
    exports::give_up(a, export).await?;
    assert_eq!(states(a).await?, ["ready", "failed"]);
    mail.assert_queued_times::<ExportOver>(1);
    mail.assert_queued_where::<ExportOver>(|email| {
        let said = email.mailable();
        email.has_to(&maria.email)
            && said.until.is_none()
            && said.subject.contains("could not be made")
    });
    // Its job comes late: nothing is made of it.
    exports::make(a, export, &storage()).await?;
    assert_eq!(states(a).await?, ["ready", "failed"]);
    app.post(PAGE)
        .acting_as(maria)
        .with_session(reentered(a))
        .await
        .assert_redirect_to(PAGE);
    queue.assert_pushed_times::<MakeExport>(2);
    Ok(())
}

/// One that breaks off halfway leaves nothing in storage, and begins again
/// when its job is tried again.
#[laravel::test(app = app_with_storage)]
async fn an_export_that_breaks_off_leaves_nothing(_app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let office = office().await?;
    let mail = mail::fake();
    let (a, maria) = (office.pair.a.company, &office.pair.both);
    let export = Ulid::new();
    db::query!(
        "INSERT INTO company_exports (company_id, id, asked_by, asked_at) VALUES ({a}, {export}, {maria.id}, now())"
    )
    .insert()
    .await?;
    let folder = tenancy::within(a, async |tx| Folder::of(tx, a).await).await?;
    let begun = async || -> laravel::Result<usize> {
        let list = storage()
            .exports()?
            .list_multipart_uploads()
            .bucket("recordant-exports")
            .prefix(folder.prefix())
            .send()
            .await
            .map_err(|error| laravel::Error::msg(format!("{error:?}")))?;
        Ok(list.uploads().len())
    };

    db::query!("ALTER TABLE contacts RENAME COLUMN name TO called")
        .unprepared()
        .await?;
    let made = exports::make(a, export, &storage()).await;
    assert!(made.is_err(), "the Contacts cannot be read");
    assert_eq!(begun().await?, 0);
    assert_eq!(states(a).await?.last().map(String::as_str), Some("running"));
    mail.assert_queued_times::<ExportOver>(0);

    db::query!("ALTER TABLE contacts RENAME COLUMN called TO name")
        .unprepared()
        .await?;
    exports::make(a, export, &storage()).await?;
    assert_eq!(states(a).await?.last().map(String::as_str), Some("ready"));
    assert!(zip_of(a).await?.is_some());
    Ok(())
}

/// A company that is leaving takes its records along this way too, and its
/// own export counts as one when it is deleted.
#[laravel::test(app = app_with_storage)]
async fn a_company_that_is_leaving_can_still_export(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let office = office().await?;
    let _mail = mail::fake();
    let (a, maria) = (office.pair.a.company, office.pair.both.id);
    db::query!("UPDATE companies SET leaving_at = now() - interval '31 days' WHERE id = {a}")
        .update()
        .await?;
    let export = made(&app, &office).await?;
    assert_eq!(states(a).await?, ["ready", "ready"]);
    let mut session = reentered(a);
    app.post(format!("{PAGE}/{export}/open"))
        .acting_as(&office.pair.both)
        .with_session(session.clone())
        .await
        .assert_redirect_to(PAGE);
    // One that waits in our storage is not theirs yet.
    let gone = leaving::delete(a, &storage(), false).await?;
    assert!(matches!(gone, Err(Refusal::NotExported)));
    session["company_export_opened"] = json!(export.to_string());
    app.get(format!("{PAGE}/{export}/download"))
        .acting_as(&office.pair.both)
        .with_session(session)
        .await
        .assert_ok();
    let taken = exports_logged(a).await?;
    assert_eq!(
        taken.last().map(|entry| (entry.0.as_str(), entry.1)),
        Some(("company.export_downloaded", Some(maria)))
    );
    let gone = leaving::delete(a, &storage(), false).await?;
    assert!(gone.is_ok());
    Ok(())
}

/// The database holds what the code says: a row of another company's is not
/// there, and one names no file outside its own folder.
#[laravel::test]
async fn an_export_stays_inside_its_company(_app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let (a, b) = (pair.a.company, pair.b.company);
    let seen = tenancy::within(a, async |tx| {
        db::query!(tx, "SELECT count(*) FROM company_exports")
            .scalar::<i64>()
            .await
    })
    .await?;
    assert_eq!(seen, Some(1));
    let theirs: Option<String> =
        db::query!("SELECT storage_key FROM company_exports WHERE company_id = {b}")
            .scalar()
            .await?;
    let theirs = theirs.expect("a name");
    let moved = tenancy::within(a, async |tx| {
        db::query!(tx, "UPDATE company_exports SET storage_key = {theirs}")
            .update()
            .await
    })
    .await;
    let error = format!("{:#}", moved.expect_err("refused"));
    assert!(error.contains("inside its company's own folder"), "{error}");

    // One at a time, whatever asks for it.
    let two = tenancy::within(a, async |tx| {
        for _ in 0..2 {
            let id = laravel::str::ulid();
            db::query!(
                tx,
                "INSERT INTO company_exports (company_id, id, asked_by, asked_at)
                 VALUES ({a}, {id}, {pair.both.id}, now())"
            )
            .insert()
            .await?;
        }
        Ok(())
    })
    .await;
    let error = format!("{:#}", two.expect_err("refused"));
    assert!(error.contains("company_exports_one_at_a_time"), "{error}");

    let origin = Origin::new([203, 0, 113, 7].into(), "Firefox");
    let _logged = app::activity::record_export_download(a, pair.both.id, &origin).await?;
    assert_eq!(exports_logged(b).await?, []);
    Ok(())
}
