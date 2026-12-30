//! Items of the Inbox (W3.7, D-247): the number in the menu, taking out one
//! nobody needs and putting it back, what is deleted for good after 30 days,
//! and how each file arrived. Filing is in tests/inbox.rs.

mod support;

use app::activity;
use app::ledger::Item;
use app::models::User;
use app::testing::fixtures;
use app::trash::{self, Again, Category};
use app::{abilities, captures, leaving, versions};
use laravel::db;
use laravel::queue;
use laravel::str::Ulid;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::Value;
use support::folders::{Office, by_itself, in_a, logged, office};
use support::storage::{app_with_storage, pdf, put_part, storage_running};

const CHROME_ON_WINDOWS: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Safari/537.36";

/// Someone in company A's Inbox.
async fn inbox(app: &Application, office: &Office, user: &User) -> Value {
    let page = app
        .get("/inbox")
        .acting_as(user)
        .with_session(in_a(office))
        .await;
    page.assert_ok();
    let page = page.assert_inertia();
    let prop = |name: &str| page.prop(name).cloned().unwrap_or(Value::Null);
    let ids = |name: &str, key: &str| {
        let mut ids: Vec<_> = prop(name)
            .as_array()
            .expect("a list")
            .iter()
            .map(|one| one[key].clone())
            .collect();
        ids.sort_by_key(ToString::to_string);
        ids
    };
    json!({
        "items": ids("items", "document_id"),
        "ready": prop("ready"),
        "aside": ids("aside", "id"),
        "menu": prop("auth.company.to_file"),
    })
}

async fn asked(
    app: &Application,
    office: &Office,
    user: &User,
    item: Ulid,
    what: &str,
) -> TestResponse {
    app.post(format!("/inbox/{item}/{what}"))
        .acting_as(user)
        .with_session(in_a(office))
        .await
}

/// A ready item that `user` sent to company A's Inbox.
async fn sent(office: &Office, user: &User, name: &str) -> laravel::Result<Ulid> {
    let company = office.pair.a.company;
    let document = fixtures::document(company, name, user.id).await?;
    fixtures::version(company, document, user.id).await?;
    fixtures::upload(company, user.id, name, "clean", Some(document)).await?;
    Ok(document)
}

/// As if it had been taken out of the Inbox `ago`.
async fn aside_for(document: Ulid, by: &User, ago: &'static str) -> laravel::Result<()> {
    db::query!(
        "UPDATE documents SET put_aside_at = now() - {ago}::interval, put_aside_by = {by.id}, put_aside_for = 'not_needed'
         WHERE id = {document}"
    )
    .update()
    .await?;
    Ok(())
}

async fn is_there(document: Ulid) -> laravel::Result<bool> {
    let there: Option<bool> =
        db::query!("SELECT EXISTS (SELECT FROM documents WHERE id = {document})")
            .scalar()
            .await?;
    Ok(there == Some(true))
}

/// D-111, D-092: the number beside Inbox is of what waits for that person,
/// which for a reviewer is everyone's; to a colleague, not even that there is
/// something.
#[laravel::test]
async fn the_menu_counts_what_waits_for_the_person(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (pia, maria) = (&office.pia, &office.pair.both);
    let ramon = &fixtures::user("Ramon Yap", "ramon@delacruz.test").await?;
    fixtures::member(office.pair.a.company, ramon.id, "Staff").await?;
    // What the look-alike company comes with is Maria's.
    let hers = inbox(&app, &office, maria).await["menu"]
        .as_i64()
        .expect("a number");
    assert_eq!(inbox(&app, &office, pia).await["menu"], 0);
    let one = sent(&office, ramon, "One.pdf").await?;
    let two = sent(&office, ramon, "Two.pdf").await?;
    // Being checked: nothing to file yet.
    fixtures::upload(
        office.pair.a.company,
        ramon.id,
        "Three.pdf",
        "quarantined",
        None,
    )
    .await?;
    // The other company's are not hers here.
    let theirs = fixtures::document(office.pair.b.company, "Four.pdf", maria.id).await?;
    fixtures::version(office.pair.b.company, theirs, maria.id).await?;

    assert_eq!(inbox(&app, &office, ramon).await["menu"], 2);
    assert_eq!(inbox(&app, &office, ramon).await["ready"], 2);
    assert_eq!(inbox(&app, &office, maria).await["menu"], hers + 2);
    let nothing = json!({ "items": [], "ready": 0, "aside": [], "menu": 0 });
    assert_eq!(inbox(&app, &office, pia).await, nothing);

    asked(&app, &office, ramon, one, "take-out")
        .await
        .assert_redirect();
    assert_eq!(inbox(&app, &office, ramon).await["menu"], 1);
    assert_eq!(inbox(&app, &office, maria).await["menu"], hers + 1);
    fixtures::file(office.pair.a.company, two, office.general).await?;
    assert_eq!(inbox(&app, &office, ramon).await["menu"], 0);

    // It stops at 100: a page is not kept waiting for a number nobody reads.
    let company = office.pair.a.company;
    db::query!(
        "INSERT INTO documents (company_id, id, title, created_by)
         SELECT {company}, '01K' || lpad(n::text, 23, '0'), 'Many', {pia.id} FROM generate_series(1, 120) n"
    )
    .insert()
    .await?;
    assert_eq!(inbox(&app, &office, pia).await["menu"], 100);
    Ok(())
}

