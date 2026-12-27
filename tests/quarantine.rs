//! W3.3 (D-047, D-048, D-193): nobody sees a file before it is checked. A
//! virus stops in quarantine and people are told; what cannot be checked
//! completely waits for an admin; without the scanner everything waits and we
//! are told. The scanner here is a stand-in (`tests/support/antivirus.rs`);
//! `tests/antivirus.rs` asks the real one.

mod support;

use app::alerts::{self, Recipients};
use app::jobs::{AskScanner, ClearQuarantine, ScanUpload};
use app::mail::{Alert, VirusFound};
use app::models::User;
use app::storage::{Folder, Storage, s3_error};
use app::tenancy;
use app::testing::fixtures;
use laravel::db;
use laravel::mail;
use laravel::queue;
use laravel::str::Ulid;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use support::antivirus::{TOO_DEEP, TOO_MUCH, stand_in_with, test_virus};
use support::folders::{Office, in_a, logged, office, refused};
use support::storage::{ENDPOINT, app_with_storage, app_without_scanner, pdf, storage_running};
use support::tools::tools_ready;
use support::trash::lease;

/// Opens only with a password.
const LOCKED: &[u8] = include_bytes!("files/formats/locked.pdf");

/// A file that needs no part of an upload but its content: in quarantine, as
/// the web server leaves it when all of it was sent.
async fn sent(
    company: Ulid,
    user: &User,
    name: &str,
    content: &[u8],
    for_document: Option<Ulid>,
) -> laravel::Result<Ulid> {
    let upload = fixtures::upload(company, user.id, name, "quarantined", None).await?;
    db::query!(
        "UPDATE uploads u SET storage_key = c.storage_folder || '/' || u.id, for_document_id = {for_document}
         FROM companies c WHERE c.id = u.company_id AND u.id = {upload}"
    )
    .update()
    .await?;
    replace(upload, content).await?;
    Ok(upload)
}

async fn key_of(upload: Ulid) -> laravel::Result<String> {
    let key = db::query!("SELECT storage_key FROM uploads WHERE id = {upload}")
        .scalar()
        .await?;
    Ok(key.expect("the upload"))
}

/// Put `content` in quarantine as the file of `upload`, whatever was there.
async fn replace(upload: Ulid, content: &[u8]) -> laravel::Result<()> {
    let size = i64::try_from(content.len()).expect("a small file");
    db::query!("UPDATE uploads SET size_bytes = {size} WHERE id = {upload}")
        .update()
        .await?;
    let config = laravel::config();
    let storage = config.section::<Storage>();
    storage
        .quarantine()?
        .put_object()
        .bucket(&storage.quarantine_bucket)
        .key(key_of(upload).await?)
        .body(content.to_vec().into())
        .send()
        .await
        .map_err(s3_error)?;
    Ok(())
}

async fn in_quarantine(upload: Ulid) -> laravel::Result<bool> {
    is_there(&key_of(upload).await?).await
}

async fn is_there(key: &str) -> laravel::Result<bool> {
    let config = laravel::config();
    let storage = config.section::<Storage>();
    let found = storage
        .quarantine()?
        .list_objects_v2()
        .bucket(&storage.quarantine_bucket)
        .prefix(key)
        .send()
        .await
        .map_err(s3_error)?;
    Ok(!found.contents().is_empty())
}

/// How many files the originals bucket holds for the company, in any copy.
async fn originals(company: Ulid) -> laravel::Result<usize> {
    let folder = tenancy::within(company, async |tx| Folder::of(tx, company).await).await?;
    let config = laravel::config();
    let storage = config.section::<Storage>();
    let copies = storage
        .originals()?
        .list_object_versions()
        .bucket(&storage.originals_bucket)
        .prefix(folder.prefix())
        .send()
        .await
        .map_err(s3_error)?;
    Ok(copies.versions().len() + copies.delete_markers().len())
}

