//! Guest upload links (W12.3, D-254): who makes one, that it works once and
//! for one browser, how much it takes, and that whoever sends through it
//! learns nothing of the company.

mod support;

use app::jobs::ScanUpload;
use app::models::User;
use app::tenancy;
use app::testing::fixtures;
use app::upload_links::{self, FULL, OFF, TOO_MANY};
use laravel::db;
use laravel::queue;
use laravel::str::Ulid;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::folders::{Office, by_itself, in_a, logged, office};
use support::storage::{app_with_storage, pdf, put_part, storage_running};

const LIST: &str = "/upload-links";
const SETTING: &str = "/company-settings/upload-links";

fn typed() -> Value {
    json!({ "for_whom": "Ana Reyes", "needed": "Bank statements for October", "files": 5, "megabytes": 50, "days": 7 })
}

/// Working in company A with the password just typed.
fn confirmed(office: &Office) -> Value {
    let mut session = in_a(office);
    session["reentry.confirmed_at"] = json!(laravel::now().timestamp().as_second());
    session
}

async fn post(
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

/// Make one on the page, and give its path; the page shows it this once.
async fn made(app: &Application, office: &Office, user: &User, typed: Value) -> String {
    let page = app
        .post(LIST)
        .acting_as(user)
        .with_session(in_a(office))
        .follow_redirects()
        .json(typed)
        .await;
    page.assert_ok();
    let link = page.assert_inertia().prop("new_link").cloned();
    let again = app.get(LIST).acting_as(user).with_cookies_from(&page).await;
    assert_eq!(
        again.assert_inertia().prop("new_link"),
        Some(&Value::Null),
        "it is shown twice"
    );
    let link = link.as_ref().and_then(Value::as_str).expect("the link");
    let at = link.find("/send/").expect("its path");
    assert_eq!(link[at..].len(), "/send/".len() + 40);
    link[at..].to_owned()
}

/// The links as `user` sees them in the list.
async fn listed(app: &Application, office: &Office, user: &User) -> Vec<Value> {
    let page = app
        .get(LIST)
        .acting_as(user)
        .with_session(in_a(office))
        .await;
    page.assert_ok();
    let page = page.assert_inertia().prop("page").cloned().expect("a page");
    page["links"].as_array().expect("links").clone()
}

fn prop(page: &TestResponse, name: &str) -> Value {
    page.assert_inertia()
        .prop(name)
        .cloned()
        .unwrap_or(Value::Null)
}

/// What a link says to a browser that never was here.
async fn state(app: &Application, path: &str) -> String {
    let page = app.get(path).await;
    page.assert_header("x-robots-tag", "noindex, nofollow");
    let state = prop(&page, "state").as_str().expect("a state").to_owned();
    assert_eq!(
        page.status().as_u16(),
        if state == "gone" { 404 } else { 200 }
    );
    assert_eq!(prop(&page, "link").is_null(), state != "open");
    state
}

fn file(size: usize) -> Value {
    json!({ "filename": "bank.pdf", "mime_type": "application/pdf", "size": size })
}

/// Begin a file in a browser that never was here.
async fn begin(app: &Application, path: &str, size: usize) -> TestResponse {
    app.post(format!("{path}/files")).json(file(size)).await
}

/// The same in the browser that had `before`.
async fn begin_in(
    app: &Application,
    path: &str,
    before: &TestResponse,
    size: usize,
) -> TestResponse {
    app.post(format!("{path}/files"))
        .with_cookies_from(before)
        .json(file(size))
        .await
}

fn id_of(started: &TestResponse) -> Ulid {
    started.assert_ok();
    let id = started.json()["id"].as_str().expect("an id").to_owned();
    id.parse().expect("an id")
}

/// Send the bytes of the file `begun` began, up to the checks.
async fn send(
    app: &Application,
    path: &str,
    begun: &TestResponse,
    bytes: Vec<u8>,
) -> laravel::Result<Ulid> {
    let id = id_of(begun);
    let upload = format!("{path}/uploads/{id}");
    let signed = app
        .post(format!("{upload}/parts"))
        .with_cookies_from(begun)
        .json(json!({ "parts": [1] }))
        .await;
    let url = signed.json()["parts"][0]["url"]
        .as_str()
        .expect("an address")
        .to_owned();
    put_part(&url, bytes).await?;
    app.get(&upload)
        .with_cookies_from(begun)
        .await
        .assert_ok()
        .assert_json_path("uploaded", json!([1]));
    app.post(format!("{upload}/complete"))
        .with_cookies_from(begun)
        .json(json!({}))
        .await
        .assert_ok()
        .assert_json_path("status", json!("quarantined"));
    Ok(id)
}

async fn check(app: &Application, company: Ulid, upload: Ulid) {
    let job = ScanUpload {
        company_id: company,
        upload_id: upload,
    };
    app.job(job).await.assert_succeeded();
}

/// Change something of a link as a test's superuser.
async fn set(link: Ulid, change: &str) -> laravel::Result<()> {
    run(&format!(
        "UPDATE upload_links SET {change} WHERE id = '{link}'"
    ))
    .await
}

/// The company's entries of `action`: who did it, and the details.
async fn entries(company: Ulid, action: &str) -> laravel::Result<Vec<(Option<i64>, Value)>> {
    db::query!(
        "SELECT l.actor_id, p.payload FROM activity_log l
         JOIN activity_payloads p ON p.company_id = l.company_id AND p.entry_id = l.id
         WHERE l.company_id = {company} AND l.action = {action} ORDER BY l.id"
    )
    .select_as::<(Option<i64>, Value)>()
    .await
}

async fn run(sql: &str) -> laravel::Result<()> {
    db::transaction(async |tx| {
        tx.query(db::AssertSqlSafe(sql.to_owned()))
            .unprepared()
            .await
    })
    .await?;
    Ok(())
}

/// The roadmap's criteria: the link works once and expires, and whoever sends
/// sees nothing from the company.
#[laravel::test(app = app_with_storage)]
async fn what_someone_sends_waits_for_whoever_made_the_link(
    app: Application,
) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let office = office().await?;
    let a = office.pair.a.company;
    let (jose, pia, maria) = (&office.jose, &office.pia, &office.pair.both);
    fixtures::receiving(a, true).await?;
    let queue = queue::fake();
    let path = made(&app, &office, jose, typed()).await;

    // Looking takes nothing, and says what was written for them alone.
    assert_eq!(state(&app, &path).await, "open");
    let page = app.get(&path).await;
    let shown = prop(&page, "link");
    assert_eq!(
        (
            &shown["by"],
            &shown["needed"],
            &shown["left"],
            &shown["megabytes"],
            &shown["sent"]
        ),
        (
            &json!("Jose Reyes"),
            &json!("Bank statements for October"),
            &json!(5),
            &json!(50),
            &json!([])
        )
    );
    assert_eq!(shown["company"], office.pair.a.name);
    assert_eq!(shown.as_object().map(|shown| shown.len()), Some(7));
    let id = a.to_string();
    for word in ["Ana Reyes", "Contracts", id.as_str(), office.pair.b.name] {
        assert!(!page.text().contains(word), "the page says {word}");
    }
    assert!(by_itself(a, "upload.link_used").await?.is_empty());

    // The first file takes it for this browser, and for nobody else. Two
    // that a page begins at once are both from this one.
    let bad = b"MZ\x90\x00\x03 not a document".to_vec();
    let first = begin_in(&app, &path, &page, bad.len()).await;
    let refused = send(&app, &path, &first, bad).await?;
    assert_eq!(state(&app, &path).await, "gone");
    begin(&app, &path, 4096).await.assert_not_found();
    let elsewhere = app.get(format!("{path}/uploads/{refused}")).await;
    elsewhere.assert_not_found();
    let second = begin_in(&app, &path, &page, 4096).await;
    let sent = send(&app, &path, &second, pdf(4096)).await?;
    assert_eq!(by_itself(a, "upload.link_used").await?.len(), 1);
    queue.assert_pushed_times::<ScanUpload>(2);

    // They are told that both arrived, and not what became of them.
    check(&app, a, refused).await;
    check(&app, a, sent).await;
    let page = app.get(&path).with_cookies_from(&first).await;
    page.assert_ok();
    let shown = prop(&page, "link");
    let files = shown["sent"].as_array().expect("the files they sent");
    assert_eq!(files.len(), 2);
    assert!(files.iter().all(|file| file["name"] == "bank.pdf"));
    assert!(
        files.iter().any(|file| file["id"] == json!(sent)),
        "its row on the page makes way for the file it became"
    );
    assert_eq!(shown["left"], 3);
    app.get(format!("{path}/uploads/{refused}"))
        .with_cookies_from(&first)
        .await
        .assert_ok()
        .assert_json_path("status", json!("quarantined"));

    // It waits for Jose, with who sent it. Pia sees nothing of it.
    let inbox = async |user: &User| {
        let page = app
            .get("/inbox")
            .acting_as(user)
            .with_session(in_a(&office))
            .await;
        assert_eq!(prop(&page, "upload_links"), true);
        prop(&page, "items").as_array().expect("items").clone()
    };
    let items = inbox(jose).await;
    let item = items
        .iter()
        .find(|item| item["id"] == json!(sent))
        .expect("the file");
    assert_eq!(item["sent_through"], "Ana Reyes");
    assert!(
        inbox(pia)
            .await
            .iter()
            .all(|item| item["id"] != json!(sent))
    );
    let document: Ulid = item["document_id"].as_str().expect("a Document").parse()?;

    // In the log it is Ana's doing, not Jose's.
    for action in ["document.uploaded", "upload.rejected"] {
        let by = entries(a, action).await?;
        let mut theirs = by.iter().filter(|one| one.1["link_id"].is_string());
        assert_eq!(theirs.next().expect("an entry").0, None);
        assert!(theirs.next().is_none());
    }
    let reads = async |user: &User| {
        let page = app
            .get("/activity")
            .acting_as(user)
            .with_session(in_a(&office))
            .await;
        page.assert_ok();
        page.text()
    };
    let text = reads(maria).await;
    assert!(text.contains("Ana Reyes (outside the company)"), "{text}");

    // Done, the link is used up for this browser too.
    let done = app
        .post(format!("{path}/finish"))
        .with_cookies_from(&first)
        .json(json!({}))
        .await;
    done.assert_redirect_to(path.clone());
    let after = app.get(&path).with_cookies_from(&done).await;
    after.assert_ok();
    assert_eq!(
        (prop(&after, "state"), prop(&after, "link")),
        (json!("done"), Value::Null)
    );
    assert_eq!(state(&app, &path).await, "gone");
    begin_in(&app, &path, &first, 4096).await.assert_not_found();
    let ended = by_itself(a, "upload.link_ended").await?;
    assert_eq!(ended.len(), 1);
    let link = &listed(&app, &office, jose).await[0];
    assert_eq!(
        (&link["state"], &link["files"], &link["needed"]),
        (&json!("ended"), &json!(2), &Value::Null)
    );

    // Filed, its page says who sent it, to those who may add to it.
    let body = json!({ "document_type": fixtures::preset_type(a, "permit_licence").await?, "file_as": "official", "title": "Statement", "folder": office.contracts });
    post(
        &app,
        &office,
        jose,
        &format!("/inbox/{document}/file"),
        body,
    )
    .await
    .assert_redirect();
    let page = app
        .get(format!("/documents/{document}"))
        .acting_as(jose)
        .with_session(in_a(&office))
        .await;
    assert_eq!(
        prop(&page, "versions")["all"][0]["capture"],
        json!({ "channel": "link", "sent_from": "Ana Reyes" })
    );
    assert!(
        prop(&page, "activity")
            .to_string()
            .contains("Ana Reyes (outside the company)")
    );
    fixtures::grant_person(a, office.contracts, office.vera.id, "view").await?;
    let page = app
        .get(format!("/documents/{document}"))
        .acting_as(&office.vera)
        .with_session(in_a(&office))
        .await;
    page.assert_ok();
    assert!(
        !page.text().contains("Ana Reyes"),
        "someone with View reads who sent it"
    );
    Ok(())
}

