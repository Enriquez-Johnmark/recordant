//! Scan-to-email (W10.4, D-256): whose mail reaches whose Inbox, what is held
//! for an admin, and that nothing of a message is kept but its files.

mod support;

use app::jobs::{ScanUpload, TakeMail};
use app::mail::MailHeld;
use app::models::User;
use app::scan_mail::{self, ScanMail};
use app::storage::{Folder, Storage};
use app::tenancy;
use app::testing::fixtures;
use laravel::db;
use laravel::mail;
use laravel::queue;
use laravel::str::{self, Ulid};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::folders::{Office, in_a, office};
use support::storage::{app_with_storage, configure_with_storage, pdf, storage_running};

const PAGE: &str = "/scan-to-email";
const DOMAIN: &str = "in.recordant.test";
const COPIER: &str = "copier@delacruz.test";
const GOOD: &str = "Authentication-Results: amazonses.com; dmarc=pass header.from=delacruz.test";

/// A bucket's corner of this test's own, for messages.
struct Post {
    storage: Storage,
    settings: ScanMail,
}

impl Post {
    fn new() -> Self {
        let mut storage = (*laravel::config().section::<Storage>()).clone();
        storage.mail_prefix = format!("arrived/{}/", str::ulid());
        let settings = (*laravel::config().section::<ScanMail>()).clone();
        Self { storage, settings }
    }

    /// As the mail service would put it there.
    async fn sent(&self, raw: Vec<u8>) -> laravel::Result<String> {
        let key = format!("{}{}", self.storage.mail_prefix, str::ulid());
        self.storage
            .arrived()?
            .put_object()
            .bucket(&self.storage.mail_bucket)
            .key(&key)
            .body(raw.into())
            .send()
            .await
            .map_err(app::storage::s3_error)?;
        Ok(key)
    }

    async fn take(&self) -> laravel::Result<()> {
        scan_mail::take(&self.storage, &self.settings).await
    }

    async fn there(&self) -> laravel::Result<Vec<String>> {
        self.storage.arrived_mail().await
    }
}

/// An email with `files`, each a name and its bytes.
fn email(proof: &str, from: &str, to: &str, files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut raw = format!(
        "{proof}\r\nFrom: Copier <{from}>\r\nTo: {to}@{DOMAIN}\r\nSubject: SECRET-SUBJECT\r\n\
         MIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=\"b\"\r\n\r\n\
         --b\r\nContent-Type: text/plain\r\n\r\nSECRET-TEXT\r\n"
    )
    .into_bytes();
    for (name, bytes) in files {
        raw.extend(
            format!(
                "--b\r\nContent-Type: application/pdf\r\nContent-Transfer-Encoding: base64\r\n\
                 Content-Disposition: attachment; filename=\"{name}\"\r\n\r\n{}\r\n",
                base64(bytes)
            )
            .into_bytes(),
        );
    }
    raw.extend(b"--b--\r\n");
    raw
}

