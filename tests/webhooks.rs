//! W15.2 (D-241): telling a connection's software what happened. A message is
//! signed, holds ids and nothing else, and goes only for what the connection's
//! maker can see; one that is not taken is sent again, and an address where
//! nothing gets through is told no more. The addresses it may be are tested in
//! `src/webhooks.rs`.

mod support;

use app::activity::{self, Event};
use app::mail::WebhookStopped;
use app::models::User;
use app::tenancy;
use app::testing::fixtures;
use app::webhooks::Kind;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use hmac::{Hmac, Mac};
use laravel::db;
use laravel::http::client::{self, HttpFake, Request};
use laravel::mail;
use laravel::str::{self, Ulid};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Map, Value, json};
use sha2::Sha256;
use support::folders::{Office, in_a, logged, office};
use support::trash::{lease, trash_document, trash_version};

const ADDRESS: &str = "https://books.example.com/recordant";

fn confirmed(office: &Office) -> Value {
    let mut session = in_a(office);
    session["reentry.confirmed_at"] = json!(laravel::now().timestamp().as_second());
    session
}

async fn send(
    app: &Application,
    office: &Office,
    user: &User,
    uri: &str,
    form: Value,
) -> TestResponse {
    app.post(uri)
        .acting_as(user)
        .with_session(confirmed(office))
        .json(form)
        .await
}

/// A connection of `user` that reads, told of everything; its id and secret.
async fn told(app: &Application, office: &Office, user: &User) -> laravel::Result<(Ulid, String)> {
    let id = fixtures::connection(office.pair.a.company, user.id, "read").await?;
    let events: Vec<&str> = Kind::ALL.into_iter().map(Kind::name).collect();
    let answer = send(
        app,
        office,
        user,
        &format!("/connections/{id}/webhook"),
        json!({ "url": ADDRESS, "events": events }),
    )
    .await;
    answer.assert_redirect_to("/connections");
    let secret = prop(app, &answer, user, "new_secret").await;
    Ok((id, secret.as_str().expect("a secret").to_owned()))
}

/// What the page that `answer` leads to has under `name`.
async fn prop(app: &Application, answer: &TestResponse, user: &User, name: &str) -> Value {
    let page = app
        .get("/connections")
        .acting_as(user)
        .with_cookies_from(answer)
        .await;
    page.assert_ok();
    page.assert_inertia()
        .prop(name)
        .cloned()
        .unwrap_or_default()
}

/// Everyone in company A may connect software, whatever their role.
async fn all_may_connect(office: &Office) -> laravel::Result<()> {
    let a = office.pair.a.company;
    db::query!(
        "UPDATE roles SET abilities = array_append(abilities, 'connect')
         WHERE company_id = {a} AND NOT 'connect' = ANY (abilities)"
    )
    .update()
    .await?;
    Ok(())
}

async fn happens(company: Ulid, by: i64, event: Event<'_>) -> laravel::Result<()> {
    tenancy::within(company, async |tx| {
        activity::record(tx, company, Some(by), &event).await
    })
    .await
}

/// Send what waits, and give what arrived since `before` messages.
async fn arrived(app: &Application, http: &HttpFake, before: usize) -> Vec<Value> {
    app.command("webhooks:send").await.assert_successful();
    let mut all: Vec<Value> = http.sent().iter().skip(before).map(Request::data).collect();
    all.sort_by_key(ToString::to_string);
    all
}

fn kinds(messages: &[Value]) -> Vec<String> {
    let mut kinds: Vec<String> = messages
        .iter()
        .map(|one| one["type"].as_str().expect("a type").to_owned())
        .collect();
    kinds.sort();
    kinds
}

/// Whether a receiver with `secret` finds that `request` is ours, as Standard
/// Webhooks describes it.
fn is_ours(secret: &str, request: &Request) -> bool {
    let header = |name| request.header(name).expect("a header").to_owned();
    let key = STANDARD
        .decode(secret.strip_prefix("whsec_").expect("a secret"))
        .expect("Base64");
    let mut mac = Hmac::<Sha256>::new_from_slice(&key).expect("a key");
    mac.update(format!("{}.{}.", header("webhook-id"), header("webhook-timestamp")).as_bytes());
    mac.update(request.body());
    let signature = header("webhook-signature");
    let given = STANDARD
        .decode(signature.strip_prefix("v1,").expect("the version"))
        .expect("Base64");
    mac.verify_slice(&given).is_ok()
}