const fn scan(company_id: Ulid, upload_id: Ulid) -> ScanUpload {
    ScanUpload {
        company_id,
        upload_id,
    }
}

/// The upload's state, and what its sender reads.
async fn outcome(upload: Ulid) -> laravel::Result<(String, Option<String>)> {
    let row = db::query!("SELECT status, reject_reason FROM uploads WHERE id = {upload}")
        .select_one()
        .await?
        .expect("the upload");
    Ok((row.try_get("status")?, row.try_get("reject_reason")?))
}

async fn status(upload: Ulid) -> laravel::Result<String> {
    Ok(outcome(upload).await?.0)
}

/// How its Version is marked, once there is one.
async fn unchecked(upload: Ulid) -> laravel::Result<Option<String>> {
    db::query!(
        "SELECT o.unchecked FROM uploads u
         JOIN versions v ON v.document_id = u.document_id
         JOIN original_files o ON o.version_id = v.id
         WHERE u.id = {upload}"
    )
    .select_one()
    .await?
    .expect("a Version")
    .try_get("unchecked")
}

/// The session of someone of company A who gave their password just now.
fn confirmed(office: &Office) -> Value {
    let mut session = in_a(office);
    session["reentry.confirmed_at"] = json!(laravel::now().timestamp().as_second());
    session
}

async fn held_files(app: &Application, office: &Office, user: &User) -> Vec<String> {
    let page = app
        .get("/inbox")
        .acting_as(user)
        .with_session(in_a(office))
        .await;
    page.assert_ok();
    let held = page.assert_inertia().prop("held").cloned();
    held.expect("the held files")
        .as_array()
        .expect("a list")
        .iter()
        .map(|file| file["id"].as_str().expect("an id").to_owned())
        .collect()
}

/// The roadmap's first criterion: a file with a virus never leaves
/// quarantine. Its sender and the admins are told, without the file's name,
/// and once.
#[laravel::test(app = app_with_storage)]
async fn a_virus_stops_in_quarantine_and_people_are_told(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let office = office().await?;
    let (a, b) = (office.pair.a.company, office.pair.b.company);
    let virus = test_virus();
    let upload = sent(a, &office.pia, "Invoice 77.txt", &virus, None).await?;
    app.job(scan(a, upload)).await.assert_succeeded();

    let (status, reason) = outcome(upload).await?;
    assert_eq!(status, "rejected");
    assert_eq!(reason.as_deref(), Some(app::quarantine::VIRUS));
    assert_eq!(originals(a).await?, 0, "nothing left quarantine");
    assert!(in_quarantine(upload).await?, "kept for 30 days");
    let entries = logged(a, "upload.infected").await?;
    assert_eq!(entries.len(), 1);
    assert_eq!((entries[0].0, entries[0].1), (upload, office.pia.id));
    assert_eq!(entries[0].2["virus"], "Eicar-Test-Signature");
    assert_eq!(entries[0].2["sha256"], hex::encode(Sha256::digest(&virus)));

    let mail = mail::fake();
    for company in [a, b] {
        app::quarantine::tell_of_viruses(company).await?;
    }
    app::quarantine::tell_of_viruses(a).await?;
    // Maria is the admin, Pia sent it; Jose hears nothing.
    mail.assert_queued_times::<VirusFound>(2);
    for person in [&office.pair.both, &office.pia] {
        mail.assert_queued_where::<VirusFound>(|email| email.has_to(&person.email));
    }
    for email in mail.queued::<VirusFound>() {
        let own = email.has_to(&office.pia.email);
        let html = email.html().expect("a page");
        assert!(html.contains("Eicar-Test-Signature"));
        assert_eq!(html.contains("A file you sent"), own);
        assert_eq!(html.contains("A file Pia Lim sent"), !own);
        // An inbox is not ours, and the name may tell of a closed Folder.
        assert!(!html.contains("Invoice 77"));
    }
    Ok(())
}