fn base64(bytes: &[u8]) -> String {
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

#[derive(Debug, PartialEq, db::FromRow)]
struct Mail {
    id: Ulid,
    from_email: Option<String>,
    proven: bool,
    files: i32,
    state: String,
    why: Option<String>,
    user_id: Option<i64>,
}

async fn mails(company: Ulid) -> laravel::Result<Vec<Mail>> {
    db::query!(
        "SELECT id, from_email, proven, files, state, why, user_id FROM mail_messages
         WHERE company_id = {company} ORDER BY id"
    )
    .select_as::<Mail>()
    .await
}

/// The one message of `company`: its state and why.
async fn the_mail(company: Ulid) -> laravel::Result<(String, Option<String>)> {
    let mut mails = mails(company).await?;
    assert_eq!(mails.len(), 1);
    let mail = mails.remove(0);
    Ok((mail.state, mail.why))
}

#[derive(Debug, PartialEq, db::FromRow)]
struct Sent {
    id: Ulid,
    user_id: i64,
    filename: String,
    status: String,
    reject_reason: Option<String>,
}

async fn uploads(company: Ulid) -> laravel::Result<Vec<Sent>> {
    db::query!(
        "SELECT id, user_id, filename, status, reject_reason FROM uploads
         WHERE company_id = {company} AND channel = 'email' ORDER BY created_at, id"
    )
    .select_as::<Sent>()
    .await
}

/// A name for a new file of `company` in storage.
async fn key_in(company: Ulid) -> laravel::Result<String> {
    let folder = tenancy::within(company, async |tx| Folder::of(tx, company).await).await?;
    Ok(folder.new_upload())
}

async fn check(app: &Application, company: Ulid, upload: Ulid) {
    let job = ScanUpload {
        company_id: company,
        upload_id: upload,
    };
    app.job(job).await.assert_succeeded();
}

/// The company's entries that begin with `action`: which, who did it and the
/// details.
async fn entries(
    company: Ulid,
    action: &str,
) -> laravel::Result<Vec<(String, Option<i64>, Value)>> {
    db::query!(
        "SELECT l.action, l.actor_id, coalesce(p.payload, '{{}}'::jsonb) FROM activity_log l
         LEFT JOIN activity_payloads p ON p.company_id = l.company_id AND p.entry_id = l.id
         WHERE l.company_id = {company} AND starts_with(l.action, {action}) ORDER BY l.id"
    )
    .select_as::<(String, Option<i64>, Value)>()
    .await
}

async fn run(sql: &str) -> laravel::Result<()> {
    let sql = sql.to_owned();
    db::transaction(async |tx| {
        tx.query(db::AssertSqlSafe(sql.clone()))
            .unprepared()
            .await?;
        Ok(())
    })
    .await
}

async fn send(
    app: &Application,
    office: &Office,
    user: &User,
    uri: &str,
    body: Value,
) -> TestResponse {
    app.post(uri)
        .acting_as(user)
        .with_session(in_a(office))
        .json(body)
        .await
}

async fn delete(app: &Application, office: &Office, user: &User, uri: &str) -> TestResponse {
    app.delete(uri)
        .acting_as(user)
        .with_session(in_a(office))
        .await
}

async fn page(app: &Application, office: &Office, user: &User) -> Value {
    let page = app
        .get(PAGE)
        .acting_as(user)
        .with_session(in_a(office))
        .await;
    page.assert_ok();
    page.assert_inertia().prop("page").cloned().expect("a page")
}

#[laravel::test(app = app_with_storage)]
async fn what_an_approved_copier_sends_waits_in_the_inbox_chosen_for_it(
    app: Application,
) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let office = office().await?;
    let (a, b) = (office.pair.a.company, office.pair.b.company);
    let maria = office.pair.both.id;
    let word = fixtures::mail_address(a, maria).await?;
    fixtures::mail_address(b, maria).await?;
    fixtures::mail_sender(a, COPIER, office.jose.id, maria).await?;
    let post = Post::new();
    let (one, two) = (pdf(900), pdf(1200));
    post.sent(email(
        GOOD,
        COPIER,
        &word,
        &[("Scan 1.pdf", &one), ("Scan 2.pdf", &two)],
    ))
    .await?;
    let sent = queue::fake();
    post.take().await?;
    sent.assert_pushed_times::<ScanUpload>(2);
    drop(sent);

    let mail = mails(a).await?;
    assert_eq!(mail.len(), 1);
    assert_eq!(
        (mail[0].state.as_str(), mail[0].proven, mail[0].files),
        ("taken", true, 2)
    );
    assert_eq!(mail[0].user_id, Some(office.jose.id));
    let files = uploads(a).await?;
    let mut names: Vec<_> = files.iter().map(|file| file.filename.as_str()).collect();
    names.sort_unstable();
    assert_eq!(names, ["Scan 1.pdf", "Scan 2.pdf"]);
    assert!(files.iter().all(|file| file.user_id == office.jose.id));
    assert!(mails(b).await?.is_empty() && uploads(b).await?.is_empty());

    // The message stays until its files are checked, and is read once.
    let _quiet = queue::fake();
    post.take().await?;
    assert_eq!(post.there().await?.len(), 1);
    assert_eq!(uploads(a).await?.len(), 2);
    for file in &files {
        check(&app, a, file.id).await;
    }
    assert!(uploads(a).await?.iter().all(|file| file.status == "clean"));
    post.take().await?;
    assert_eq!(post.there().await?, Vec::<String>::new());

    // They are in Jose's Inbox, and say where they are from.
    let inbox = app
        .get("/inbox")
        .acting_as(&office.jose)
        .with_session(in_a(&office))
        .await;
    inbox.assert_ok();
    let items = inbox
        .assert_inertia()
        .prop("items")
        .cloned()
        .expect("items");
    let items = items.as_array().expect("a list");
    let theirs = |item: &&Value| item["by_email"] == COPIER;
    assert_eq!(items.iter().filter(theirs).count(), 2);
    assert!(items.len() > 2, "what came another way says no address");

    // Each came as it was sent.
    let sizes: Vec<i64> = db::query!(
        "SELECT o.size_bytes FROM original_files o JOIN versions v ON v.id = o.version_id
         WHERE v.company_id = {a} AND v.channel = 'email' ORDER BY o.size_bytes"
    )
    .select_as::<(i64,)>()
    .await?
    .into_iter()
    .map(|(size,)| size)
    .collect();
    assert_eq!(sizes, [900, 1200]);

    // The log says who sent them, for nobody here did.
    let uploaded = entries(a, "document.uploaded").await?;
    assert_eq!(uploaded.len(), 2);
    for (_, by, details) in uploaded {
        assert_eq!((by, &details["mail_id"]), (None, &json!(mail[0].id)));
    }
    let log = app
        .get("/activity")
        .acting_as(&office.pair.both)
        .with_session(in_a(&office))
        .await;
    assert!(log.text().contains("copier@delacruz.test (by email)"));

    // Filed, its page says so to whoever may add to it, and to nobody else.
    let document: Option<Ulid> = db::query!(
        "SELECT v.document_id FROM versions v WHERE v.company_id = {a} AND v.channel = 'email' LIMIT 1"
    )
    .scalar()
    .await?;
    let document = document.expect("a Document");
    fixtures::file(a, document, office.contracts).await?;
    fixtures::grant_person(a, office.contracts, office.vera.id, "view").await?;
    for (reader, reads) in [(&office.pair.both, true), (&office.vera, false)] {
        let page = app
            .get(format!("/documents/{document}"))
            .acting_as(reader)
            .with_session(in_a(&office))
            .await;
        page.assert_ok();
        let said = page.text();
        assert_eq!(said.contains("copier@delacruz.test (by email)"), reads);
        assert_eq!(said.contains(COPIER), reads);
    }

    // Nothing of what it said is anywhere.
    let kept: Option<i64> = db::query!(
        "SELECT count(*) FROM (SELECT m::text AS t FROM mail_messages m UNION ALL SELECT p.payload::text FROM activity_payloads p
                               UNION ALL SELECT u::text FROM uploads u) x WHERE x.t LIKE '%SECRET-%'"
    )
    .scalar()
    .await?;
    assert_eq!(kept, Some(0));
    Ok(())
}

