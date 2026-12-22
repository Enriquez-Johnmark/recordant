//! W2.13 (D-158): the Document page shows what the person's level on its
//! Folder allows (D-053). View gets the details and the Official Version,
//! and nothing in the page or its data says another Version, or a log,
//! exists; Contribute also every Version and the changes made; Manage also
//! who opened it. Nobody is told the name of a Folder they cannot open
//! (D-056). Another company's Document is a 404 (the route sweep).

mod support;

use app::activity::{self, Access, Origin};
use app::folders;
use app::http::handlers::documents::{ENTRIES, MOST_ENTRIES};
use app::models::User;
use app::testing::fixtures;
use app::versions::{self, SentLabels};
use laravel::db;
use laravel::str::Ulid;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::folders::{Office, in_a, office};
use support::trash::{filed, lease, trash_document, trash_version};

async fn opened(app: &Application, office: &Office, user: &User, path: &str) -> TestResponse {
    app.get(format!("/documents/{path}"))
        .acting_as(user)
        .with_session(in_a(office))
        .await
}

async fn page(app: &Application, office: &Office, user: &User, path: &str) -> TestResponse {
    let page = opened(app, office, user, path).await;
    page.assert_ok();
    page.assert_inertia().component("documents/Show");
    page
}

fn prop(page: &TestResponse, name: &str) -> Value {
    page.assert_inertia()
        .prop(name)
        .cloned()
        .unwrap_or(Value::Null)
}

/// The actions in the Activity panel, newest first.
fn actions(page: &TestResponse) -> Vec<String> {
    prop(page, "activity")["entries"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|entry| entry["action"].as_str().unwrap_or_default().to_owned())
        .collect()
}

/// The entry of `action`, from the newest.
fn entry(page: &TestResponse, action: &str) -> Value {
    prop(page, "activity")["entries"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|entry| entry["action"] == json!(action))
        .cloned()
        .unwrap_or(Value::Null)
}

const fn labelled(revision: &str) -> SentLabels<'_> {
    SentLabels {
        revision_label: Some(Some(revision)),
        issue_status: None,
    }
}

async fn view(office: &Office, document: Ulid, version: i32) -> laravel::Result<()> {
    let origin = Origin::new(
        [203, 0, 113, 7].into(),
        "Mozilla/5.0 (Windows NT 10.0) Chrome/140.0",
    );
    let _receipt = activity::record_access(
        office.pair.a.company,
        office.pair.both.id,
        Access::Viewed,
        document,
        version,
        &origin,
    )
    .await?;
    Ok(())
}

#[laravel::test]
async fn view_sees_the_official_version_and_no_sign_of_another(
    app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let maria = office.pair.both.id;
    fixtures::grant_person(a, office.contracts, office.vera.id, "view").await?;
    let (lease, official, draft) = lease(&office);
    versions::label(a, maria, official, labelled("Signed copy")).await?;
    versions::label(a, maria, draft, labelled("Zamboanga")).await?;
    view(&office, lease, 1).await?;

    let vera = page(&app, &office, &office.vera, &lease.to_string()).await;
    let shown = prop(&vera, "versions");
    assert_eq!(shown["official"]["number"], json!(1));
    assert_eq!(
        shown["official"]["labels"]["revision_label"],
        json!("Signed copy")
    );
    let mut told: Vec<_> = shown["official"].as_object().expect("it").keys().collect();
    told.sort();
    assert_eq!(told, ["added_at", "labels", "number"]);
    assert_eq!(shown.get("all"), None);
    // Not even the names of what only others get.
    for others in ["activity", "everyone"] {
        assert_eq!(vera.assert_inertia().prop(others), None, "{others}");
    }
    assert_eq!(prop(&vera, "folder")["level"], json!("view"));
    assert_eq!(prop(&vera, "document")["can_edit"], json!(false));
    assert_eq!(prop(&vera, "why")[0]["list"], json!("Contracts"));
    for hidden in ["Zamboanga", "draft", "Draft", "based_on", "203.0.113.7"] {
        vera.assert_dont_see(hidden);
    }
    vera.assert_dont_see(&draft.to_string());

    // With only a Draft, only a Withdrawn Version, or both, the page is the
    // same but for the Document itself.
    let mut pages = Vec::new();
    for states in [&["draft"][..], &["withdrawn"], &["withdrawn", "draft"]] {
        let document = fixtures::document(a, "Permit", maria).await?;
        fixtures::file(a, document, office.contracts).await?;
        for state in states {
            let version = fixtures::version(a, document, maria).await?;
            if *state == "withdrawn" {
                versions::mark_official(a, maria, version, None).await?;
                versions::withdraw(a, maria, version, "Zamboanga", None).await?;
            }
        }
        let page = page(&app, &office, &office.vera, &document.to_string()).await;
        assert_eq!(prop(&page, "versions"), json!({ "official": null }));
        for hidden in ["Zamboanga", "draft", "Draft", "withdrawn", "Withdrawn"] {
            page.assert_dont_see(hidden);
        }
        pages.push(
            ["versions", "activity", "everyone", "folder", "why"].map(|name| prop(&page, name)),
        );
    }
    assert!(pages.iter().all(|page| *page == pages[0]), "{pages:?}");
    Ok(())
}