/// An admin who left is not told, and neither is a sender who did.
#[laravel::test(app = app_with_storage)]
async fn someone_deactivated_is_not_told_of_a_virus(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let office = office().await?;
    let a = office.pair.a.company;
    let upload = sent(a, &office.pia, "Invoice.txt", &test_virus(), None).await?;
    app.job(scan(a, upload)).await.assert_succeeded();
    db::query!("UPDATE memberships SET deactivated_at = now(), deactivated_by = {office.pair.both.id} WHERE company_id = {a} AND user_id = {office.pia.id}")
        .update()
        .await?;
    let mail = mail::fake();
    app::quarantine::tell_of_viruses(a).await?;
    mail.assert_queued_times::<VirusFound>(1);
    mail.assert_queued_where::<VirusFound>(|email| email.has_to(&office.pair.both.email));
    Ok(())
}

/// The scanner is wrong at times. Our staff lets one file through, for one
/// content, with a reason the company can read; never one that is too old,
/// another company's or one refused for something else.
#[laravel::test(app = app_with_storage)]
async fn our_staff_lets_one_file_through(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let office = office().await?;
    let (a, b) = (office.pair.a.company, office.pair.b.company);
    let upload = sent(a, &office.pia, "Invoice.txt", &test_virus(), None).await?;
    app.job(scan(a, upload)).await.assert_succeeded();
    let program = sent(a, &office.pia, "setup.pdf", b"MZ\x90\x00 a program", None).await?;
    app.job(scan(a, program)).await.assert_succeeded();
    assert_eq!(status(program).await?, "rejected");

    for (company, upload, reason) in [
        (b, upload, "Checked"),
        (a, program, "Checked"),
        (a, upload, "  "),
    ] {
        app.command(&format!(
            "upload:release {company} {upload} --reason '{reason}'"
        ))
        .await
        .assert_failed();
    }
    assert_eq!(status(upload).await?, "rejected");
    assert_eq!(status(program).await?, "rejected");

    // Something else is in its place by now: that was not let through.
    replace(upload, &[b"other ".as_slice(), &test_virus()].concat()).await?;
    app.command(&format!(
        "upload:release {a} {upload} --reason 'The test file'"
    ))
    .await
    .assert_successful();
    assert_eq!(status(upload).await?, "rejected", "another content");
    assert_eq!(logged(a, "upload.infected").await?.len(), 2);

    // That one now, as it is.
    app.command(&format!(
        "upload:release {a} {upload} --reason 'The test file'"
    ))
    .await
    .assert_successful();
    assert_eq!(status(upload).await?, "clean");
    assert_eq!(unchecked(upload).await?, None, "it was checked");
    assert!(!in_quarantine(upload).await?);

    // For 30 days, and then it is too late.
    let old = sent(a, &office.pia, "Old.txt", &test_virus(), None).await?;
    let late = sent(a, &office.pia, "Late.txt", &test_virus(), None).await?;
    for upload in [old, late] {
        app.job(scan(a, upload)).await.assert_succeeded();
    }
    let today = laravel::now();
    app.travel_to(today.plus(29.days()));
    app.command(&format!("upload:release {a} {old} --reason 'Safe'"))
        .await
        .assert_successful();
    app.travel_to(today.plus(31.days()));
    app.command(&format!("upload:release {a} {late} --reason 'Safe'"))
        .await
        .assert_failed();
    Ok(())
}

/// The roadmap's second criterion: without the scanner nothing is let
/// through, and nothing is lost. It goes on when the scanner is back.
#[laravel::test(app = app_without_scanner)]
async fn without_the_scanner_a_file_waits(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let office = office().await?;
    let a = office.pair.a.company;
    let upload = sent(a, &office.pia, "Lease.pdf", &pdf(40), None).await?;
    app.job(scan(a, upload))
        .await
        .assert_released_after(1.minutes());
    assert_eq!(status(upload).await?, "quarantined");
    assert_eq!(originals(a).await?, 0);
    assert!(in_quarantine(upload).await?);
    Ok(())
}