#[laravel::test(app = app_with_storage)]
async fn what_is_not_known_waits_for_an_admin(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let office = office().await?;
    let a = office.pair.a.company;
    let maria = &office.pair.both;
    let word = fixtures::mail_address(a, maria.id).await?;
    let post = Post::new();
    let file = pdf(700);
    let files: &[(&str, &[u8])] = &[("Scan.pdf", &file)];
    let _quiet = queue::fake();

    // From someone nobody approved, not proven, or for someone who left.
    fixtures::mail_sender(a, COPIER, office.jose.id, maria.id).await?;
    fixtures::mail_sender(a, "pia@delacruz.test", office.pia.id, maria.id).await?;
    db::query!(
        "UPDATE memberships SET deactivated_at = now(), deactivated_by = {maria.id} WHERE company_id = {a} AND user_id = {office.pia.id}"
    )
    .update()
    .await?;
    for (proof, from) in [
        (GOOD, "new@delacruz.test"),
        ("X-Any: 1", COPIER),
        (GOOD, "pia@delacruz.test"),
    ] {
        post.sent(email(proof, from, &word, files)).await?;
        post.take().await?;
    }
    let held = mails(a).await?;
    let why: Vec<_> = held
        .iter()
        .map(|mail| (mail.state.as_str(), mail.why.as_deref(), mail.proven))
        .collect();
    assert_eq!(
        why,
        [
            ("held", Some("sender"), true),
            ("held", Some("unproven"), false),
            ("held", Some("person"), true)
        ]
    );
    post.take().await?;
    assert!(uploads(a).await?.is_empty());
    assert_eq!(post.there().await?.len(), 3);
    let noted = entries(a, "upload.mail_").await?;
    assert_eq!(noted.len(), 3);
    assert_eq!(
        noted[0],
        (
            "upload.mail_held".to_owned(),
            None,
            json!({ "mail_id": held[0].id })
        )
    );

    // The page lists them, newest first, with the person of an approved one.
    let there = page(&app, &office, maria).await;
    let listed = there["messages"].as_array().expect("messages");
    assert_eq!(listed.len(), 3);
    let copier = listed
        .iter()
        .find(|one| one["from"] == COPIER)
        .expect("the copier's");
    assert_eq!(copier["to_id"], json!(office.jose.id));
    let inbox = app
        .get("/inbox")
        .acting_as(maria)
        .with_session(in_a(&office))
        .await;
    assert_eq!(inbox.assert_inertia().prop("emails_held"), Some(&json!(3)));
    let inbox = app
        .get("/inbox")
        .acting_as(&office.jose)
        .with_session(in_a(&office))
        .await;
    assert_eq!(
        inbox.assert_inertia().prop("emails_held"),
        Some(&json!(0)),
        "only an admin is told"
    );

    // An unproven sender is never approved with it.
    let path = |mail: &Mail| format!("{PAGE}/messages/{}", mail.id);
    let let_in = |mail: &Mail| format!("{}/let-in", path(mail));
    let answer = send(
        &app,
        &office,
        maria,
        &let_in(&held[1]),
        json!({ "user": office.jose.id, "approve": true }),
    )
    .await;
    answer.assert_invalid(&["approve"]);
    let answer = send(
        &app,
        &office,
        maria,
        &let_in(&held[0]),
        json!({ "user": office.pia.id }),
    )
    .await;
    answer.assert_invalid(&["user"]);
    assert!(mails(a).await?.iter().all(|mail| mail.state == "held"));

    // One is let in with its sender approved, one without, one removed.
    let jobs = queue::fake();
    send(
        &app,
        &office,
        maria,
        &let_in(&held[0]),
        json!({ "user": office.jose.id, "approve": true }),
    )
    .await
    .assert_redirect_to(PAGE);
    jobs.assert_pushed_times::<TakeMail>(1);
    drop(jobs);
    let _quiet = queue::fake();
    send(
        &app,
        &office,
        maria,
        &let_in(&held[1]),
        json!({ "user": office.vera.id }),
    )
    .await
    .assert_redirect_to(PAGE);
    delete(&app, &office, maria, &path(&held[2]))
        .await
        .assert_redirect_to(PAGE);
    // What was decided stays so.
    send(
        &app,
        &office,
        maria,
        &let_in(&held[2]),
        json!({ "user": office.jose.id }),
    )
    .await
    .assert_not_found();
    delete(&app, &office, maria, &path(&held[0]))
        .await
        .assert_not_found();

    post.take().await?;
    let states: Vec<_> = mails(a).await?.into_iter().map(|mail| mail.state).collect();
    assert_eq!(states, ["taken", "taken", "removed"]);
    let files = uploads(a).await?;
    let whose: Vec<_> = files.iter().map(|file| file.user_id).collect();
    assert_eq!(whose, [office.jose.id, office.vera.id]);
    assert_eq!(post.there().await?.len(), 2, "the removed one is gone");
    for file in &files {
        check(&app, a, file.id).await;
    }
    post.take().await?;
    assert_eq!(post.there().await?, Vec::<String>::new());

    let said: Vec<_> = entries(a, "upload.").await?;
    let said: Vec<_> = said
        .into_iter()
        .filter(|(action, ..)| action != "upload.mail_held")
        .collect();
    assert_eq!(
        said,
        [
            (
                "upload.sender_approved".to_owned(),
                Some(maria.id),
                json!({ "email": "new@delacruz.test", "person_id": office.jose.id })
            ),
            (
                "upload.mail_let_in".to_owned(),
                Some(maria.id),
                json!({ "mail_id": held[0].id, "person_id": office.jose.id })
            ),
            (
                "upload.mail_let_in".to_owned(),
                Some(maria.id),
                json!({ "mail_id": held[1].id, "person_id": office.vera.id })
            ),
            (
                "upload.mail_removed".to_owned(),
                Some(maria.id),
                json!({ "mail_id": held[2].id })
            ),
        ]
    );
    Ok(())
}