async fn waiting() -> laravel::Result<i64> {
    let many: Option<i64> = db::query!(
        "SELECT count(*) FROM webhook_events WHERE sent_at IS NULL AND gave_up_at IS NULL"
    )
    .scalar()
    .await?;
    Ok(many.unwrap_or_default())
}

#[laravel::test]
async fn an_address_is_given_and_its_secret_shown_once(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, &office.pair.both);
    let id = fixtures::connection(a, maria.id, "read").await?;
    let uri = format!("/connections/{id}/webhook");
    let good = json!({ "url": ADDRESS, "events": ["document.filed", "contact.added"] });

    // Without the password just given, and without anything given.
    app.post(&uri)
        .acting_as(maria)
        .with_session(in_a(&office))
        .json(good.clone())
        .await
        .assert_invalid(&["reentry"]);
    send(&app, &office, maria, &uri, json!({}))
        .await
        .assert_invalid(&["url", "events"]);
    // One of 500 letters fits, and one more does not.
    let long = format!("{ADDRESS}?{}", "a".repeat(500 - ADDRESS.len() - 1));
    let longer = format!("{long}a");
    for wrong in [
        longer.as_str(),
        "http://books.example.com",
        "https://books.example.com:8443",
        "https://me:secret@books.example.com",
        "https://127.0.0.1/",
        "https://169.254.169.254/latest/meta-data",
        "https://[::1]/",
        "https://2130706433/",
        "https://localhost/",
        "https://storage.local/",
        "ftp://books.example.com",
        "books",
    ] {
        let mut form = good.clone();
        form["url"] = json!(wrong);
        send(&app, &office, maria, &uri, form)
            .await
            .assert_invalid(&["url"]);
    }

    let set = send(&app, &office, maria, &uri, good.clone()).await;
    set.assert_redirect_to("/connections");
    let secret = prop(&app, &set, maria, "new_secret").await;
    let secret = secret.as_str().expect("the secret").to_owned();
    assert!(secret.starts_with("whsec_") && secret.len() > 40);
    let kept: Option<String> = db::query!("SELECT secret FROM webhooks WHERE connection_id = {id}")
        .scalar()
        .await?;
    assert!(!kept.expect("a row").contains(&secret), "it is kept sealed");

    // Saved again: the secret stays, and is not shown.
    let mut other = good.clone();
    other["events"] = json!(["document.filed"]);
    let again = send(&app, &office, maria, &uri, other).await;
    again.assert_redirect_to("/connections");
    assert_eq!(prop(&app, &again, maria, "new_secret").await, Value::Null);
    let listed = prop(&app, &again, maria, "connections").await;
    assert_eq!(listed[0]["told_at"], ADDRESS);
    assert_eq!(listed[0]["told_of"], "document.filed");
    assert!(!listed.to_string().contains("whsec_"));

    // Another secret.
    let new = send(&app, &office, maria, &format!("{uri}/secret"), json!({})).await;
    let new = prop(&app, &new, maria, "new_secret").await;
    assert!(new.as_str().is_some_and(|new| new != secret));

    // The log says each, with the address where it can be erased.
    let entries = logged(a, "connection.webhook_set").await?;
    assert_eq!(entries.len(), 2);
    assert_eq!((entries[0].0, entries[0].1), (id, maria.id));
    assert_eq!(entries[0].2["url"], ADDRESS);
    assert_eq!(
        entries[0].2["events"],
        json!(["document.filed", "contact.added"])
    );
    assert_eq!(
        logged(a, "connection.webhook_secret_changed").await?.len(),
        1
    );
    let mut form = good;
    form["url"] = json!(long);
    send(&app, &office, maria, &uri, form)
        .await
        .assert_redirect_to("/connections");
    Ok(())
}