/// One that is there and fails over a file has given no verdict either.
#[laravel::test(app = app_with_storage)]
async fn a_scanner_that_fails_over_a_file_lets_nothing_through(
    app: Application,
) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let office = office().await?;
    let a = office.pair.a.company;
    let upload = sent(
        a,
        &office.pia,
        "Lease.pdf",
        &[&pdf(40), TOO_MUCH].concat(),
        None,
    )
    .await?;
    app.job(scan(a, upload))
        .await
        .assert_released_after(1.minutes());
    assert_eq!(status(upload).await?, "quarantined");
    assert_eq!(originals(a).await?, 0);
    Ok(())
}

fn app_with_old_signatures() -> Application {
    let socket = stand_in_with("Mon Jan 05 06:00:00 2026");
    app::testing::configure()
        .with_envs([
            ("STORAGE_ENDPOINT", ENDPOINT),
            ("QUARANTINE_ACCESS_KEY_ID", "dev-tests-quarantine"),
            ("QUARANTINE_SECRET_ACCESS_KEY", "dev-tests-quarantine"),
            ("ORIGINALS_ACCESS_KEY_ID", "dev-worker-originals"),
            ("ORIGINALS_SECRET_ACCESS_KEY", "dev-worker-originals"),
            ("ANTIVIRUS_SOCKET", &socket),
        ])
        .create()
}

fn day(day: i64) -> laravel::time::ZonedDateTime {
    laravel::time::civil::date(2026, 1, 5)
        .at(6, 0, 0, 0)
        .to_zoned_datetime(laravel::time::tz::TimeZone::UTC)
        .expect("a day")
        .plus(day.days())
}

/// The third criterion: a scanner with signatures of more than 7 days old
/// knows no new virus, so files wait; after 2 days we are told.
#[laravel::test(app = app_with_old_signatures)]
async fn with_old_signatures_files_wait_and_we_are_told(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let office = office().await?;
    let a = office.pair.a.company;
    let first = sent(a, &office.pia, "Lease.pdf", &pdf(40), None).await?;
    let us: Recipients = "ops@recordant.test".parse().expect("an address");
    let mail = mail::fake();

    app.travel_to(day(2));
    app.job(AskScanner {}).await.assert_succeeded();
    alerts::look(&us, &[]).await?;
    mail.assert_queued_times::<Alert>(0);

    app.travel_to(day(2).plus(1.seconds()));
    app.job(AskScanner {}).await.assert_succeeded();
    alerts::look(&us, &[]).await?;
    alerts::look(&us, &[]).await?;
    mail.assert_queued_times::<Alert>(1);
    mail.assert_queued_where::<Alert>(|email| {
        email.has_to("ops@recordant.test")
            && email.mailable().subject == "The virus scanner's signatures are old"
    });

    app.travel_to(day(7));
    app.job(scan(a, first)).await.assert_succeeded();
    assert_eq!(status(first).await?, "clean");
    let second = sent(a, &office.pia, "Lease 2.pdf", &pdf(41), None).await?;
    app.travel_to(day(7).plus(1.seconds()));
    app.job(scan(a, second))
        .await
        .assert_released_after(1.minutes());
    assert_eq!(status(second).await?, "quarantined");
    Ok(())
}