#[laravel::test(app = app_with_storage)]
async fn mail_that_brings_nothing_is_thrown_away(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let office = office().await?;
    let (a, b) = (office.pair.a.company, office.pair.b.company);
    let maria = office.pair.both.id;
    let word = fixtures::mail_address(a, maria).await?;
    let theirs = fixtures::mail_address(b, maria).await?;
    fixtures::mail_sender(a, COPIER, office.jose.id, maria).await?;
    let post = Post::new();
    let file = pdf(700);
    let files: &[(&str, &[u8])] = &[("Scan.pdf", &file)];
    let _quiet = queue::fake();

    // To an address nobody has, and what is no message at all.
    post.sent(email(GOOD, COPIER, "scan-nobodyhashex", files))
        .await?;
    post.sent(Vec::new()).await?;
    post.take().await?;
    assert_eq!(post.there().await?, Vec::<String>::new());
    assert!(mails(a).await?.is_empty());

    // To one of a company that is suspended or leaving, or that was stopped.
    for change in [
        "UPDATE companies SET status = 'suspended', suspended_at = now()",
        "UPDATE companies SET status = 'active', suspended_at = NULL, leaving_at = now()",
        "UPDATE companies SET leaving_at = NULL",
    ] {
        run(&format!("{change} WHERE id = '{b}'")).await?;
        if change.ends_with("NULL") {
            run(&format!(
                "UPDATE mail_addresses SET ended_at = now() WHERE company_id = '{b}'"
            ))
            .await?;
        }
        post.sent(email(GOOD, COPIER, &theirs, files)).await?;
        post.take().await?;
        assert_eq!(post.there().await?, Vec::<String>::new(), "{change}");
        assert!(mails(b).await?.is_empty(), "{change}");
    }

    // Without a file, and with too many.
    post.sent(email(GOOD, COPIER, &word, &[])).await?;
    post.take().await?;
    assert_eq!(
        the_mail(a).await?,
        ("nothing".to_owned(), Some("no_file".to_owned()))
    );
    run("DELETE FROM mail_messages").await?;
    post.take().await?;
    run("DELETE FROM mail_messages").await?;
    let small: &[u8] = b"x";
    let many: Vec<(&str, &[u8])> = (0..51).map(|_| ("a.pdf", small)).collect();
    let post = Post::new();
    post.sent(email(GOOD, COPIER, &word, &many)).await?;
    post.take().await?;
    assert_eq!(
        the_mail(a).await?,
        ("nothing".to_owned(), Some("too_many".to_owned()))
    );
    post.take().await?;
    assert_eq!(post.there().await?, Vec::<String>::new());
    assert!(uploads(a).await?.is_empty());

    // 50 are not too many.
    post.sent(email(GOOD, COPIER, &word, &many[..50])).await?;
    post.take().await?;
    assert_eq!(uploads(a).await?.len(), 50);

    // One message to two companies is of both, each by its own rules.
    run(&format!(
        "UPDATE mail_addresses SET ended_at = NULL WHERE company_id = '{b}'"
    ))
    .await?;
    let post = Post::new();
    post.sent(email(
        GOOD,
        COPIER,
        &format!("{word}@{DOMAIN}, {theirs}"),
        files,
    ))
    .await?;
    post.take().await?;
    assert_eq!(uploads(a).await?.len(), 51);
    assert_eq!(
        the_mail(b).await?,
        ("held".to_owned(), Some("sender".to_owned()))
    );
    assert!(uploads(b).await?.is_empty());
    let last = uploads(a).await?.pop().expect("the last");
    check(&app, a, last.id).await;
    post.take().await?;
    assert_eq!(
        post.there().await?.len(),
        1,
        "company B may still let it in"
    );
    Ok(())
}