/// Whoever sees an item takes it out, and back, each with its entry. To
/// anyone else it does not exist, before or after.
#[laravel::test]
async fn what_nobody_needs_is_taken_out_and_put_back(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let (pia, maria) = (&office.pia, &office.pair.both);
    let ramon = &fixtures::user("Ramon Yap", "ramon@delacruz.test").await?;
    fixtures::member(a, ramon.id, "Staff").await?;
    let blurred = sent(&office, ramon, "Blurred.pdf").await?;
    let good = sent(&office, ramon, "Good.pdf").await?;
    let theirs = office.pair.b.documents[0];

    // Not a colleague's, not another company's, and nothing filed.
    for (user, item) in [(pia, blurred), (ramon, theirs), (maria, theirs)] {
        for what in ["take-out", "put-back"] {
            asked(&app, &office, user, item, what)
                .await
                .assert_not_found();
        }
    }
    let filed = support::trash::lease(&office).0;
    asked(&app, &office, maria, filed, "take-out")
        .await
        .assert_not_found();
    // It is there already.
    asked(&app, &office, ramon, blurred, "put-back")
        .await
        .assert_not_found();

    // The next one is chosen (D-112).
    let next: Option<Ulid> = db::query!("SELECT id FROM uploads WHERE document_id = {good}")
        .scalar()
        .await?;
    asked(&app, &office, ramon, blurred, "take-out")
        .await
        .assert_redirect_to(format!("/inbox?item={}", next.expect("the next")));
    let now = inbox(&app, &office, ramon).await;
    assert_eq!(now["items"], json!([good]));
    assert_eq!(now["aside"], json!([blurred]));
    assert_eq!(inbox(&app, &office, pia).await["aside"], json!([]));
    let page = app
        .get("/inbox")
        .acting_as(maria)
        .with_session(in_a(&office))
        .await;
    let day: Option<String> = db::query!(
        "SELECT to_char((now() + interval '30 days') AT TIME ZONE 'Asia/Manila', 'YYYY-MM-DD')"
    )
    .scalar()
    .await?;
    page.assert_inertia().equals(
        "aside",
        json!([{ "id": blurred, "filename": "Blurred.pdf", "why": "not_needed", "by": ramon.name, "until": day }]),
    );
    // Nobody files it, or takes it out, a second time.
    asked(&app, &office, ramon, blurred, "take-out")
        .await
        .assert_not_found();
    asked(&app, &office, pia, blurred, "put-back")
        .await
        .assert_not_found();

    // Maria reviews the Inbox.
    asked(&app, &office, maria, blurred, "put-back")
        .await
        .assert_redirect_to("/inbox");
    let now = inbox(&app, &office, ramon).await;
    let mut both = vec![json!(blurred), json!(good)];
    both.sort_by_key(ToString::to_string);
    assert_eq!(now["items"], json!(both));
    assert_eq!(now["aside"], json!([]));

    assert_eq!(
        logged(a, "document.put_aside").await?,
        [(blurred, ramon.id, json!({ "why": "not_needed" }))]
    );
    assert_eq!(
        logged(a, "document.put_back").await?,
        [(blurred, maria.id, json!({}))]
    );
    // One taken out as the same file is there already goes back too (D-194).
    db::query!(
        "UPDATE documents SET put_aside_at = now(), put_aside_by = {ramon.id}, put_aside_for = 'same_file' WHERE id = {good}"
    )
    .update()
    .await?;
    asked(&app, &office, ramon, good, "put-back")
        .await
        .assert_redirect_to("/inbox");
    assert_eq!(inbox(&app, &office, ramon).await["ready"], 2);
    Ok(())
}