#[laravel::test(app = app_with_storage)]
async fn a_link_takes_no_more_than_it_says(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let office = office().await?;
    let a = office.pair.a.company;
    fixtures::receiving(a, true).await?;
    let mut small = typed();
    small["files"] = json!(1);
    small["megabytes"] = json!(10);
    let path = made(&app, &office, &office.jose, small).await;

    begin(&app, &path, 10 * 1024 * 1024 + 1)
        .await
        .assert_invalid_messages(&[("size", "This file is too large. A file can be up to 10 MB.")]);
    assert_eq!(state(&app, &path).await, "open", "a refused file took it");
    let first = begin(&app, &path, 10 * 1024 * 1024).await;
    let id = id_of(&first);
    begin_in(&app, &path, &first, 4096)
        .await
        .assert_invalid_messages(&[("size", FULL)]);

    // One they stopped makes room again.
    app.delete(format!("{path}/uploads/{id}"))
        .with_cookies_from(&first)
        .await
        .assert_ok()
        .assert_json_path("status", json!("aborted"));
    let next = begin_in(&app, &path, &first, 4096).await;
    let next = id_of(&next);

    // Another link's file, and one of a colleague, are not there.
    let other = made(&app, &office, &office.jose, typed()).await;
    // Nobody is done with one before they sent something.
    app.post(format!("{other}/finish")).await;
    let theirs = begin(&app, &other, 4096).await;
    let theirs = id_of(&theirs);
    let own: Ulid = office.pair.a.ready_upload;
    for id in [theirs, own] {
        app.get(format!("{path}/uploads/{id}"))
            .with_cookies_from(&first)
            .await
            .assert_not_found();
    }
    app.get(format!("{path}/uploads/{next}"))
        .with_cookies_from(&first)
        .await
        .assert_ok();

    // The database holds it too, whoever adds the row.
    let link: Option<Ulid> = db::query!("SELECT sent_from FROM uploads WHERE id = {next}")
        .scalar()
        .await?;
    let link = link.expect("the link");
    let add = async |size: i64, by: i64| {
        let id = laravel::str::ulid();
        tenancy::within(a, async |tx| {
            db::query!(
                tx,
                "INSERT INTO uploads (company_id, id, user_id, filename, mime_type, size_bytes, storage_key, s3_upload_id, channel, sent_from)
                 SELECT {a}, {id}, {by}, 'a.pdf', 'application/pdf', {size}, storage_folder || '/' || {id}, 'u', 'link', {link}
                 FROM companies WHERE id = {a}"
            )
            .insert()
            .await
        })
        .await
        .map_err(|error| format!("{error:#}"))
    };
    let jose = office.jose.id;
    let refused = add(1, jose).await.expect_err("a second file");
    assert!(
        refused.contains("more than the upload link takes"),
        "{refused}"
    );
    // What came through the other does not count for this one.
    db::query!("UPDATE upload_links SET most_files = 2 WHERE id = {link}")
        .update()
        .await?;
    let refused = add(10 * 1024 * 1024 + 1, jose)
        .await
        .expect_err("too large");
    assert!(
        refused.contains("more than the upload link takes"),
        "{refused}"
    );
    let refused = add(1, office.pia.id).await.expect_err("in Pia's name");
    assert!(refused.contains("a link that does not work"), "{refused}");
    assert!(add(1, jose).await.is_ok());
    let refused = set(link, "taken_at = taken_at - interval '1 day'").await;
    let refused = format!("{:#}", refused.expect_err("taken again"));
    assert!(refused.contains("is taken once"), "{refused}");
    fixtures::receiving(a, false).await?;
    let refused = add(1, jose).await.expect_err("while it is off");
    assert!(refused.contains("a link that does not work"), "{refused}");
    Ok(())
}