#[laravel::test(app = app_with_storage)]
async fn a_file_whose_message_is_gone_is_refused(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let office = office().await?;
    let a = office.pair.a.company;
    let maria = office.pair.both.id;
    let word = fixtures::mail_address(a, maria).await?;
    fixtures::mail_sender(a, COPIER, office.jose.id, maria).await?;
    let post = Post::new();
    let (one, two) = (pdf(700), pdf(800));
    let key = post
        .sent(email(
            GOOD,
            COPIER,
            &word,
            &[("One.pdf", &one), ("Two.pdf", &two)],
        ))
        .await?;
    let _quiet = queue::fake();
    post.take().await?;
    let files = uploads(a).await?;
    // The size says another file is meant.
    let first = files[0].id;
    run(&format!(
        "UPDATE uploads SET size_bytes = 701 WHERE id = '{first}'"
    ))
    .await?;
    check(&app, a, files[0].id).await;
    post.storage.drop_mail(&key).await?;
    check(&app, a, files[1].id).await;
    for file in uploads(a).await? {
        assert_eq!(file.status, "rejected");
        assert_eq!(file.reject_reason.as_deref(), Some(scan_mail::GONE));
    }
    Ok(())
}

#[laravel::test(app = app_with_storage)]
async fn a_message_with_a_virus_stays_while_our_staff_may_let_it_through(
    _app: Application,
) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let office = office().await?;
    let a = office.pair.a.company;
    let maria = office.pair.both.id;
    let word = fixtures::mail_address(a, maria).await?;
    fixtures::mail_sender(a, COPIER, office.jose.id, maria).await?;
    let post = Post::new();
    let file = pdf(700);
    post.sent(email(GOOD, COPIER, &word, &[("One.pdf", &file)]))
        .await?;
    let _quiet = queue::fake();
    post.take().await?;
    let id = uploads(a).await?[0].id;
    for (state, stays) in [
        (
            "status = 'held', held_for = 'password', sha256 = repeat('a', 64)",
            true,
        ),
        (
            "status = 'rejected', held_for = NULL, virus = 'Eicar', reject_reason = 'A virus'",
            true,
        ),
        ("cleared_at = now()", false),
    ] {
        run(&format!("UPDATE uploads SET {state} WHERE id = '{id}'")).await?;
        post.take().await?;
        assert_eq!(!post.there().await?.is_empty(), stays, "{state}");
    }
    Ok(())
}

fn app_of_its_own() -> Application {
    configure_with_storage()
        .with_envs([("SCAN_MAIL_PREFIX", "job-of-a-test/")])
        .create()
}

/// An email that is gone is let go of. One that storage does not give for
/// another reason is still there, and is asked for again.
#[laravel::test(app = app_with_storage)]
async fn only_what_is_not_there_counts_as_gone(_app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let mut post = Post::new();
    let key = post.sent(b"Subject: x\r\n\r\n".to_vec()).await?;
    assert!(post.storage.mail(&key).await?.is_some());
    assert_eq!(post.storage.mail(&format!("{key}x")).await?, None);
    "a-bucket-that-is-not".clone_into(&mut post.storage.mail_bucket);
    assert!(post.storage.mail(&key).await.is_err());
    Ok(())
}

#[laravel::test(app = app_with_storage)]
async fn a_flood_of_mail_is_read_a_part_at_a_time(_app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let office = office().await?;
    let a = office.pair.a.company;
    let word = fixtures::mail_address(a, office.pair.both.id).await?;
    let post = Post::new();
    let file = pdf(700);
    for _ in 0..51 {
        post.sent(email(
            GOOD,
            "new@delacruz.test",
            &word,
            &[("One.pdf", &file)],
        ))
        .await?;
    }
    let _quiet = queue::fake();
    for read in [50, 51] {
        post.take().await?;
        assert_eq!(mails(a).await?.len(), read);
    }
    Ok(())
}