/// A file that was not accepted stays in the list until whoever sent it has
/// seen why and puts it away; nobody else can, a reviewer neither.
#[laravel::test]
async fn a_file_that_was_not_accepted_is_put_away_by_its_sender(
    app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let (a, pia, maria) = (office.pair.a.company, &office.pia, &office.pair.both);
    let refused = fixtures::upload(a, pia.id, "Refused.exe", "rejected", None).await?;
    let waits = fixtures::upload(a, pia.id, "Waits.pdf", "quarantined", None).await?;
    let listed = async |user: &User| {
        let page = app
            .get("/inbox")
            .acting_as(user)
            .with_session(in_a(&office))
            .await;
        let items = page.assert_inertia().prop("items").cloned();
        let items = items.expect("a list").as_array().expect("a list").clone();
        let mut items: Vec<_> = items
            .iter()
            .map(|item| (item["filename"].clone(), item["can_put_away"].clone()))
            // The look-alike company comes with some of its own.
            .filter(|(name, _)| name != "permit-2026.pdf")
            .collect();
        items.sort_by_key(|(name, _)| name.to_string());
        items
    };
    let put_away = async |user: &User, upload: Ulid| {
        app.post(format!("/uploads/{upload}/put-away"))
            .acting_as(user)
            .with_session(in_a(&office))
            .await
    };
    let (name, other) = (json!("Refused.exe"), json!("Waits.pdf"));
    let both = |may: bool| vec![(name.clone(), json!(may)), (other.clone(), json!(false))];
    assert_eq!(listed(pia).await, both(true));
    // Maria reviews the Inbox and sees it, and leaves it to Pia.
    assert_eq!(listed(maria).await, both(false));
    put_away(maria, refused).await.assert_not_found();
    put_away(pia, waits).await.assert_not_found();
    assert_eq!(listed(pia).await, both(true));

    put_away(pia, refused).await.assert_redirect();
    let left = vec![(other.clone(), json!(false))];
    assert_eq!(listed(pia).await, left);
    assert_eq!(listed(maria).await, left);
    put_away(pia, refused).await.assert_not_found();

    // One sent as a new Version of a Document is listed by another rule.
    let document = sent(&office, pia, "Filed.pdf").await?;
    let version = fixtures::upload(a, pia.id, "Second.exe", "rejected", None).await?;
    db::query!("UPDATE uploads SET for_document_id = {document} WHERE id = {version}")
        .update()
        .await?;
    assert!(
        listed(pia)
            .await
            .contains(&(json!("Second.exe"), json!(true)))
    );
    put_away(pia, version).await.assert_redirect();
    assert!(
        !listed(pia)
            .await
            .contains(&(json!("Second.exe"), json!(true)))
    );
    Ok(())
}

/// On a phone an item is a page of its own, so the page says whether one was
/// asked for or is only the first.
#[laravel::test]
async fn an_item_that_was_asked_for_is_told_apart(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let document = sent(&office, &office.pia, "One.pdf").await?;
    let item: Option<Ulid> = db::query!("SELECT id FROM uploads WHERE document_id = {document}")
        .scalar()
        .await?;
    let item = item.expect("the item");
    for (address, chosen) in [
        ("/inbox".to_owned(), false),
        (format!("/inbox?item={item}"), true),
        // One that is not theirs is as none.
        (format!("/inbox?item={document}"), false),
    ] {
        app.get(&address)
            .acting_as(&office.pia)
            .with_session(in_a(&office))
            .await
            .assert_inertia()
            .equals("chosen", chosen)
            .equals("selected", item.to_string());
    }
    Ok(())
}