#[laravel::test]
async fn only_its_maker_says_where_and_an_admin_can_stop_it(
    app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let (a, maria, pia) = (office.pair.a.company, &office.pair.both, &office.pia);
    all_may_connect(&office).await?;
    let form = json!({ "url": ADDRESS, "events": ["document.filed"] });

    let (of_pia, _) = told(&app, &office, pia).await?;
    for (user, uri) in [
        (maria, format!("/connections/{of_pia}/webhook")),
        (maria, format!("/connections/{of_pia}/webhook/secret")),
        (maria, format!("/connections/{of_pia}/webhook/test")),
        (&office.jose, format!("/connections/{of_pia}/webhook")),
    ] {
        send(&app, &office, user, &uri, form.clone())
            .await
            .assert_not_found();
    }

    // One that cannot read, or works no more, is told nothing.
    let sends = fixtures::connection(a, office.jose.id, "send").await?;
    let uri = format!("/connections/{sends}/webhook");
    send(&app, &office, &office.jose, &uri, form.clone())
        .await
        .assert_invalid(&["events"]);
    send(
        &app,
        &office,
        &office.jose,
        &format!("{uri}/test"),
        json!({}),
    )
    .await
    .assert_not_found();
    db::query!("UPDATE connections SET scopes = '{{read}}', expires_at = now() - interval '1 day', created_at = now() - interval '90 days' WHERE id = {sends}")
        .update()
        .await?;
    send(&app, &office, &office.jose, &uri, form)
        .await
        .assert_invalid(&["url"]);

    // Someone else cannot stop it; an admin can.
    let uri = format!("/connections/{of_pia}/webhook");
    for user in [&office.jose, maria] {
        let answer = app
            .delete(&uri)
            .acting_as(user)
            .with_session(in_a(&office))
            .await;
        if user.id == maria.id {
            answer.assert_redirect_to("/connections");
        } else {
            answer.assert_not_found();
        }
    }
    let removed = logged(a, "connection.webhook_removed").await?;
    assert_eq!((removed[0].0, removed[0].1), (of_pia, maria.id));
    app.delete(&uri)
        .acting_as(pia)
        .with_session(in_a(&office))
        .await
        .assert_not_found();
    Ok(())
}

#[laravel::test]
async fn a_message_is_signed_and_holds_ids_alone(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, &office.pair.both);
    let (document, _, v2) = lease(&office);
    let (_, secret) = told(&app, &office, maria).await?;
    let http = client::fake();

    // Through the app, as people do it.
    send(
        &app,
        &office,
        maria,
        "/contacts",
        json!({ "name": "Santos Bakery", "kind": "organisation", "supplier": true }),
    )
    .await
    .assert_redirect();
    send(
        &app,
        &office,
        maria,
        &format!("/versions/{v2}/official"),
        json!({ "note": "Signed by all" }),
    )
    .await
    .assert_redirect();
    happens(
        a,
        maria.id,
        Event::VersionWithdrawn {
            version: lease(&office).1,
            number: 1,
            reason: "It names the wrong tenant",
            note: None,
        },
    )
    .await?;

    let contact: Option<Ulid> =
        db::query!("SELECT id FROM contacts WHERE company_id = {a} AND name = 'Santos Bakery'")
            .scalar()
            .await?;
    let messages = arrived(&app, &http, 0).await;
    assert_eq!(
        kinds(&messages),
        ["contact.added", "version.official", "version.withdrawn"]
    );
    let data = |kind: &str| {
        let one = messages.iter().find(|one| one["type"] == kind);
        one.expect("a message")["data"].clone()
    };
    assert_eq!(data("contact.added"), json!({ "contact": contact }));
    assert_eq!(
        data("version.official"),
        json!({ "document": document, "version": 2 })
    );
    for (message, request) in messages.iter().zip(http.sent()) {
        let mut parts: Vec<&String> = message.as_object().expect("an object").keys().collect();
        parts.sort();
        assert_eq!(parts, ["data", "timestamp", "type"]);
        for typed in ["Santos", "Signed", "tenant", "Lease"] {
            assert!(!message.to_string().contains(typed), "{message}");
        }
        assert_eq!(request.url(), ADDRESS);
        assert!(is_ours(&secret, &request));
        assert!(!is_ours("whsec_b3RoZXI=", &request));
    }
    // Told once.
    assert_eq!(arrived(&app, &http, 3).await, Vec::<Value>::new());
    assert_eq!(waiting().await?, 0);
    Ok(())
}