/// We hear of files that wait more than 15 minutes, in any company, once
/// when it starts and once when it is over; and of a scanner that is silent.
#[laravel::test(app = app_without_scanner)]
async fn we_are_told_when_files_wait_and_when_it_is_over(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, b) = (office.pair.a.company, office.pair.b.company);
    let us: Recipients = "ops@recordant.test, night@recordant.test"
        .parse()
        .expect("addresses");
    db::query!("DELETE FROM uploads WHERE status = 'quarantined'")
        .delete()
        .await?;
    let upload = fixtures::upload(b, office.pia.id, "x.pdf", "quarantined", None).await?;
    let mail = mail::fake();
    let now = laravel::now();
    let told = async |many: usize, subject: &str| -> laravel::Result<()> {
        alerts::look(&us, &[a, b]).await?;
        alerts::look(&us, &[a, b]).await?;
        assert_eq!(
            mail.queued::<Alert>()
                .iter()
                .filter(|email| email.mailable().subject == subject)
                .count(),
            many,
            "{subject}"
        );
        Ok(())
    };
    let (waits, over) = (
        "Files are waiting to be checked",
        "Files are being checked again",
    );
    let (silent, answers) = (
        "The virus scanner does not answer",
        "The virus scanner answers again",
    );
    db::query!(
        "UPDATE scanner_reports SET asked_at = now(), answered_at = now(), signatures_made_at = now()"
    )
    .update()
    .await?;
    // The scanner is asked and says nothing.
    app.job(AskScanner {}).await.assert_succeeded();
    app.travel_to(now.plus(14.minutes()));
    told(0, waits).await?;
    told(0, silent).await?;
    app.travel_to(now.plus(16.minutes()));
    app.job(AskScanner {}).await.assert_succeeded();
    // Both of us, once.
    told(2, waits).await?;
    told(2, silent).await?;

    db::query!("UPDATE uploads SET status = 'rejected' WHERE id = {upload}")
        .update()
        .await?;
    told(2, over).await?;
    told(0, answers).await?;
    db::query!("UPDATE scanner_reports SET answered_at = now() + interval '16 minutes'")
        .update()
        .await?;
    told(2, answers).await?;
    told(2, waits).await?;
    Ok(())
}

/// The fourth criterion, D-048: a file that opens only with a password waits
/// for an admin. Accepted, after their password, it becomes a Document that
/// says so for good; nothing is ever made from it.
#[laravel::test(app = app_with_storage)]
async fn a_file_with_a_password_waits_for_an_admin(app: Application) -> laravel::Result<()> {
    if !storage_running() || !tools_ready() {
        return Ok(());
    }
    let office = office().await?;
    let a = office.pair.a.company;
    let maria = &office.pair.both;
    let upload = sent(a, &office.pia, "Payslip.pdf", LOCKED, None).await?;
    app.job(scan(a, upload)).await.assert_succeeded();
    let (is, reason) = outcome(upload).await?;
    assert_eq!(is, "held");
    assert!(reason.expect("a reason").contains("only with a password"));
    assert_eq!(originals(a).await?, 0);
    assert_eq!(logged(a, "upload.held").await?[0].2["held_for"], "password");
    // The company's other held file is the fixture's.
    assert!(
        held_files(&app, &office, maria)
            .await
            .contains(&upload.to_string())
    );
    assert!(held_files(&app, &office, &office.pia).await.is_empty());

    let accept = format!("/uploads/{upload}/accept");
    // No admin, no password, or another company at work: nothing happens.
    app.post(&accept)
        .acting_as(&office.pia)
        .with_session(confirmed(&office))
        .await
        .assert_forbidden();
    assert_eq!(
        refused("ability:admin").await?,
        [(Some(office.pia.id), Some(a))]
    );
    app.post(&accept)
        .acting_as(maria)
        .with_session(in_a(&office))
        .await
        .assert_invalid(&["reentry"]);
    let mut other = confirmed(&office);
    other["company_id"] = json!(office.pair.b.company.to_string());
    app.post(&accept)
        .acting_as(maria)
        .with_session(other)
        .await
        .assert_not_found();
    assert_eq!(status(upload).await?, "held");

    app.post(&accept)
        .acting_as(maria)
        .with_session(confirmed(&office))
        .await
        .assert_redirect();
    assert_eq!(status(upload).await?, "clean");
    assert_eq!(unchecked(upload).await?.as_deref(), Some("password"));
    let entries = logged(a, "upload.accepted").await?;
    assert_eq!((entries[0].0, entries[0].1), (upload, maria.id));
    // A second admin, a moment later, finds nothing to decide.
    app.post(&accept)
        .acting_as(maria)
        .with_session(confirmed(&office))
        .await
        .assert_not_found();

    let id = laravel::str::ulid();
    let made = tenancy::within(a, async |tx| {
        db::query!(
            tx,
            "INSERT INTO derived_files (company_id, id, version_id, kind, storage_key, media_type, size_bytes)
             SELECT {a}, {id}, v.id, 'text', (SELECT storage_folder FROM companies WHERE id = {a}) || '/t', 'text/plain', 1
             FROM uploads u JOIN versions v ON v.document_id = u.document_id WHERE u.id = {upload}"
        )
        .insert()
        .await
    })
    .await;
    let error = format!("{:#}", made.expect_err("nothing is made from it"));
    assert!(
        error.contains("nothing is made from a file that was not checked"),
        "{error}"
    );
    Ok(())
}