/// Out of the Inbox for 30 days, it is deleted for good with its file, and
/// the log says so to whoever could see it there. Not a moment sooner, and
/// not what is on hold or of a company that is leaving.
#[laravel::test(app = app_with_storage)]
async fn it_goes_for_good_after_30_days(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let office = office().await?;
    let a = office.pair.a.company;
    let (jose, maria) = (&office.jose, &office.pair.both);
    // The one on hold comes first: it keeps nothing else from going.
    let on_hold = sent(&office, jose, "On hold.pdf").await?;
    let gone = sent(&office, jose, "Blurred.pdf").await?;
    let kept = [
        sent(&office, jose, "A day less.pdf").await?,
        sent(&office, jose, "Still there.pdf").await?,
        on_hold,
    ];
    let of_b = fixtures::document(office.pair.b.company, "Blurred.pdf", maria.id).await?;
    fixtures::version(office.pair.b.company, of_b, maria.id).await?;
    aside_for(gone, jose, "30 days 1 minute").await?;
    aside_for(kept[0], jose, "29 days 23 hours").await?;
    aside_for(on_hold, jose, "40 days").await?;
    aside_for(of_b, maria, "40 days").await?;
    let hold = laravel::str::ulid();
    db::query!("INSERT INTO holds (company_id, id, name, reason, placed_by) VALUES ({a}, {hold}, 'Cruz case', 'They sued us', {maria.id})")
        .insert()
        .await?;
    db::query!("INSERT INTO held_documents (company_id, hold_id, document_id) VALUES ({a}, {hold}, {on_hold})")
        .insert()
        .await?;
    assert!(leaving::set(office.pair.b.company, true).await?);

    let clear = async || {
        app.command("uploads:clear").await.assert_successful();
    };
    clear().await;
    clear().await;
    assert!(!is_there(gone).await?);
    for document in kept.into_iter().chain([of_b]) {
        assert!(is_there(document).await?, "{document}");
    }
    // For a restore from backup (W7.4).
    let noted: Option<Value> = db::query!(
        "SELECT json_agg(json_build_array(item_id, category)) FROM deletions_due WHERE company_id = {a}"
    )
    .scalar()
    .await?;
    assert_eq!(noted, Some(json!([[gone, "clean_up"]])));

    let entries = by_itself(a, "document.inbox_deleted").await?;
    assert_eq!(entries.len(), 1);
    let (document, says) = &entries[0];
    assert_eq!((*document, &says["title"]), (gone, &json!("Blurred.pdf")));
    assert_eq!(says["sent_by"], jose.id);
    assert_eq!(says["versions"].as_array().expect("its files").len(), 1);
    // Whoever could see it in the Inbox reads what became of it.
    for (user, sees) in [(jose, true), (maria, true), (&office.pia, false)] {
        let (user, name) = (user.id, &user.name);
        let held = abilities::of(a, user).await?;
        let read = activity::entries(a, user, held, 100).await?;
        let told = read.iter().any(|entry| {
            entry.action == "document.inbox_deleted"
                && entry
                    .payload
                    .as_ref()
                    .is_some_and(|says| says["title"] == "Blurred.pdf")
        });
        assert_eq!(told, sees, "{name}");
    }
    // Nothing of it is left to put back.
    asked(&app, &office, jose, gone, "put-back")
        .await
        .assert_not_found();
    Ok(())
}

/// A restore from backup does not bring it back, whether it was out of the
/// Inbox at the backup or not.
#[laravel::test]
async fn a_restore_does_not_bring_it_back(_app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let office = office().await?;
    let a = office.pair.a.company;
    let waiting = sent(&office, &office.jose, "Waiting.pdf").await?;
    let aside = sent(&office, &office.jose, "Aside.pdf").await?;
    aside_for(aside, &office.jose, "2 days").await?;
    for document in [waiting, aside] {
        let again = trash::delete_again(a, Item::Document(document), Category::CleanUp).await?;
        assert_eq!(again, Again::Deleted);
        assert!(!is_there(document).await?);
    }
    Ok(())
}