#[laravel::test]
async fn every_kind_is_told_and_described(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, &office.pair.both);
    let (document, v1, _) = lease(&office);
    let contact = office.pair.a.contacts[0];
    let project = office.pair.a.projects[0];
    told(&app, &office, maria).await?;
    let http = client::fake();
    let change = app::forms::Change {
        old: Map::new(),
        new: Map::new(),
    };
    for deleted in [false, true] {
        happens(
            a,
            maria.id,
            Event::ContactDeleted {
                contact,
                name: "Mercury",
                deleted,
            },
        )
        .await?;
        for to in [app::links::To::Contact, app::links::To::Project] {
            happens(
                a,
                maria.id,
                Event::Merged {
                    to,
                    kept: str::ulid(),
                    merged: contact,
                    undone: deleted,
                },
            )
            .await?;
        }
    }
    for event in [
        Event::DocumentFiled {
            document,
            document_type: str::ulid(),
            type_name: "Lease",
            file_as: "official",
            folder: office.general,
            title: "Lease",
            standard: &app::details::Standard::default(),
            details: &json!({}),
            labels: &app::versions::Labels::default(),
        },
        Event::DocumentMoved {
            document,
            from: office.general,
            to: office.contracts,
        },
        Event::DocumentUnlinked {
            document,
            link_type: "Supplier",
            to: app::links::To::Contact,
            other: contact,
        },
        Event::ContactErased { contact },
        Event::ContactChanged {
            contact,
            change: &change,
        },
        Event::ProjectAdded {
            project,
            card: &app::projects::Card {
                name: "Tower".to_owned(),
                code: None,
                contact_id: None,
                contact: None,
                status: app::projects::Status::Active,
                starts_on: None,
                ends_on: None,
            },
        },
        Event::ProjectChanged {
            project,
            change: &change,
        },
        Event::ProjectDeleted {
            project,
            name: "Tower",
        },
        Event::ProjectRestored {
            project,
            name: "Tower",
            change: &change,
        },
        Event::VersionAdded {
            version: v1,
            number: 1,
            upload: str::ulid(),
            filename: "lease.pdf",
            sha256: "a",
            size: 1,
        },
    ] {
        happens(a, maria.id, event).await?;
    }
    let told = kinds(&arrived(&app, &http, 0).await);
    let expected = [
        ("contact.changed", 1),
        ("contact.deleted", 3),
        ("contact.restored", 2),
        ("document.changed", 1),
        ("document.filed", 1),
        ("document.moved", 1),
        ("project.added", 1),
        ("project.changed", 1),
        ("project.deleted", 2),
        ("project.restored", 2),
        ("version.added", 1),
    ]
    .into_iter()
    .flat_map(|(kind, times)| vec![kind; times])
    .collect::<Vec<_>>();
    assert_eq!(told, expected);

    // The page for developers has each, and the database takes no other.
    let described: Value =
        serde_json::from_str(include_str!("../docs/api/openapi.json")).expect("JSON");
    let names: Vec<&str> = Kind::ALL.into_iter().map(Kind::name).collect();
    let hooks = described["webhooks"].as_object().expect("webhooks");
    assert_eq!(hooks.keys().collect::<Vec<_>>(), names);
    let mut listed = names;
    listed.push("webhook.test");
    assert_eq!(
        described["components"]["schemas"]["Message"]["properties"]["type"]["enum"],
        json!(listed)
    );
    Ok(())
}