/// Two people opened it before anyone sent a file: whoever is first has it.
#[laravel::test(app = app_with_storage)]
async fn of_two_browsers_at_once_one_gets_it(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let office = office().await?;
    fixtures::receiving(office.pair.a.company, true).await?;
    let path = made(&app, &office, &office.jose, typed()).await;
    // Both wait at the link, which somebody holds until they are there.
    let held = db::transaction(async |tx| {
        db::query!(tx, "SELECT 1 FROM upload_links FOR UPDATE")
            .select()
            .await?;
        tokio::time::sleep(std::time::Duration::from_millis(600)).await;
        Ok::<_, laravel::Error>(())
    });
    let (held, one, two) = tokio::join!(held, begin(&app, &path, 4096), begin(&app, &path, 4096));
    held?;
    let mut answers = [one.status().as_u16(), two.status().as_u16()];
    answers.sort_unstable();
    assert_eq!(answers, [200, 404]);
    let sent: Option<i64> = db::query!("SELECT count(*) FROM uploads WHERE channel = 'link'")
        .scalar()
        .await?;
    assert_eq!(sent, Some(1));
    Ok(())
}

#[laravel::test]
async fn only_what_fits_makes_a_link(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, jose, maria) = (office.pair.a.company, &office.jose, &office.pair.both);

    // Off until an admin says so, with the password.
    post(&app, &office, jose, LIST, typed())
        .await
        .assert_forbidden();
    assert!(!OFF.is_empty());
    let page = app
        .get("/inbox")
        .acting_as(jose)
        .with_session(in_a(&office))
        .await;
    assert_eq!(prop(&page, "upload_links"), false);
    let on = json!({ "on": true });
    post(&app, &office, jose, SETTING, on.clone())
        .await
        .assert_forbidden();
    post(&app, &office, maria, SETTING, on.clone())
        .await
        .assert_invalid(&["reentry"]);
    for (on, said) in [
        (true, "can make upload links"),
        (true, "can make"),
        (false, "No upload link"),
        (true, "can make"),
    ] {
        let saved = app
            .post(SETTING)
            .acting_as(maria)
            .with_session(confirmed(&office))
            .follow_redirects()
            .json(json!({ "on": on }))
            .await;
        saved.assert_ok();
        assert!(saved.text().contains(said), "it did not say {said}");
        assert_eq!(prop(&saved, "settings")["upload_links"], on);
    }
    let changes: Vec<Value> = entries(a, "company.upload_links_changed")
        .await?
        .into_iter()
        .map(|one| one.1)
        .collect();
    assert_eq!(
        changes,
        [
            json!({ "on": true }),
            json!({ "on": false }),
            json!({ "on": true })
        ]
    );

    let refused = post(&app, &office, jose, LIST, json!({})).await;
    refused.assert_invalid(&["for_whom", "needed", "files", "megabytes", "days"]);
    for (field, value) in [
        ("for_whom", json!("   ")),
        ("for_whom", json!("x".repeat(101))),
        ("needed", json!("")),
        ("needed", json!("x".repeat(201))),
        ("files", json!(2)),
        ("megabytes", json!(500)),
        ("days", json!(31)),
    ] {
        let mut wrong = typed();
        wrong[field] = value;
        let refused = post(&app, &office, jose, LIST, wrong).await;
        refused.assert_invalid(&[field]);
        // What is too long is not called missing as well.
        let said = refused.json()["errors"][field].clone();
        assert_eq!(said.as_array().map(Vec::len), Some(1), "{said}");
    }
    assert!(listed(&app, &office, jose).await.is_empty());

    let mut long = typed();
    long["for_whom"] = json!("  Ana \n Reyes ");
    let path = made(&app, &office, jose, long).await;
    let entries = logged(a, "upload.link_made").await?;
    let [(link, by, payload)] = &entries[..] else {
        panic!("one entry")
    };
    assert_eq!(*by, jose.id);
    assert_eq!(
        *payload,
        json!({ "link_id": link, "needed": "Bank statements for October", "days": 7, "files": 5, "megabytes": 50 })
    );
    let kept = db::query!(
        "SELECT for_whom, token_hash, most_bytes, (expires_at - created_at) = interval '7 days' AS seven FROM upload_links"
    )
    .select_as::<(String, String, i64, bool)>()
    .await?;
    let [(for_whom, hash, bytes, seven)] = &kept[..] else {
        panic!("one link")
    };
    assert_eq!(
        (for_whom.as_str(), *bytes, *seven),
        ("Ana Reyes", 50 * 1024 * 1024, true)
    );
    assert_eq!(hash.len(), 64);
    assert!(!path.contains(hash.as_str()));

    // Twenty that work are enough; one that ended makes room.
    let mut last = *link;
    for _ in 1..20 {
        last = fixtures::upload_link(a, "Ben", jose.id).await?;
    }
    let refused = post(&app, &office, jose, LIST, typed()).await;
    refused.assert_invalid_messages(&[("for_whom", TOO_MANY)]);
    made(&app, &office, maria, typed()).await;
    set(last, "ended_at = now(), needed = NULL").await?;
    made(&app, &office, jose, typed()).await;
    Ok(())
}