#[laravel::test(app = app_of_its_own)]
async fn the_worker_looks_every_minute_and_goes_on_after_a_fault(
    app: Application,
) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let office = office().await?;
    let a = office.pair.a.company;
    let maria = office.pair.both.id;
    let word = fixtures::mail_address(a, maria).await?;
    let mut post = Post::new();
    "job-of-a-test/".clone_into(&mut post.storage.mail_prefix);
    for key in post.there().await? {
        post.storage.drop_mail(&key).await?;
    }
    let file = pdf(700);
    // A name PostgreSQL cannot keep: the first fails, the second goes on.
    run("ALTER TABLE mail_messages ADD CONSTRAINT refused CHECK (from_email <> 'bad@delacruz.test')").await?;
    for from in ["bad@delacruz.test", "new@delacruz.test"] {
        post.sent(email(GOOD, from, &word, &[("One.pdf", &file)]))
            .await?;
    }
    app.job(TakeMail {}).await.assert_succeeded();
    let there = mails(a).await?;
    assert_eq!(there.len(), 1);
    assert_eq!(there[0].from_email.as_deref(), Some("new@delacruz.test"));
    for key in post.there().await? {
        post.storage.drop_mail(&key).await?;
    }

    // The command sends it off, and tells the admins once a day.
    let emails = mail::fake();
    let jobs = queue::fake();
    app.command("mail:take").await.assert_successful();
    jobs.assert_pushed_times::<TakeMail>(1);
    emails.assert_queued_times::<MailHeld>(1);
    let told = emails.queued::<MailHeld>();
    assert!(told[0].has_to(&office.pair.both.email));
    let html = told[0].html().expect("a page");
    assert!(html.contains("An email to the address"), "{html}");
    assert!(html.contains("/scan-to-email") && !html.contains("new@delacruz.test"));
    fixtures::held_mail(a, "other@delacruz.test").await?;
    app.command("mail:take").await.assert_successful();
    emails.assert_queued_times::<MailHeld>(1);
    run("UPDATE mail_messages SET told_at = now() - interval '25 hours' WHERE told_at IS NOT NULL")
        .await?;
    app.command("mail:take").await.assert_successful();
    emails.assert_queued_times::<MailHeld>(2);
    Ok(())
}

/// A form of the page, sent as `user` in company A.
async fn form(app: &Application, office: &Office, user: &User, body: Value) -> TestResponse {
    send(app, office, user, &format!("{PAGE}/senders"), body).await
}

#[laravel::test]
async fn an_admin_makes_the_address_and_says_who_may_send_to_it(
    app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let maria = &office.pair.both;
    let address = format!("{PAGE}/address");

    // Nothing is there at first, and nobody else has the page.
    let first = page(&app, &office, maria).await;
    assert_eq!(first["address"], Value::Null);
    app.get(PAGE)
        .acting_as(&office.jose)
        .with_session(in_a(&office))
        .await
        .assert_forbidden();
    delete(&app, &office, maria, &address)
        .await
        .assert_not_found();

    // It takes the password again.
    send(&app, &office, maria, &address, json!({}))
        .await
        .assert_invalid(&["reentry"]);
    let mut words = Vec::new();
    for _ in 0..2 {
        let mut session = in_a(&office);
        session["reentry.confirmed_at"] = json!(laravel::now().timestamp().as_second());
        app.post(&address)
            .acting_as(maria)
            .with_session(session)
            .json(json!({}))
            .await
            .assert_redirect_to(PAGE);
        let there = page(&app, &office, maria).await;
        words.push(there["address"].as_str().expect("an address").to_owned());
    }
    for word in &words {
        let own = word
            .strip_suffix(&format!("@{DOMAIN}"))
            .expect("our domain");
        assert_eq!(own.len(), 17);
    }
    assert_ne!(words[0], words[1]);
    let works: Option<i64> = db::query!(
        "SELECT count(*) FROM mail_addresses WHERE company_id = {a} AND ended_at IS NULL"
    )
    .scalar()
    .await?;
    assert_eq!(works, Some(1), "the first one stopped");
    delete(&app, &office, maria, &address)
        .await
        .assert_redirect_to(PAGE);
    assert_eq!(page(&app, &office, maria).await["address"], Value::Null);
    let said = entries(a, "company.mail_address").await?;
    assert_eq!(
        said,
        [
            (
                "company.mail_address_made".to_owned(),
                Some(maria.id),
                json!({ "again": false })
            ),
            (
                "company.mail_address_made".to_owned(),
                Some(maria.id),
                json!({ "again": true })
            ),
            (
                "company.mail_address_ended".to_owned(),
                Some(maria.id),
                json!({})
            ),
        ]
    );

    // Who may send. Someone of company B is nobody here.
    let theirs = User::with_email(office.pair.b.colleague_email)
        .await?
        .expect("a colleague");
    for (typed, wrong) in [
        (json!({}), "email"),
        (
            json!({ "email": "copier", "user": office.jose.id }),
            "email",
        ),
        (
            json!({ "email": format!("x@{DOMAIN}"), "user": office.jose.id }),
            "email",
        ),
        (json!({ "email": COPIER }), "user"),
        (json!({ "email": COPIER, "user": theirs.id }), "user"),
    ] {
        form(&app, &office, maria, typed.clone())
            .await
            .assert_invalid(&[wrong]);
    }
    let typed = json!({ "email": " Copier@DelaCruz.test ", "user": office.jose.id });
    form(&app, &office, maria, typed.clone())
        .await
        .assert_redirect_to(PAGE);
    form(&app, &office, maria, typed)
        .await
        .assert_invalid(&["email"]);
    let there = page(&app, &office, maria).await;
    let senders = there["senders"].as_array().expect("senders");
    assert_eq!(senders.len(), 1);
    // Whoever can have files in their Inbox is there to choose, and no more.
    let ids: Vec<i64> = there["people"]
        .as_array()
        .expect("people")
        .iter()
        .filter_map(|person| person["id"].as_i64())
        .collect();
    assert!(ids.contains(&office.jose.id) && !ids.contains(&theirs.id));
    assert_eq!(
        (
            &senders[0]["email"],
            &senders[0]["to"],
            &senders[0]["works"]
        ),
        (&json!(COPIER), &json!(office.jose.name), &json!(true))
    );
    let sender = senders[0]["id"].as_str().expect("an id");
    delete(&app, &office, maria, &format!("{PAGE}/senders/{sender}"))
        .await
        .assert_redirect_to(PAGE);
    delete(&app, &office, maria, &format!("{PAGE}/senders/{sender}"))
        .await
        .assert_not_found();
    let said = entries(a, "upload.sender_removed").await?;
    assert_eq!(
        said[0].2,
        json!({ "email": COPIER, "person_id": office.jose.id })
    );

    // At most 100.
    run(&format!(
        "INSERT INTO mail_senders (company_id, id, email, user_id, created_by)
         SELECT '{a}', new_ulid(), 'c' || n || '@delacruz.test', {0}, {0} FROM generate_series(1, 99) n",
        maria.id
    ))
    .await?;
    let one =
        |name: &str| json!({ "email": format!("{name}@delacruz.test"), "user": office.jose.id });
    form(&app, &office, maria, one("last"))
        .await
        .assert_redirect_to(PAGE);
    form(&app, &office, maria, one("more"))
        .await
        .assert_invalid(&["email"]);
    let there: Option<i64> = db::query!("SELECT count(*) FROM mail_senders WHERE company_id = {a}")
        .scalar()
        .await?;
    assert_eq!(there, Some(100));
    Ok(())
}