/// What the scanner cannot look into completely is held too, and accepting
/// it is for that content alone.
#[laravel::test(app = app_with_storage)]
async fn an_admin_accepts_one_content_and_no_other(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let office = office().await?;
    let a = office.pair.a.company;
    let deep = [b"%PDF-1.7\n".as_slice(), TOO_DEEP].concat();
    let upload = sent(a, &office.pia, "Plans.pdf", &deep, None).await?;
    app.job(scan(a, upload)).await.assert_succeeded();
    let (is, reason) = outcome(upload).await?;
    assert_eq!(is, "held");
    assert!(
        reason
            .expect("a reason")
            .contains("too large or packed too deeply")
    );

    let accept = async || {
        app.post(format!("/uploads/{upload}/accept"))
            .acting_as(&office.pair.both)
            .with_session(confirmed(&office))
            .await
            .assert_redirect();
    };
    replace(upload, &[&deep, b" and more".as_slice()].concat()).await?;
    accept().await;
    assert_eq!(status(upload).await?, "held", "another content");
    accept().await;
    assert_eq!(status(upload).await?, "clean");
    assert_eq!(unchecked(upload).await?.as_deref(), Some("unfinished"));

    // Accepting the risk of a file nobody could look into is not accepting a
    // virus.
    let worse = sent(a, &office.pia, "Plans 2.pdf", &deep, None).await?;
    app.job(scan(a, worse)).await.assert_succeeded();
    replace(worse, &test_virus()).await?;
    app.post(format!("/uploads/{worse}/accept"))
        .acting_as(&office.pair.both)
        .with_session(confirmed(&office))
        .await
        .assert_redirect();
    assert_eq!(status(worse).await?, "rejected");
    Ok(())
}

/// An admin refuses one at once; its sender reads why.
#[laravel::test(app = app_with_storage)]
async fn an_admin_refuses_a_held_file(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let office = office().await?;
    let a = office.pair.a.company;
    let upload = sent(
        a,
        &office.pia,
        "Plans.pdf",
        &[b"%PDF ", TOO_DEEP].concat(),
        None,
    )
    .await?;
    app.job(scan(a, upload)).await.assert_succeeded();
    let refuse = async |user: &User| {
        app.post(format!("/uploads/{upload}/refuse"))
            .acting_as(user)
            .with_session(in_a(&office))
            .await
    };
    refuse(&office.pia).await.assert_forbidden();
    assert_eq!(status(upload).await?, "held");
    refuse(&office.pair.both).await.assert_redirect();
    let (is, reason) = outcome(upload).await?;
    assert_eq!(is, "rejected");
    assert!(reason.expect("a reason").starts_with("An admin decided"));
    assert_eq!(logged(a, "upload.refused").await?.len(), 1);
    assert_eq!(logged(a, "upload.accepted").await?.len(), 0);
    assert_eq!(originals(a).await?, 0);
    Ok(())
}