/// What `user`'s software is told when this happens to the Lease contract.
async fn told_of(
    app: &Application,
    http: &HttpFake,
    office: &Office,
    document: Ulid,
    versions: (Ulid, Ulid),
) -> laravel::Result<Vec<String>> {
    let (a, by) = (office.pair.a.company, office.pair.both.id);
    let before = http.sent().len();
    for event in [
        Event::DocumentMoved {
            document,
            from: office.general,
            to: office.contracts,
        },
        Event::VersionMarkedOfficial {
            version: versions.0,
            number: 1,
            old: app::versions::State::Draft,
            note: None,
            unapproved: None,
        },
        Event::VersionAdded {
            version: versions.1,
            number: 2,
            upload: str::ulid(),
            filename: "lease.pdf",
            sha256: "a",
            size: 1,
        },
        Event::VersionWithdrawn {
            version: versions.1,
            number: 2,
            reason: "Wrong",
            note: None,
        },
        Event::DocumentTrashed {
            document,
            trashed: false,
        },
        Event::DocumentTrashed {
            document,
            trashed: true,
        },
        Event::DocumentPermanentlyDeleted {
            document: str::ulid(),
            folder: office.contracts,
            category: app::trash::Category::CleanUp,
            reason: "Twice",
            title: None,
            versions: &[],
        },
    ] {
        happens(a, by, event).await?;
    }
    Ok(kinds(&arrived(app, http, before).await))
}

#[laravel::test]
async fn it_is_told_what_its_maker_can_see(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let (document, v1, v2) = lease(&office);
    all_may_connect(&office).await?;
    let http = client::fake();

    // Contribute, then View, then nothing at all, for one person.
    let jose = &office.jose;
    told(&app, &office, jose).await?;
    assert_eq!(
        told_of(&app, &http, &office, document, (v1, v2)).await?,
        [
            "document.moved",
            "document.restored",
            "version.added",
            "version.official",
            "version.withdrawn"
        ]
    );
    db::query!("UPDATE folder_grants SET level = 'view' WHERE company_id = {a} AND folder_id = {office.contracts}")
        .update()
        .await?;
    assert_eq!(
        told_of(&app, &http, &office, document, (v1, v2)).await?,
        ["document.moved", "version.official"]
    );
    // One that is Official no more is a Version they are not shown.
    db::query!(
        "UPDATE version_states SET state = 'withdrawn', reason = 'x' WHERE version_id = {v1}"
    )
    .update()
    .await?;
    assert_eq!(
        told_of(&app, &http, &office, document, (v1, v2)).await?,
        ["document.moved"]
    );
    db::query!(
        "DELETE FROM folder_grants WHERE company_id = {a} AND folder_id = {office.contracts}"
    )
    .delete()
    .await?;
    assert_eq!(
        told_of(&app, &http, &office, document, (v1, v2)).await?,
        Vec::<String>::new()
    );
    // What it was not told is not kept either: it says nothing later.
    let left: Option<i64> = db::query!(
        "SELECT count(*) FROM webhook_events WHERE sent_at IS NULL OR subject_id <> {document}"
    )
    .scalar()
    .await?;
    assert_eq!(left, Some(0));
    Ok(())
}

#[laravel::test]
async fn trash_is_told_of_as_the_pages_show_it(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, &office.pair.both);
    let (document, v1, v2) = lease(&office);
    told(&app, &office, maria).await?;
    let http = client::fake();
    trash_version(a, v2, maria.id).await?;
    // An admin manages the Folder, so is told that one is gone for good.
    assert_eq!(
        told_of(&app, &http, &office, document, (v1, v2)).await?,
        [
            "document.deleted",
            "document.moved",
            "document.restored",
            "version.official"
        ]
    );
    trash_document(a, document, maria.id).await?;
    assert_eq!(
        told_of(&app, &http, &office, document, (v1, v2)).await?,
        ["document.deleted", "document.trashed"]
    );
    Ok(())
}