#[laravel::test]
async fn contribute_sees_every_version_and_the_changes(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let maria = &office.pair.both;
    let (lease, first, second) = lease(&office);
    view(&office, lease, 1).await?;
    versions::mark_official(a, maria.id, second, Some("Signed by both")).await?;
    versions::withdraw(a, maria.id, second, "Wrong page 3", Some("See Ana")).await?;
    let third = fixtures::version(a, lease, office.jose.id).await?;
    let gone = fixtures::version(a, lease, office.jose.id).await?;
    trash_version(a, gone, office.jose.id).await?;

    let jose = page(&app, &office, &office.jose, &lease.to_string()).await;
    let shown = prop(&jose, "versions");
    let all = shown["all"].as_array().expect("every Version");
    let brief: Vec<_> = all
        .iter()
        .map(|v| {
            json!([
                v["id"],
                v["number"],
                v["state"],
                v["based_on"],
                v["reason"],
                v["added_by"]["name"],
                v["marked"]["note"],
                v["marked"]["by"]["name"],
            ])
        })
        .collect();
    assert_eq!(
        brief,
        [
            json!([third, 3, "draft", null, null, office.jose.name, null, null]),
            json!([
                second,
                2,
                "withdrawn",
                1,
                "Wrong page 3",
                maria.name,
                "See Ana",
                maria.name
            ]),
            json!([first, 1, "superseded", null, null, maria.name, null, null]),
        ]
    );
    assert_eq!(shown.get("official"), None);
    jose.assert_dont_see(&gone.to_string());

    // The changes, newest first, with their values; no view, and nobody's
    // address.
    assert_eq!(
        actions(&jose),
        [
            "version.withdrawn",
            "version.marked_official",
            "version.superseded"
        ]
    );
    let withdrawn = entry(&jose, "version.withdrawn");
    assert_eq!(withdrawn["number"], json!(2));
    assert_eq!(
        withdrawn["by"],
        json!({ "kind": "member", "name": maria.name })
    );
    assert_eq!(
        withdrawn["values"],
        json!({ "reason": "Wrong page 3", "note": "See Ana" })
    );
    assert_eq!(
        entry(&jose, "version.superseded")["values"],
        json!({ "by": 2 })
    );
    jose.assert_dont_see("203.0.113.7");
    assert_eq!(prop(&jose, "everyone"), Value::Null);

    // Maria manages Contracts: she also sees who opened it, and who can.
    let hers = page(&app, &office, maria, &lease.to_string()).await;
    let seen = entry(&hers, "document.viewed");
    assert_eq!(seen["number"], json!(1));
    assert_eq!(seen["ip"], json!("203.0.113.7"));
    assert_eq!(seen["device"], json!("Chrome on Windows"));
    assert_eq!(prop(&hers, "folder")["level"], json!("manage"));
    assert!(prop(&hers, "everyone")["people"].is_array());

    // Opening the page is not a view of a file: neither of them is logged.
    let views: Option<i64> = db::query!(
        "SELECT count(*) FROM activity_log WHERE company_id = {a} AND version IS NOT NULL"
    )
    .scalar()
    .await?;
    assert_eq!(views, Some(1));
    Ok(())
}