/// Sends a file from this browser and has it checked, which tests do at once;
/// gives the Document it became.
async fn arrived(app: &Application, office: &Office, uri: &str) -> laravel::Result<Ulid> {
    let bytes = pdf(900);
    let begun = app
        .post(uri)
        .acting_as(&office.jose)
        .with_session(in_a(office))
        .header("user-agent", CHROME_ON_WINDOWS)
        .json(json!({ "filename": "Permit.pdf", "mime_type": "application/pdf", "size": bytes.len() }))
        .await;
    begun.assert_ok();
    let id = begun.json()["id"].as_str().expect("an id").to_owned();
    let post = async |what: &str, body: Value| {
        app.post(format!("/uploads/{id}/{what}"))
            .acting_as(&office.jose)
            .with_session(in_a(office))
            // Another browser finishes it: the one that began it counts.
            .header("user-agent", "curl/8.0")
            .json(body)
            .await
    };
    let parts = post("parts", json!({ "parts": [1] })).await;
    let url = parts.json()["parts"][0]["url"].clone();
    put_part(url.as_str().expect("an address"), bytes).await?;
    post("complete", json!({})).await.assert_ok();
    let document: Option<Ulid> =
        db::query!("SELECT coalesce(document_id, for_document_id) FROM uploads WHERE id = {id}")
            .scalar()
            .await?;
    Ok(document.expect("a Document"))
}

/// The capture record: how a file arrived stays with its Version. Whoever can
/// add to the Document reads it there; someone with View is not told.
#[laravel::test(app = app_with_storage)]
async fn how_a_file_arrived_stays_with_it(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let office = office().await?;
    let a = office.pair.a.company;
    let document = arrived(&app, &office, "/uploads").await?;
    fixtures::file(a, document, office.contracts).await?;
    // A Version sent to it later has its own.
    let same = arrived(&app, &office, &format!("/documents/{document}/versions")).await?;
    assert_eq!(same, document);
    let version: Option<Ulid> =
        db::query!("SELECT id FROM versions WHERE document_id = {document} AND number = 1")
            .scalar()
            .await?;
    let version = version.expect("Version 1");
    versions::mark_official(a, office.pair.both.id, version, None).await?;

    let page = async |user: &User| {
        app.get(format!("/documents/{document}"))
            .acting_as(user)
            .with_session(in_a(&office))
            .await
    };
    let kept = json!({ "channel": "person", "sent_from": "Chrome on Windows" });
    let seen = page(&office.jose).await;
    seen.assert_inertia()
        .equals("versions.all.0.capture", &kept)
        .equals("versions.all.1.capture", &kept);
    fixtures::grant_person(a, office.contracts, office.vera.id, "view").await?;
    let viewed = page(&office.vera).await;
    viewed.assert_ok();
    assert!(!viewed.text().contains("Chrome on Windows"));
    // Nothing changes it later.
    let changed = db::query!("UPDATE versions SET sent_from = 'x' WHERE id = {version}")
        .update()
        .await;
    let error = changed.expect_err("a Version never changes").to_string();
    assert!(error.contains("write-once"), "{error}");
    Ok(())
}

/// It is said in words where no screen says it (the evidence pack).
#[test]
fn how_it_arrived_is_said_in_words() {
    let said = |channel: &str, from: &str| {
        captures::Capture::from_stored(Some(channel.to_owned()), Some(from.to_owned()))
            .map(|capture| capture.said())
    };
    for (channel, from, words) in [
        ("person", "Chrome on Windows", "sent from Chrome on Windows"),
        (
            "template",
            "Edge on Windows",
            "made from a template, in Edge on Windows",
        ),
        (
            "import",
            "Safari on macOS",
            "sent in an import, from Safari on macOS",
        ),
        (
            "connection",
            "Accounting",
            "sent by the connection “Accounting”",
        ),
        (
            "portal",
            "Ana Reyes",
            "sent in the client portal by Ana Reyes, who is outside the company",
        ),
        (
            "link",
            "Ana Reyes",
            "sent through an upload link for Ana Reyes, who is outside the company",
        ),
        (
            "email",
            "copier@delacruz.test",
            "sent by email from copier@delacruz.test",
        ),
    ] {
        assert_eq!(said(channel, from).as_deref(), Some(words));
    }
    assert_eq!(captures::Capture::from_stored(None, None), None);
}

/// Outside a request there is no browser to name, and none is made up.
#[laravel::test]
async fn without_a_request_no_device_is_made_up(_app: Application) {
    let capture = captures::Capture::now(captures::Channel::Person);
    assert_eq!(capture.channel, "person");
    assert_eq!(capture.sent_from, "Unknown browser");
}