#[laravel::test]
async fn nothing_is_told_of_what_did_not_happen_or_to_one_that_ended(
    app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let (a, b, maria) = (
        office.pair.a.company,
        office.pair.b.company,
        &office.pair.both,
    );
    let (id, _) = told(&app, &office, maria).await?;
    let http = client::fake();
    let erased = || Event::ContactErased {
        contact: str::ulid(),
    };

    // Another company's change waits for nobody here, and one that was
    // rolled back for nobody at all.
    happens(b, maria.id, erased()).await?;
    let undone: laravel::Result<()> = tenancy::within(a, async |tx| {
        activity::record(tx, a, Some(maria.id), &erased()).await?;
        Err(laravel::Error::msg("something else failed"))
    })
    .await;
    assert!(undone.is_err());
    assert_eq!(waiting().await?, 0);

    // While its maker may not connect software, it waits.
    happens(a, maria.id, erased()).await?;
    db::query!("UPDATE roles SET abilities = array_remove(abilities, 'connect') WHERE company_id = {a} AND name <> 'Admin'")
        .update()
        .await?;
    let viewer: Option<Ulid> =
        db::query!("SELECT id FROM roles WHERE company_id = {a} AND name = 'Viewer'")
            .scalar()
            .await?;
    let admin: Option<Ulid> = db::query!(
        "SELECT role_id FROM memberships WHERE company_id = {a} AND user_id = {maria.id}"
    )
    .scalar()
    .await?;
    for (role, many) in [(viewer, 0), (admin, 1)] {
        db::query!("UPDATE memberships SET role_id = {role} WHERE company_id = {a} AND user_id = {maria.id}")
            .update()
            .await?;
        assert_eq!(arrived(&app, &http, 0).await.len(), many);
    }

    // Ended, its address and what waited for it are gone.
    happens(a, maria.id, erased()).await?;
    app.delete(format!("/connections/{id}"))
        .acting_as(maria)
        .with_session(in_a(&office))
        .await
        .assert_redirect_to("/connections");
    let left: Option<i64> = db::query!(
        "SELECT (SELECT count(*) FROM webhooks) + (SELECT count(*) FROM webhook_events)"
    )
    .scalar()
    .await?;
    assert_eq!(left, Some(0));
    Ok(())
}

/// Let the time come at which it is tried again.
async fn later() -> laravel::Result<()> {
    db::query!("UPDATE webhook_events SET next_at = now() WHERE next_at > now()")
        .update()
        .await?;
    Ok(())
}

#[laravel::test]
async fn one_not_taken_is_sent_again_and_then_given_up(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, &office.pair.both);
    let (id, _) = told(&app, &office, maria).await?;
    let mail = mail::fake();
    let http = client::fake().with("books.example.com/*", 503);
    for _ in 0..2 {
        let event = Event::ContactErased {
            contact: str::ulid(),
        };
        happens(a, maria.id, event).await?;
    }

    // The first is not taken, so the second is not tried in the same run.
    app.command("webhooks:send").await.assert_successful();
    http.assert_sent_count(1);
    let minutes: Option<i64> = db::query!(
        "SELECT (extract(epoch FROM next_at - now()) / 60)::bigint FROM webhook_events WHERE tries = 1"
    )
    .scalar()
    .await?;
    assert_eq!(minutes, Some(1));
    db::query!("DELETE FROM webhook_events WHERE tries = 0")
        .delete()
        .await?;
    // Not before its time.
    app.command("webhooks:send").await.assert_successful();
    http.assert_sent_count(1);

    // Seven more times. It is the same message, with the same id.
    let mut waits = Vec::new();
    for _ in 0..7 {
        later().await?;
        app.command("webhooks:send").await.assert_successful();
        let wait: Option<i64> = db::query!(
            "SELECT (extract(epoch FROM next_at - now()) / 60)::bigint FROM webhook_events"
        )
        .scalar()
        .await?;
        waits.push(wait.unwrap_or_default());
    }
    assert_eq!(waits, [5, 30, 120, 300, 600, 1440, 0]);
    let sent = http.sent();
    let ids: Vec<_> = sent.iter().map(|one| one.header("webhook-id")).collect();
    assert!(ids.iter().all(|id| *id == ids[0]));
    assert_eq!(waiting().await?, 0);
    later().await?;
    app.command("webhooks:send").await.assert_successful();
    http.assert_sent_count(8);

    // Given up within the day (all in one here), the address is told on. A
    // day without a word, and it is told no more.
    mail.assert_queued_times::<WebhookStopped>(0);
    db::query!("UPDATE webhooks SET failing_since = now() - interval '2 days'")
        .update()
        .await?;
    happens(
        a,
        maria.id,
        Event::ContactErased {
            contact: str::ulid(),
        },
    )
    .await?;
    app.command("webhooks:send").await.assert_successful();
    mail.assert_queued_times::<WebhookStopped>(0);
    db::query!("UPDATE webhook_events SET tries = 7, next_at = now() WHERE gave_up_at IS NULL")
        .update()
        .await?;
    app.command("webhooks:send").await.assert_successful();
    mail.assert_queued_times::<WebhookStopped>(1);
    let said = logged_by_us(a).await?;
    assert_eq!(said, [id]);

    // Nothing waits for it any more, until the address is saved again.
    let event = || Event::ContactErased {
        contact: str::ulid(),
    };
    happens(a, maria.id, event()).await?;
    assert_eq!(waiting().await?, 0);
    let form = json!({ "url": ADDRESS, "events": ["contact.deleted"] });
    send(
        &app,
        &office,
        maria,
        &format!("/connections/{id}/webhook"),
        form,
    )
    .await
    .assert_redirect_to("/connections");
    happens(a, maria.id, event()).await?;
    assert_eq!(waiting().await?, 1);
    Ok(())
}