/// A held file for a Folder an admin cannot open is no business of theirs:
/// they neither see it nor decide (D-152). Once they can open it, they do.
#[laravel::test]
async fn an_admin_decides_only_about_files_they_may_know_of(
    app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let maria = &office.pair.both;
    let (document, _, _) = lease(&office);
    let hold = async |document: Option<Ulid>| -> laravel::Result<Ulid> {
        let upload = fixtures::upload(a, office.jose.id, "Warning.pdf", "held", None).await?;
        db::query!("UPDATE uploads SET for_document_id = {document} WHERE id = {upload}")
            .update()
            .await?;
        Ok(upload)
    };
    let secret = fixtures::document(a, "Warning, P. Lim", office.jose.id).await?;
    fixtures::file(a, secret, office.personnel).await?;
    let (open, closed) = (hold(Some(document)).await?, hold(Some(secret)).await?);
    // Attached on a Contact's page, for the same Folder.
    let attached = hold(None).await?;
    let contact = office.pair.a.contacts[0];
    db::query!(
        "INSERT INTO upload_attachments (company_id, upload_id, document_type_id, folder_id, link_type_id, contact_id)
         SELECT {a}, {attached}, (SELECT id FROM document_types WHERE company_id = {a} LIMIT 1), {office.personnel},
                (SELECT id FROM link_types WHERE company_id = {a} LIMIT 1), {contact}"
    )
    .insert()
    .await?;

    let seen = held_files(&app, &office, maria).await;
    assert!(seen.contains(&open.to_string()));
    for hidden in [closed, attached] {
        assert!(!seen.contains(&hidden.to_string()));
        for decision in ["accept", "refuse"] {
            app.post(format!("/uploads/{hidden}/{decision}"))
                .acting_as(maria)
                .with_session(confirmed(&office))
                .await
                .assert_not_found();
        }
        assert_eq!(status(hidden).await?, "held");
    }
    fixtures::grant_person(a, office.personnel, maria.id, "view").await?;
    let seen = held_files(&app, &office, maria).await;
    assert!(seen.contains(&closed.to_string()) && seen.contains(&attached.to_string()));
    Ok(())
}

/// The fifth criterion: what nobody finishes, decides about or needs any
/// more leaves quarantine. What still waits its time stays.
#[laravel::test(app = app_with_storage)]
async fn what_is_left_behind_is_cleared(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let office = office().await?;
    let a = office.pair.a.company;
    let put = async |state: &str, days: i64| -> laravel::Result<Ulid> {
        let upload = sent(a, &office.pia, "Plans.pdf", b"%PDF", None).await?;
        db::query!(
            "UPDATE uploads SET status = {state}, created_at = now() - make_interval(secs => {days} * 86400.0 + 60),
                    updated_at = now() - make_interval(secs => {days} * 86400.0 + 60), held_for = CASE WHEN {state} = 'held' THEN 'unfinished' END,
                    sha256 = repeat('a', 64)
             WHERE id = {upload}"
        )
        .update()
        .await?;
        Ok(upload)
    };
    let gone = put("uploading", 7).await?;
    // Its parts were never put together.
    let config = laravel::config();
    let storage = config.section::<Storage>();
    let started = storage
        .quarantine()?
        .create_multipart_upload()
        .bucket(&storage.quarantine_bucket)
        .key(key_of(gone).await?)
        .send()
        .await
        .map_err(s3_error)?;
    let parts = started.upload_id().expect("its upload");
    db::query!("UPDATE uploads SET s3_upload_id = {parts} WHERE id = {gone}")
        .update()
        .await?;
    let gone_key = key_of(gone).await?;
    let recent = put("uploading", 6).await?;
    let nobody = put("held", 30).await?;
    let undecided = put("held", 29).await?;
    let refused = put("rejected", 30).await?;
    let lately = put("rejected", 29).await?;
    let waits = put("quarantined", 60).await?;
    let mut removed = Vec::new();
    for upload in [gone, nobody, refused] {
        removed.push(key_of(upload).await?);
    }
    app.job(ClearQuarantine { company_id: a })
        .await
        .assert_succeeded();
    // Again, and for the other company: no more goes.
    for company_id in [a, office.pair.b.company] {
        app.job(ClearQuarantine { company_id })
            .await
            .assert_succeeded();
    }

    for key in &removed {
        assert!(!is_there(key).await?, "{key}");
    }
    let left = storage
        .quarantine()?
        .list_parts()
        .bucket(&storage.quarantine_bucket)
        .key(&gone_key)
        .upload_id(parts)
        .send()
        .await;
    assert!(left.is_err(), "the parts of an unfinished upload go too");
    for stays in [recent, undecided, lately, waits] {
        assert!(in_quarantine(stays).await?, "{stays}");
    }
    let rows: Option<i64> = db::query!("SELECT count(*) FROM uploads WHERE id = {gone}")
        .scalar()
        .await?;
    assert_eq!(rows, Some(0));
    let (is, reason) = outcome(nobody).await?;
    assert_eq!(is, "rejected");
    assert_eq!(reason.as_deref(), Some(app::quarantine::NOBODY_DECIDED));
    let entries = logged(a, "upload.rejected").await?;
    assert_eq!(entries.iter().filter(|entry| entry.0 == nobody).count(), 1);
    assert_eq!(entries.iter().filter(|entry| entry.0 == refused).count(), 0);
    for (upload, is) in [
        (recent, "uploading"),
        (undecided, "held"),
        (waits, "quarantined"),
    ] {
        assert_eq!(status(upload).await?, is);
    }
    Ok(())
}