fn app_without_mail() -> Application {
    app::testing::configure()
        .with_envs([("SCAN_MAIL_DOMAIN", "")])
        .create()
}

#[laravel::test(app = app_without_mail)]
async fn without_a_domain_there_is_no_such_page(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let maria = &office.pair.both;
    app.get(PAGE)
        .acting_as(maria)
        .with_session(in_a(&office))
        .await
        .assert_not_found();
    let settings = app
        .get("/company-settings")
        .acting_as(maria)
        .with_session(in_a(&office))
        .await;
    assert_eq!(
        settings.assert_inertia().prop("scan_to_email"),
        Some(&json!(false))
    );
    let jobs = queue::fake();
    app.command("mail:take").await.assert_successful();
    jobs.assert_pushed_times::<TakeMail>(0);
    // Nor does the worker look: it has no key for it here.
    Post::new().take().await?;
    Ok(())
}

#[laravel::test]
async fn what_nobody_decides_goes_and_so_does_who_sent_it(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let jose = office.jose.id;
    let old = fixtures::held_mail(a, "old@delacruz.test").await?;
    let young = fixtures::held_mail(a, "young@delacruz.test").await?;
    let lost = fixtures::held_mail(a, "lost@delacruz.test").await?;
    run(&format!(
        "UPDATE mail_messages SET arrived_at = now() - interval '30 days' WHERE id = '{old}';
         UPDATE mail_messages SET arrived_at = now() - interval '29 days' WHERE id = '{young}';
         UPDATE mail_messages SET state = 'let_in', user_id = {jose}, decided_by = {jose}, decided_at = now() - interval '2 days'
         WHERE id = '{lost}'"
    ))
    .await?;
    assert_eq!(scan_mail::forget(a).await?, 1);
    // Two may be made in one millisecond, so their order says nothing.
    let mut states: Vec<_> = mails(a)
        .await?
        .into_iter()
        .map(|mail| (mail.from_email, mail.state, mail.why))
        .collect();
    states.sort();
    let of = |name: &str, state: &str, why: &str| {
        let from = format!("{name}@delacruz.test");
        (Some(from), state.to_owned(), Some(why.to_owned()))
    };
    assert_eq!(
        states,
        [
            of("lost", "nothing", "gone"),
            of("old", "removed", "sender"),
            of("young", "held", "sender"),
        ]
    );
    assert_eq!(
        entries(a, "upload.mail_removed").await?,
        [(
            "upload.mail_removed".to_owned(),
            None,
            json!({ "mail_id": old })
        )]
    );

    // After 30 more days the address goes too, unless a file of theirs is
    // here or waits.
    let [filed, waits] = ["filed", "waits"].map(|name| (name, str::ulid()));
    for (name, id) in [filed, waits] {
        run(&format!(
            "ALTER TABLE mail_messages DISABLE TRIGGER mail_messages_go_on;
             INSERT INTO mail_messages (company_id, id, storage_key, from_email, proven, files, state, user_id)
             VALUES ('{a}', '{id}', '{name}', '{name}@delacruz.test', true, 1, 'taken', {jose});
             ALTER TABLE mail_messages ENABLE TRIGGER mail_messages_go_on"
        ))
        .await?;
    }
    let key = key_in(a).await?;
    let document = fixtures::document(a, "Scan", jose).await?;
    let version = fixtures::version(a, document, jose).await?;
    run(&format!(
        "UPDATE mail_messages SET arrived_at = now() - interval '60 days' WHERE state <> 'held';
         ALTER TABLE mail_messages DISABLE TRIGGER mail_messages_go_on;
         UPDATE mail_messages SET decided_at = now() - interval '30 days' WHERE decided_at IS NOT NULL;
         ALTER TABLE mail_messages ENABLE TRIGGER mail_messages_go_on;
         ALTER TABLE versions DISABLE TRIGGER USER;
         UPDATE versions SET channel = 'email', sent_from = '{}' WHERE id = '{version}';
         ALTER TABLE versions ENABLE TRIGGER USER;
         INSERT INTO uploads (company_id, id, user_id, filename, mime_type, size_bytes, storage_key, s3_upload_id, status, channel, sent_from)
         VALUES ('{a}', new_ulid(), {jose}, 'a.pdf', 'application/pdf', 1, '{key}', '', 'quarantined', 'email', '{}')",
        filed.1, waits.1
    ))
    .await?;
    let _quiet = queue::fake();
    app.command("uploads:clear").await.assert_successful();
    let mut left: Vec<_> = mails(a)
        .await?
        .into_iter()
        .filter_map(|mail| mail.from_email)
        .collect();
    left.sort();
    assert_eq!(
        left,
        [
            "filed@delacruz.test",
            "waits@delacruz.test",
            "young@delacruz.test"
        ]
    );
    Ok(())
}