#[laravel::test]
async fn a_link_that_may_not_work_opens_nothing(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, b, jose) = (office.pair.a.company, office.pair.b.company, office.jose.id);
    fixtures::receiving(a, true).await?;
    let link = fixtures::upload_link(a, "Ana Reyes", jose).await?;
    let path = format!("/send/{link}{link}");
    let opens = async || state(&app, &path).await == "open";
    assert!(opens().await);
    assert_eq!(state(&app, "/send/nothing").await, "gone");

    let of_company = |change: &str| format!("UPDATE companies SET {change} WHERE id = '{a}'");
    let of_jose = |change: &str| {
        format!("UPDATE memberships SET {change} WHERE company_id = '{a}' AND user_id = {jose}")
    };
    let nothing = fixtures::role(a, "Nothing", &[]).await?;
    let works = fixtures::role(a, "Works", &["use"]).await?;
    // Each stops it, and it works again when that is over.
    for (stop, go_on, state) in [
        (
            of_company("upload_links = false"),
            of_company("upload_links = true"),
            Some("stopped"),
        ),
        (
            of_company("status = 'suspended', suspended_at = now()"),
            of_company("status = 'active', suspended_at = NULL"),
            None,
        ),
        (
            of_company("leaving_at = now()"),
            of_company("leaving_at = NULL"),
            None,
        ),
        (
            of_jose(&format!(
                "deactivated_at = now(), deactivated_by = {}",
                office.pair.both.id
            )),
            of_jose("deactivated_at = NULL, deactivated_by = NULL"),
            None,
        ),
        (
            of_jose(&format!("role_id = '{nothing}'")),
            of_jose(&format!("role_id = '{works}'")),
            None,
        ),
        (
            format!(
                "UPDATE upload_links SET expires_at = now() - interval '1 minute' WHERE id = '{link}'"
            ),
            format!(
                "UPDATE upload_links SET expires_at = now() + interval '1 day' WHERE id = '{link}'"
            ),
            Some("expired"),
        ),
    ] {
        run(&stop).await?;
        assert!(!opens().await, "it opens after {stop}");
        begin(&app, &path, 4096).await.assert_not_found();
        if let Some(state) = state {
            assert_eq!(listed(&app, &office, &office.jose).await[0]["state"], state);
        }
        run(&go_on).await?;
        assert!(opens().await, "it stays closed after {stop}");
    }
    // The other company's setting is its own.
    fixtures::receiving(b, false).await?;
    assert!(opens().await);

    // A day after it was taken it is over, for whoever took it too.
    let browser = "x".repeat(40);
    set(
        link,
        &format!(
            "taken_at = now() - interval '23 hours', taken_by = encode(sha256('{browser}'), 'hex')"
        ),
    )
    .await?;
    let theirs = async |browser: &str| {
        let page = app
            .get(&path)
            .with_session(json!({ "upload_links.browser": browser }))
            .await;
        page.status().as_u16()
    };
    assert_eq!(
        (theirs(&browser).await, theirs("another").await),
        (200, 404)
    );
    run("ALTER TABLE upload_links DISABLE TRIGGER upload_links_go_on").await?;
    set(link, "taken_at = now() - interval '24 hours'").await?;
    assert_eq!(theirs(&browser).await, 404);
    assert_eq!(
        listed(&app, &office, &office.jose).await[0]["state"],
        "ended"
    );
    Ok(())
}