fn app_that_tells_us() -> Application {
    app::testing::configure()
        .with_envs([
            ("ANTIVIRUS_SOCKET", "/nowhere/clamd.sock"),
            ("ALERTS_TO", "ops@recordant.test"),
        ])
        .create()
}

/// The commands of the scheduler look at every company, and tell the
/// addresses in the settings.
#[laravel::test(app = app_that_tells_us)]
async fn the_commands_look_at_every_company(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, b) = (office.pair.a.company, office.pair.b.company);
    for company in [a, b] {
        let upload = fixtures::upload(company, office.pair.both.id, "x", "rejected", None).await?;
        db::query!("UPDATE uploads SET virus = 'Eicar-Test-Signature' WHERE id = {upload}")
            .update()
            .await?;
    }
    let waits = fixtures::upload(b, office.pair.both.id, "y", "quarantined", None).await?;
    db::query!("UPDATE uploads SET created_at = now() - interval '16 minutes', updated_at = now() - interval '16 minutes' WHERE id = {waits}")
        .update()
        .await?;

    let mail = mail::fake();
    app.command("uploads:watch").await.assert_successful();
    app.command("uploads:watch").await.assert_successful();
    mail.assert_queued_times::<VirusFound>(2);
    mail.assert_queued_where::<Alert>(|email| email.has_to("ops@recordant.test"));

    let queue = queue::fake();
    app.command("scanner:ask").await.assert_successful();
    queue.assert_pushed_times::<AskScanner>(1);
    app.command("uploads:clear").await.assert_successful();
    for company in [a, b] {
        queue.assert_pushed_where::<ClearQuarantine>(|job| job.company_id == company);
    }
    Ok(())
}

/// The scheduler does its part.
#[laravel::test]
async fn the_checks_of_files_are_looked_after(app: Application) {
    app.command("schedule:list")
        .await
        .assert_successful()
        .assert_output_contains("uploads:watch")
        .assert_output_contains("scanner:ask")
        .assert_output_contains("uploads:clear");
}

/// Our own addresses: one or more, and a mistake is no address.
#[laravel::test]
fn whom_to_tell(_app: Application) {
    let two: Recipients = " a@b.test ,, c@d.test ".parse().expect("two");
    assert_eq!(two.iter().collect::<Vec<_>>(), ["a@b.test", "c@d.test"]);
    assert!(!two.is_empty());
    assert!("".parse::<Recipients>().expect("none").is_empty());
    for wrong in ["ops", "@b.test", "ops@home", "a@b.test, ops"] {
        assert!(wrong.parse::<Recipients>().is_err(), "{wrong}");
    }
}