#[laravel::test]
async fn the_database_lets_nothing_in_by_another_way(_app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, b) = (office.pair.a.company, office.pair.b.company);
    let (maria, jose) = (office.pair.both.id, office.jose.id);
    fixtures::mail_sender(a, COPIER, jose, maria).await?;
    let held = fixtures::held_mail(a, "new@delacruz.test").await?;
    let key = key_in(a).await?;
    let mail = |company: Ulid, proven: bool, from: &str, state: &str, user: i64| {
        format!(
            "INSERT INTO mail_messages (company_id, id, storage_key, from_email, proven, files, state, user_id)
             VALUES ('{company}', '{0}', 'k-{0}', '{from}', {proven}, 1, '{state}', {user})",
            str::ulid()
        )
    };
    let upload = |mail: Ulid, user: i64, channel: &str| {
        format!(
            "INSERT INTO uploads (company_id, id, user_id, filename, mime_type, size_bytes, storage_key, s3_upload_id, status, channel, sent_from)
             VALUES ('{a}', '{0}', {user}, 'a.pdf', 'application/pdf', 1, '{key}', '', 'quarantined', '{channel}', '{mail}')",
            str::ulid()
        )
    };
    let not_approved = "mail goes to the Inbox when its sender is proven and approved";
    let stays = "what was decided of a message stays so";
    let not_let_in = "nothing comes from a message that is not let in";
    for (sql, refused) in [
        (mail(a, true, COPIER, "taken", jose), None),
        (mail(a, false, COPIER, "taken", jose), Some(not_approved)),
        (mail(a, true, COPIER, "taken", maria), Some(not_approved)),
        (
            mail(a, true, "new@delacruz.test", "taken", jose),
            Some(not_approved),
        ),
        (mail(a, true, COPIER, "let_in", jose), Some(not_approved)),
        // Approved in company A is nothing in company B.
        (
            mail(b, true, COPIER, "taken", jose),
            Some("row-level security"),
        ),
        (upload(held, jose, "email"), Some(not_let_in)),
        (upload(held, jose, "person"), Some("row-level security")),
        (
            format!("UPDATE mail_messages SET state = 'taken' WHERE id = '{held}'"),
            Some(stays),
        ),
        (
            format!("UPDATE mail_messages SET state = 'removed' WHERE id = '{held}'"),
            None,
        ),
        (
            format!("UPDATE mail_messages SET state = 'let_in' WHERE id = '{held}'"),
            Some(stays),
        ),
    ] {
        let done = db::transaction(async |tx| {
            tx.query(db::AssertSqlSafe(format!(
                "SET LOCAL ROLE recordant_worker; SET LOCAL app.company_id = '{a}'; {sql}; RESET ROLE"
            )))
            .unprepared()
            .await?;
            Ok(())
        })
        .await;
        match refused {
            None => assert!(done.is_ok(), "{sql}: {done:?}"),
            Some(why) => {
                let told = format!("{:?}", done.expect_err(&sql));
                assert!(told.contains(why), "{sql}: {told}");
            }
        }
    }
    Ok(())
}