/// The connections we stopped telling, by the log's entries, which name
/// nobody as the one who did it.
async fn logged_by_us(company: Ulid) -> laravel::Result<Vec<Ulid>> {
    let rows = db::query!(
        "SELECT subject_id AS id FROM activity_log
         WHERE company_id = {company} AND action = 'connection.webhook_stopped' AND actor_id IS NULL"
    )
    .select_as::<(Ulid,)>()
    .await?;
    Ok(rows.into_iter().map(|(id,)| id).collect())
}

#[laravel::test]
async fn one_that_says_it_is_gone_is_told_no_more(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, &office.pair.both);
    let (id, _) = told(&app, &office, maria).await?;
    let mail = mail::fake();
    let http = client::fake().with("books.example.com/*", 410);
    for _ in 0..2 {
        let event = Event::ContactErased {
            contact: str::ulid(),
        };
        happens(a, maria.id, event).await?;
    }
    app.command("webhooks:send").await.assert_successful();
    http.assert_sent_count(1);
    assert_eq!(logged_by_us(a).await?, [id]);
    mail.assert_queued_times::<WebhookStopped>(1);
    // Nor is what still waited.
    assert_eq!(waiting().await?, 0);
    Ok(())
}

#[laravel::test]
async fn a_test_says_what_came_back(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let maria = &office.pair.both;
    let (id, secret) = told(&app, &office, maria).await?;
    let uri = format!("/connections/{id}/webhook/test");
    for (answer, words) in [
        (
            client::response().status(204),
            "The software took the test message.",
        ),
        (
            client::response().status(500),
            "The software answered with error 500.",
        ),
        // Not followed: it could lead inside our own network.
        (
            client::response()
                .status(302)
                .header("location", "https://127.0.0.1/"),
            "The software answered with error 302.",
        ),
    ] {
        let http = client::fake().with("*", answer);
        let said = send(&app, &office, maria, &uri, json!({})).await;
        said.assert_redirect_to("/connections");
        app.get("/connections")
            .acting_as(maria)
            .with_cookies_from(&said)
            .await
            .assert_ok()
            .assert_inertia()
            .flash("status", words);
        http.assert_sent_count(1);
        let sent = &http.sent()[0];
        assert!(is_ours(&secret, sent));
        assert_eq!(sent.data()["type"], "webhook.test");
        assert_eq!(sent.data()["data"], json!({}));
    }
    let _http = client::fake().with("*", client::failed_connection());
    let said = send(&app, &office, maria, &uri, json!({})).await;
    app.get("/connections")
        .acting_as(maria)
        .with_cookies_from(&said)
        .await
        .assert_inertia()
        .flash(
            "status",
            "The software did not answer. Check the address, and that it can be reached from the internet.",
        );
    Ok(())
}

#[laravel::test]
async fn what_is_old_is_cleared(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, &office.pair.both);
    told(&app, &office, maria).await?;
    for days in [6, 8] {
        let event = Event::ContactErased {
            contact: str::ulid(),
        };
        happens(a, maria.id, event).await?;
        db::query!("UPDATE webhook_events SET created_at = now() - {days} * interval '1 day' WHERE created_at = now()")
            .update()
            .await?;
    }
    app.command("webhooks:clear").await.assert_successful();
    assert_eq!(waiting().await?, 1);
    Ok(())
}
