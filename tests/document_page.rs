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
    assert_eq!(
        told,
        [
            "added_at",
            "file",
            "labels",
            "number",
            "signature",
            "unapproved"
        ]
    );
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
    // Newest first; the two one change writes, in the order it wrote them
    // (W5.1).
    assert_eq!(
        actions(&jose),
        [
            "version.withdrawn",
            "version.marked_official",
            "version.superseded"
        ]
    );
    let withdrawn = entry(&jose, "version.withdrawn");
    assert_eq!(
        (&withdrawn["who"], &withdrawn["did"]),
        (&json!(maria.name), &json!("withdrew v2"))
    );
    assert_eq!(
        withdrawn["notes"],
        json!(["Reason: Wrong page 3", "Note: See Ana"])
    );
    assert_eq!(
        entry(&jose, "version.superseded")["did"],
        json!("v1 became Superseded by v2")
    );
    jose.assert_dont_see("203.0.113.7");
    assert_eq!(prop(&jose, "everyone"), Value::Null);

    // Maria manages Contracts: she also sees who opened it, and who can.
    let hers = page(&app, &office, maria, &lease.to_string()).await;
    let seen = entry(&hers, "document.viewed");
    assert_eq!(seen["did"], json!("viewed v1"));
    assert_eq!(seen["notes"], json!(["Chrome on Windows · 203.0.113.7"]));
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
async fn the_log_tells_how_it_was_filed_and_what_changed(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let pia = &office.pia;
    let document = fixtures::document(a, "scan.pdf", pia.id).await?;
    fixtures::version(a, document, pia.id).await?;
    let contract = fixtures::preset_type(a, "contract").await?;
    let send = async |uri: String, form: &[(&str, String)]| {
        app.post(uri)
            .acting_as(pia)
            .with_session(in_a(&office))
            .form(form)
            .await
            .assert_redirect();
    };
    send(
        format!("/inbox/{document}/file"),
        &[
            ("document_type", contract.to_string()),
            ("file_as", "official".to_owned()),
            ("title", "Lease of Unit 5".to_owned()),
            ("folder", office.contracts.to_string()),
        ],
    )
    .await;
    let filed = page(&app, &office, pia, &document.to_string()).await;
    let revision = prop(&filed, "document")["revision"].clone();
    send(
        format!("/documents/{document}/details"),
        &[
            ("revision", revision.to_string()),
            ("document_type", contract.to_string()),
            ("title", "Lease of Unit 5".to_owned()),
            ("reference", "LC-5".to_owned()),
        ],
    )
    .await;

    let page = page(&app, &office, pia, &document.to_string()).await;
    // Its words and no more: no id of the type or the Folder.
    let mut filed = entry(&page, "document.filed");
    for name in ["id", "at", "by", "action"] {
        filed.as_object_mut().and_then(|entry| entry.remove(name));
    }
    assert_eq!(
        filed,
        json!({
            "who": pia.name,
            "did": "filed it in Contracts as Contract / Agreement, Official",
            "notes": [],
            "changes": [],
        })
    );
    assert_eq!(
        entry(&page, "document.details_changed")["changes"],
        json!([{ "label": "Reference", "from": null, "to": "LC-5" }])
    );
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
        entry(&his, "document.moved")["did"],
        json!("moved it from Personnel to Contracts")
    );
    // Pia, and Maria, an admin with no grant there, learn nothing of it.
    for user in [&office.pia, &office.pair.both] {
        let page = page(&app, &office, user, &letter.to_string()).await;
        assert_eq!(
            entry(&page, "document.moved")["did"],
            json!("moved it to Contracts")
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
    // Nor is he asked for a Document any more (W10.3).
    db::query!("DELETE FROM approvals WHERE company_id = {a}")
        .delete()
        .await?;
    db::query!("DELETE FROM document_requests WHERE company_id = {a}")
        .delete()
        .await?;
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
            office.pair.both.id,
            lease,
            app::access::Level::Manage,
            &app::activity_words::Names::default(),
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
    for n in 0..44 {
        let name = format!("Rev {n}");
        versions::label(a, office.pair.both.id, draft, labelled(&name)).await?;
    }
    // In a later millisecond, so that its entry is surely the newest.
    tokio::time::sleep(std::time::Duration::from_millis(2)).await;
    versions::label(a, office.pair.both.id, draft, labelled("Rev Z")).await?;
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
    for odd in [
        "?entries=-5",
        "?entries=much",
        "?entries=0",
        // Nobody works it out, the database least of all (Q6).
        "?entries=80%2F2",
    ] {
        assert_eq!(shown(odd).await, (20, json!(2 * ENTRIES)), "{odd}");
    }
    assert_eq!(shown(&format!("?entries={}", i64::MAX)).await.0, 45);
    const { assert!(MOST_ENTRIES >= ENTRIES) };
    // The newest come first.
    let page = page(&app, &office, &office.jose, &lease.to_string()).await;
    assert_eq!(
        entry(&page, "version.labels_changed")["changes"][0]["to"],
        json!("Rev Z")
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

/// A new Document in Contracts whose first Version, added by `by`, is in
/// `state`, with a second one unless it is `alone`.
async fn with_version(
    office: &Office,
    state: &str,
    by: i64,
    alone: bool,
) -> laravel::Result<(Ulid, Ulid)> {
    let a = office.pair.a.company;
    let maria = office.pair.both.id;
    let document = fixtures::document(a, "Permit", maria).await?;
    fixtures::file(a, document, office.contracts).await?;
    let version = fixtures::version(a, document, by).await?;
    if !alone {
        let other = fixtures::version(a, document, maria).await?;
        if state == "superseded" {
            versions::mark_official(a, maria, version, None).await?;
            versions::mark_official(a, maria, other, None).await?;
        }
    }
    if ["official", "withdrawn"].contains(&state) {
        versions::mark_official(a, maria, version, None).await?;
    }
    if state == "withdrawn" {
        versions::withdraw(a, maria, version, "Wrong page", None).await?;
    }
    Ok((document, version))
}

#[laravel::test]
async fn a_version_offers_exactly_what_the_person_may_do(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (jose, maria) = (&office.jose, &office.pair.both);
    let mut offered = Vec::new();
    for (state, by, alone) in [
        ("draft", jose, false),
        ("draft", maria, false),
        ("draft", jose, true),
        ("official", jose, false),
        ("superseded", jose, false),
        ("withdrawn", jose, false),
        ("withdrawn", jose, true),
    ] {
        // Jose contributes to Contracts; Maria, an admin, manages it.
        for user in [jose, maria] {
            for (can, action) in [
                ("mark", "official"),
                ("withdraw", "withdraw"),
                ("label", "labels"),
                ("trash", "trash"),
            ] {
                let (document, version) = with_version(&office, state, by.id, alone).await?;
                let page = page(&app, &office, user, &document.to_string()).await;
                let versions = prop(&page, "versions");
                let row = versions["all"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .find(|row| row["id"] == json!(version))
                    .expect("the Version");
                let may = row["can"][can].as_bool().expect("a yes or a no");
                let case = format!("{action} for {} on a {state} by {}", user.name, by.name);
                let answer = app
                    .post(format!("/versions/{version}/{action}"))
                    .acting_as(user)
                    .with_session(in_a(&office))
                    .from("/inbox")
                    .form([("reason", "Wrong"), ("revision_label", "Rev B")])
                    .await;
                // Refused, it is a 403 or goes back with what to do instead.
                let back = answer.headers().get("location").cloned();
                let done = back.is_some_and(|to| to == format!("/documents/{document}").as_str());
                assert_eq!(done, may, "{case} (alone: {alone})");
                if may {
                    offered.push(case);
                }
            }
        }
    }
    // The rules themselves, so that both cannot be wrong together.
    let jose_may: Vec<_> = offered.iter().filter(|o| o.contains("for Jose")).collect();
    assert_eq!(
        jose_may,
        [
            "labels for Jose Reyes on a draft by Jose Reyes",
            "trash for Jose Reyes on a draft by Jose Reyes",
            &format!("labels for Jose Reyes on a draft by {}", maria.name),
            "labels for Jose Reyes on a draft by Jose Reyes",
        ]
    );
    assert_eq!(offered.len() - jose_may.len(), 18, "{offered:?}");
    Ok(())
}

#[laravel::test]
async fn the_forms_offer_only_what_fits_the_level(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    fixtures::grant_person(a, office.contracts, office.vera.id, "view").await?;
    // Pia manages Contracts, may file into General, and only opens Payroll;
    // of Personnel she knows nothing.
    fixtures::grant_person(a, office.contracts, office.pia.id, "manage").await?;
    fixtures::grant_person(a, office.payroll, office.pia.id, "view").await?;
    let (lease, _, draft) = lease(&office);
    let (sheet, _) = fixtures::custom_type(a, "Drawing", "Sheet").await?;
    let (old, _) = fixtures::custom_type(a, "Blueprint", "Scale").await?;
    db::query!("UPDATE documents SET document_type_id = {sheet} WHERE id = {lease}")
        .update()
        .await?;
    db::query!("UPDATE document_types SET retired_at = now() WHERE id IN ({sheet}, {old})")
        .update()
        .await?;

    let names = |page: &TestResponse, prop_name: &str, key: &str| -> Option<Vec<String>> {
        page.assert_inertia().prop(prop_name).map(|list| {
            list.as_array()
                .into_iter()
                .flatten()
                .map(|item| item[key].as_str().unwrap_or_default().to_owned())
                .collect()
        })
    };
    let path = lease.to_string();
    let vera = page(&app, &office, &office.vera, &path).await;
    assert_eq!(names(&vera, "types", "name"), None);
    assert_eq!(names(&vera, "targets", "path"), None);

    // Its own type stays on offer though retired; another retired one, or
    // company B's, does not.
    let jose = page(&app, &office, &office.jose, &path).await;
    let types = names(&jose, "types", "name").expect("types");
    assert!(types.contains(&"Drawing".to_owned()), "{types:?}");
    assert!(!types.contains(&"Blueprint".to_owned()), "{types:?}");
    assert_eq!(names(&jose, "targets", "path"), None);

    let pia = page(&app, &office, &office.pia, &path).await;
    assert_eq!(
        names(&pia, "targets", "path"),
        Some(vec!["General".to_owned()])
    );

    // Someone who contributes and trashes their own Draft comes back here.
    let own = fixtures::version(a, lease, office.jose.id).await?;
    app.post(format!("/versions/{own}/trash"))
        .acting_as(&office.jose)
        .with_session(in_a(&office))
        .await
        .assert_redirect_to(format!("/documents/{lease}"));
    let left = page(&app, &office, &office.jose, &path).await;
    left.assert_dont_see(&own.to_string());
    left.assert_see(&draft.to_string());
    let trashed = entry(&left, "version.trashed");
    assert_eq!(trashed["did"], json!("moved v3 to Trash"));
    Ok(())
}

/// W9.2 (D-039, D-166): a Draft is out of date once another Version than the
/// one it was based on, or none, is the Official.
#[laravel::test]
async fn a_draft_says_when_the_official_changed(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let maria = office.pair.both.id;
    fixtures::grant_person(a, office.contracts, office.vera.id, "view").await?;
    let (lease, first, second) = lease(&office);
    // (number, based on, out of date), the newest first.
    let rows = async || {
        let page = page(&app, &office, &office.jose, &lease.to_string()).await;
        let versions = prop(&page, "versions");
        let all = versions["all"].as_array().expect("every Version");
        all.iter()
            .map(|v| json!([v["number"], v["based_on"], v["out_of_date"]]))
            .collect::<Value>()
    };
    fixtures::version(a, lease, office.jose.id).await?;
    assert_eq!(
        rows().await,
        json!([[3, 1, false], [2, 1, false], [1, null, false]])
    );

    // v2 becomes Official: v3 lacks what it changed; v2 and v1 are no Drafts.
    versions::mark_official(a, maria, second, None).await?;
    assert_eq!(
        rows().await,
        json!([[3, 1, true], [2, 1, false], [1, null, false]])
    );
    let vera = page(&app, &office, &office.vera, &lease.to_string()).await;
    vera.assert_dont_see("out_of_date");

    // With no Official left it is still not the one v3 was based on.
    versions::withdraw(a, maria, second, "Wrong page", None).await?;
    assert_eq!(rows().await[0], json!([3, 1, true]));
    // v1 Official again: v3 is based on it, so nothing is missing.
    versions::mark_official(a, maria, first, None).await?;
    assert_eq!(rows().await[0], json!([3, 1, false]));

    // Added before there was any Official.
    let permit = fixtures::document(a, "Permit", maria).await?;
    fixtures::file(a, permit, office.contracts).await?;
    fixtures::version(a, permit, maria).await?;
    let later = fixtures::version(a, permit, maria).await?;
    let first_of = async || {
        let page = page(&app, &office, &office.jose, &permit.to_string()).await;
        prop(&page, "versions")["all"][1]["out_of_date"].clone()
    };
    assert_eq!(first_of().await, json!(false));
    versions::mark_official(a, maria, later, None).await?;
    assert_eq!(first_of().await, json!(true));
    Ok(())
}