#[laravel::test]
async fn one_is_ended_by_whoever_made_it_or_an_admin(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, jose, pia, maria) = (
        office.pair.a.company,
        &office.jose,
        &office.pia,
        &office.pair.both,
    );
    fixtures::receiving(a, true).await?;
    let first = fixtures::upload_link(a, "Ana Reyes", jose.id).await?;
    let second = fixtures::upload_link(a, "Ben Go", jose.id).await?;
    let names = async |user: &User| -> Vec<Value> {
        let mut names: Vec<_> = listed(&app, &office, user)
            .await
            .iter()
            .map(|link| link["for_whom"].clone())
            .collect();
        names.sort_by_key(ToString::to_string);
        names
    };
    let both = [json!("Ana Reyes"), json!("Ben Go")];
    assert_eq!(names(jose).await, both);
    assert_eq!(names(maria).await, both);
    assert!(names(pia).await.is_empty());

    let end = async |user: &User, link: Ulid| {
        app.delete(format!("{LIST}/{link}"))
            .acting_as(user)
            .with_session(in_a(&office))
            .await
    };
    end(pia, first).await.assert_not_found();
    end(jose, first).await.assert_redirect_to(LIST);
    end(jose, first).await.assert_not_found();
    end(maria, second).await.assert_redirect_to(LIST);
    for link in [first, second] {
        assert_eq!(state(&app, &format!("/send/{link}{link}")).await, "gone");
    }
    let by: Vec<_> = logged(a, "upload.link_ended")
        .await?
        .into_iter()
        .map(|one| (one.0, one.1))
        .collect();
    assert_eq!(by, [(first, jose.id), (second, maria.id)]);
    let ended = db::query!("SELECT ended_by, needed IS NULL AS gone FROM upload_links ORDER BY id")
        .select_as::<(i64, bool)>()
        .await?;
    assert_eq!(ended, [(jose.id, true), (maria.id, true)]);

    // What ended stays so, in the database too.
    let back = set(first, "ended_at = NULL, needed = 'x'").await;
    let back = format!("{:#}", back.expect_err("back again"));
    assert!(back.contains("that ended stays so"), "{back}");
    Ok(())
}