#[laravel::test]
async fn an_entry_names_only_folders_the_person_can_open(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let jose = &office.jose;
    // Jose manages Personnel, which is Confidential, and moves a letter out
    // of it into Contracts, where Pia contributes.
    let letter = filed(a, office.personnel, "Clearance letter", jose.id).await?;
    folders::move_document(a, jose.id, letter, office.contracts).await?;

    let his = page(&app, &office, jose, &letter.to_string()).await;
    assert_eq!(
        entry(&his, "document.moved")["values"],
        json!({ "from": "Personnel", "to": "Contracts" })
    );
    // Pia, and Maria, an admin with no grant there, learn nothing of it.
    for user in [&office.pia, &office.pair.both] {
        let page = page(&app, &office, user, &letter.to_string()).await;
        assert_eq!(
            entry(&page, "document.moved")["values"],
            json!({ "from": null, "to": "Contracts" })
        );
        page.assert_dont_see("Personnel");
        page.assert_dont_see(&office.personnel.to_string());
    }
    Ok(())
}

#[laravel::test]
async fn someone_who_left_is_not_named(_app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let (lease, ..) = lease(&office);
    let added = fixtures::version(a, lease, office.jose.id).await?;
    versions::label(a, office.jose.id, added, labelled("Rev C")).await?;
    db::query!("DELETE FROM folder_grants WHERE company_id = {a} AND user_id = {office.jose.id}")
        .delete()
        .await?;
    db::query!("DELETE FROM memberships WHERE company_id = {a} AND user_id = {office.jose.id}")
        .delete()
        .await?;

    // Names come through the company's own view of people, which a test's
    // superuser skips; so ask as the app does.
    let read = app::access::within(a, office.pair.both.id, async |tx, _| {
        db::query!(tx, "SET LOCAL ROLE recordant_app")
            .statement()
            .await?;
        let entries = activity::of_document(
            tx,
            lease,
            app::access::Level::Manage,
            &std::collections::HashMap::new(),
            20,
        )
        .await?;
        db::query!(tx, "RESET ROLE").statement().await?;
        Ok(entries)
    })
    .await?;
    let labels = read
        .into_iter()
        .flatten()
        .find(|entry| entry.action == "version.labels_changed")
        .expect("the entry");
    assert_eq!(labels.by, activity::Who::Left);
    Ok(())
}

#[laravel::test]
async fn show_more_asks_for_twenty_more_at_a_time(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let (lease, _, draft) = lease(&office);
    for n in 0..45 {
        let name = format!("Rev {n}");
        versions::label(a, office.pair.both.id, draft, labelled(&name)).await?;
    }
    let shown = async |query: &str| {
        let page = page(&app, &office, &office.jose, &format!("{lease}{query}")).await;
        let more = prop(&page, "activity")["more"].clone();
        (actions(&page).len(), more)
    };
    assert_eq!(shown("").await, (20, json!(2 * ENTRIES)));
    assert_eq!(shown("?entries=40").await, (40, json!(60)));
    assert_eq!(shown("?entries=60").await, (45, Value::Null));
    // Exactly as many as there are: no button that would add nothing.
    assert_eq!(shown("?entries=45").await, (45, Value::Null));
    // What nobody would ask for is brought within bounds.
    for odd in ["?entries=-5", "?entries=much", "?entries=0"] {
        assert_eq!(shown(odd).await, (20, json!(2 * ENTRIES)), "{odd}");
    }
    assert_eq!(shown(&format!("?entries={}", i64::MAX)).await.0, 45);
    const { assert!(MOST_ENTRIES >= ENTRIES) };
    // The newest come first.
    let page = page(&app, &office, &office.jose, &lease.to_string()).await;
    assert_eq!(
        entry(&page, "version.labels_changed")["values"]["new"]["revision_label"],
        json!("Rev 44")
    );
    Ok(())
}

#[laravel::test]
async fn a_document_the_person_cannot_open_is_not_there(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let maria = &office.pair.both;
    let (lease, ..) = lease(&office);
    // No grant on Contracts.
    opened(&app, &office, &office.vera, &lease.to_string())
        .await
        .assert_not_found();
    // Still in the Inbox: it has no Folder yet.
    let item = fixtures::document(a, "Permit", maria.id).await?;
    opened(&app, &office, maria, &item.to_string())
        .await
        .assert_not_found();
    // In Trash, even for whoever manages its Folder.
    trash_document(a, lease, maria.id).await?;
    opened(&app, &office, maria, &lease.to_string())
        .await
        .assert_not_found();
    Ok(())
}