/// Those that work are first however old they are, and never cut off by the
/// hundreds that ended since (Q5).
#[laravel::test]
async fn the_ones_that_work_are_first_in_the_list(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, jose) = (office.pair.a.company, &office.jose);
    fixtures::receiving(a, true).await?;
    let link = async |name: &str, more: &str| {
        run(&format!(
            "INSERT INTO upload_links (company_id, id, user_id, for_whom, needed, token_hash, most_files, most_bytes, created_at, expires_at, taken_at, taken_by, ended_at)
             SELECT '{a}', new_ulid(), {}, '{name}', needed, md5(random()::text) || md5(random()::text), 5, 1048576, now() - made, now() + lasts, taken_at,
                    CASE WHEN taken_at IS NOT NULL THEN repeat('a', 64) END, ended_at
             FROM {more}",
            jose.id
        ))
        .await
    };
    // What is asked for, how long ago, until when, when taken and when ended.
    let one = "AS v (needed, made, lasts, taken_at, ended_at)";
    link("Works, old", &format!("(VALUES ('A', interval '9 days', interval '2 days', NULL::timestamptz, NULL::timestamptz)) {one}")).await?;
    link("Works, new", &format!("(VALUES ('A', interval '5 days', interval '2 days', NULL::timestamptz, NULL::timestamptz)) {one}")).await?;
    link("Ran out", &format!("(VALUES ('A', interval '4 days', interval '-1 day', NULL::timestamptz, NULL::timestamptz)) {one}")).await?;
    link("Taken long ago", &format!("(VALUES ('A', interval '3 days', interval '2 days', now() - interval '2 days', NULL::timestamptz)) {one}")).await?;
    link(
        "Ended",
        &format!(
            "(VALUES (NULL, interval '2 days', interval '2 days', NULL::timestamptz, now())) {one}"
        ),
    )
    .await?;
    let shown = async || -> Vec<(String, String)> {
        let links = listed(&app, &office, jose).await;
        let text = |link: &Value, name: &str| link[name].as_str().unwrap_or_default().to_owned();
        (links.iter())
            .map(|link| (text(link, "for_whom"), text(link, "state")))
            .collect()
    };
    let all = [
        ("Works, new", "works"),
        ("Works, old", "works"),
        ("Ended", "ended"),
        ("Taken long ago", "ended"),
        ("Ran out", "expired"),
    ]
    .map(|(name, state)| (name.to_owned(), state.to_owned()));
    assert_eq!(shown().await, all);
    link("Ended", "(SELECT NULL AS needed, interval '1 day' AS made, interval '2 days' AS lasts, NULL::timestamptz AS taken_at, now() AS ended_at FROM generate_series(1, 250)) v").await?;
    let shown = shown().await;
    assert_eq!(shown.len(), 200);
    assert_eq!(shown[..2], all[..2]);
    Ok(())
}

/// The name says who sent what is there, and goes when nothing is.
#[laravel::test]
async fn a_name_goes_when_nothing_they_sent_is_left(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, jose) = (office.pair.a.company, office.jose.id);
    fixtures::receiving(a, true).await?;
    let made = async |name: &str| fixtures::upload_link(a, name, jose).await;
    let (sent, checking) = (made("Sent").await?, made("Checking").await?);
    let (nothing, recent) = (made("Nothing").await?, made("Recent").await?);
    let (over, open) = (made("Over").await?, made("Open").await?);
    let filed = support::trash::filed(a, office.contracts, "Statement", jose).await?;
    run("ALTER TABLE versions DISABLE TRIGGER USER").await?;
    db::query!(
        "UPDATE versions SET channel = 'link', sent_from = {sent} WHERE document_id = {filed}"
    )
    .update()
    .await?;
    run("ALTER TABLE versions ENABLE TRIGGER USER").await?;
    let id = laravel::str::ulid();
    db::query!(
        "INSERT INTO uploads (company_id, id, user_id, filename, mime_type, size_bytes, storage_key, s3_upload_id, status, held_for, sha256, channel, sent_from)
         SELECT {a}, {id}, {jose}, 'a.pdf', 'application/pdf', 1, storage_folder || '/' || {id}, '', 'held', 'password', repeat('a', 64), 'link', {checking}
         FROM companies WHERE id = {a}"
    )
    .insert()
    .await?;
    for link in [sent, checking, nothing] {
        set(link, "ended_at = now() - interval '30 days', needed = NULL").await?;
    }
    set(
        recent,
        "ended_at = now() - interval '29 days', needed = NULL",
    )
    .await?;
    set(over, "expires_at = now() - interval '1 minute'").await?;
    app.command("uploads:clear").await.assert_successful();
    let left = db::query!(
        "SELECT for_whom, ended_at IS NULL AS open FROM upload_links WHERE for_whom IS NOT NULL ORDER BY id"
    )
    .select_as::<(String, bool)>()
    .await?;
    let left: Vec<_> = left
        .iter()
        .map(|(name, open)| (name.as_str(), *open))
        .collect();
    assert_eq!(
        left,
        [
            ("Sent", false),
            ("Checking", false),
            ("Recent", false),
            ("Over", false),
            ("Open", true)
        ]
    );
    assert_ne!(open, nothing);
    Ok(())
}

#[laravel::test]
async fn a_restore_ends_those_made_before_it(_app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, b, jose) = (office.pair.a.company, office.pair.b.company, office.jose.id);
    fixtures::receiving(a, true).await?;
    let before = fixtures::upload_link(a, "Ana Reyes", jose).await?;
    let after = fixtures::upload_link(a, "Ben Go", jose).await?;
    let theirs = fixtures::upload_link(b, "Ana Reyes", office.pair.both.id).await?;
    set(after, "created_at = now() + interval '1 hour'").await?;
    let backup = laravel::now().timestamp();
    assert_eq!(upload_links::end_all(a, backup).await?, 1);
    assert_eq!(upload_links::end_all(a, backup).await?, 0);
    let ended = async |link: Ulid| {
        db::query!("SELECT ended_at IS NOT NULL FROM upload_links WHERE id = {link}")
            .scalar::<bool>()
            .await
    };
    assert_eq!(
        (
            ended(before).await?,
            ended(after).await?,
            ended(theirs).await?
        ),
        (Some(true), Some(false), Some(false))
    );
    let told = entries(a, "company.upload_links_ended").await?;
    assert_eq!(told.len(), 1);
    assert_eq!(told[0], (None, json!({ "links": 1 })));
    Ok(())
}
