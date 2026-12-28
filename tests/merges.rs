//! Merging duplicates (W14.13, F14.27, D-225): two Contacts or two Projects
//! that are one and the same are shown and found as the one that was kept,
//! and nothing of the other moves, so that undoing gives both back what was
//! theirs.

mod support;

use app::merges::{CHOOSE, THE_SAME};
use app::models::User;
use app::testing::{fixtures, reentered};
use app::{personal_data, tenancy};
use laravel::db;
use laravel::str::{self, Ulid};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::folders::{Office, in_a, logged, office, refused};

async fn get(app: &Application, office: &Office, user: &User, uri: &str) -> TestResponse {
    app.get(uri)
        .acting_as(user)
        .with_session(in_a(office))
        .await
}

async fn send(
    app: &Application,
    office: &Office,
    user: &User,
    uri: &str,
    body: &Value,
) -> TestResponse {
    app.post(uri)
        .acting_as(user)
        .with_session(in_a(office))
        .json(body)
        .await
}

fn prop(page: &TestResponse, name: &str) -> Value {
    page.assert_ok();
    page.assert_inertia()
        .prop(name)
        .cloned()
        .unwrap_or(Value::Null)
}

/// The values of `field` in `list`.
fn each<'a>(list: &'a Value, field: &str) -> Vec<&'a str> {
    let list = list.as_array().expect("a list");
    list.iter().filter_map(|one| one[field].as_str()).collect()
}

/// Merge `duplicate` into `kept`, as an admin does on its page.
async fn merge(
    app: &Application,
    office: &Office,
    to: &str,
    kept: Ulid,
    duplicate: impl ToString,
) -> TestResponse {
    let body = json!({ "duplicate": duplicate.to_string() });
    let admin = &office.pair.both;
    send(app, office, admin, &format!("/{to}/{kept}/merge"), &body).await
}

async fn undo(
    app: &Application,
    office: &Office,
    to: &str,
    kept: Ulid,
    merged: Ulid,
) -> TestResponse {
    let uri = format!("/{to}/{kept}/merged/{merged}/undo");
    send(app, office, &office.pair.both, &uri, &json!({})).await
}

/// A Document in `folder` with an Official Version.
async fn official(office: &Office, folder: Ulid, title: &str) -> laravel::Result<Ulid> {
    let (a, jose) = (office.pair.a.company, office.jose.id);
    let document = fixtures::document(a, title, jose).await?;
    fixtures::file(a, document, folder).await?;
    let version = fixtures::version(a, document, jose).await?;
    fixtures::state(a, version, "official").await?;
    Ok(document)
}

async fn link_type(company: Ulid, name: &str) -> laravel::Result<Ulid> {
    let id: Option<Ulid> =
        db::query!("SELECT id FROM link_types WHERE company_id = {company} AND name = {name}")
            .scalar()
            .await?;
    Ok(id.expect("the Link type"))
}

/// Link `document` to `record` as Jose, with the type `name`.
async fn link(
    app: &Application,
    office: &Office,
    document: Ulid,
    (to, record): (&str, Ulid),
    name: &str,
) -> laravel::Result<TestResponse> {
    let link_type = link_type(office.pair.a.company, name).await?;
    let body = json!({ "to": to, "id": record, "link_type": link_type });
    let uri = format!("/documents/{document}/links");
    Ok(send(app, office, &office.jose, &uri, &body).await)
}

/// "Monthly rent" of `record` from this day on.
fn rent(to: &str, record: Ulid, amount: &str, from: &str) -> Value {
    json!({
        "to": to, "id": record, "name": "Monthly rent", "kind": "amount", "value": amount,
        "from": from, "page": "1",
    })
}

/// Two Contacts and two Projects that are twins, each with a Document, a
/// Fact and, for the Contacts, a Project of its own.
struct Twins {
    office: Office,
    meralco: Ulid,
    electric: Ulid,
    tower: Ulid,
    tower_twin: Ulid,
    bill: Ulid,
    contract: Ulid,
    secret: Ulid,
}

async fn twins(app: &Application) -> laravel::Result<Twins> {
    let office = office().await?;
    let (a, jose) = (office.pair.a.company, office.jose.id);
    let meralco = fixtures::contact(a, "Meralco", Some("11122233300000"), jose).await?;
    let electric = fixtures::contact(a, "Manila Electric Co", Some("44455566600000"), jose).await?;
    let tower = fixtures::project(a, "Tower One", Some("T-1"), Some(meralco), jose).await?;
    let tower_twin =
        fixtures::project(a, "Twr 1 fit-out", Some("T-01"), Some(electric), jose).await?;
    let bill = official(&office, office.contracts, "Bill").await?;
    let contract = official(&office, office.contracts, "Supply contract").await?;
    let secret = official(&office, office.personnel, "Settlement").await?;
    for (document, to, record, name) in [
        (bill, "contact", meralco, "About"),
        (contract, "contact", electric, "Contract of"),
        // Both have this one, each the same way.
        (secret, "contact", electric, "About"),
        (secret, "contact", meralco, "About"),
        (bill, "project", tower, "About"),
        (contract, "project", tower_twin, "About"),
    ] {
        link(app, &office, document, (to, record), name)
            .await?
            .assert_redirect();
    }
    for (document, to, record, amount, from) in [
        (bill, "contact", meralco, "50000", "2025-01-01"),
        (contract, "contact", electric, "61000", "2025-06-01"),
        (contract, "project", tower_twin, "7000", "2025-06-01"),
    ] {
        let uri = format!("/documents/{document}/facts");
        send(
            app,
            &office,
            &office.jose,
            &uri,
            &rent(to, record, amount, from),
        )
        .await
        .assert_redirect();
    }
    Ok(Twins {
        office,
        meralco,
        electric,
        tower,
        tower_twin,
        bill,
        contract,
        secret,
    })
}

/// What `user` reads on the page of a Contact or Project, of what is its own
/// and what was merged: its Documents with their Link types, its Projects and
/// its Facts of a day.
async fn reads(app: &Application, office: &Office, user: &User, page: &str) -> Value {
    let shown = get(app, office, user, page).await;
    let documents = prop(&shown, "documents");
    let projects = prop(&shown, "projects");
    let mut titles: Vec<String> = documents["documents"]
        .as_array()
        .expect("a list")
        .iter()
        .map(|one| {
            format!(
                "{}: {}",
                one["title"].as_str().unwrap_or_default(),
                one["link_types"].as_str().unwrap_or_default()
            )
        })
        .collect();
    titles.sort_unstable();
    let facts = prop(
        &get(app, office, user, &format!("{page}/facts?on=2026-01-01")).await,
        "facts",
    );
    let values: Vec<&str> = facts
        .as_array()
        .expect("a list")
        .iter()
        .flat_map(|one| each(&one["then"], "value"))
        .collect();
    json!({
        "documents": titles,
        "total": documents["total"],
        "projects": projects["projects"].as_array().map(|_| each(&projects["projects"], "name")),
        "facts": values,
        "merged": each(&prop(&shown, "merged"), "name"),
    })
}

/// Every row of the company that a merge could touch, but for how often and
/// when it changed.
async fn rows(company: Ulid) -> laravel::Result<Value> {
    let rows: Option<Value> = db::query!(
        "SELECT json_build_array(
             (SELECT json_agg(to_jsonb(c) - 'updated_at' - 'revision' ORDER BY id) FROM contacts c WHERE company_id = {company}),
             (SELECT json_agg(to_jsonb(p) - 'updated_at' - 'revision' ORDER BY id) FROM projects p WHERE company_id = {company}),
             (SELECT json_agg(l ORDER BY id) FROM document_links l WHERE company_id = {company}),
             (SELECT json_agg(f ORDER BY id) FROM facts f WHERE company_id = {company}),
             (SELECT json_agg(s ORDER BY fact_id, version_id) FROM fact_sources s WHERE company_id = {company}))"
    )
    .scalar()
    .await?;
    Ok(rows.expect("rows"))
}

#[laravel::test]
async fn two_that_were_merged_are_shown_and_found_as_one(app: Application) -> laravel::Result<()> {
    let twins = twins(&app).await?;
    let (office, jose) = (&twins.office, &twins.office.jose);
    let (kept, gone) = (twins.meralco, twins.electric);
    merge(&app, office, "contacts", kept, gone)
        .await
        .assert_redirect_to(format!("/contacts/{kept}"));
    merge(&app, office, "projects", twins.tower, twins.tower_twin)
        .await
        .assert_redirect_to(format!("/projects/{}", twins.tower));

    let page = format!("/contacts/{kept}");
    assert_eq!(
        reads(&app, office, jose, &page).await,
        json!({
            "documents": ["Bill: About", "Settlement: About", "Supply contract: Contract of"],
            "total": 3,
            "projects": ["Tower One"],
            "facts": ["50000.00", "61000.00"],
            "merged": ["Manila Electric Co"],
        })
    );
    // Whoever cannot open one learns of it no more than before.
    assert_eq!(
        reads(&app, office, &office.pia, &page).await["documents"],
        json!(["Bill: About", "Supply contract: Contract of"])
    );
    assert_eq!(
        reads(&app, office, jose, &format!("/projects/{}", twins.tower)).await,
        json!({
            "documents": ["Bill: About", "Supply contract: About"],
            "total": 2,
            "projects": null,
            "facts": ["7000.00"],
            "merged": ["Twr 1 fit-out"],
        })
    );

    // An address of the other leads there.
    for (from, there) in [
        (format!("/contacts/{gone}"), page.clone()),
        (format!("/contacts/{gone}/facts"), format!("{page}/facts")),
        (
            format!("/projects/{}", twins.tower_twin),
            format!("/projects/{}", twins.tower),
        ),
        (
            format!("/projects/{}/facts", twins.tower_twin),
            format!("/projects/{}/facts", twins.tower),
        ),
    ] {
        get(&app, office, jose, &from)
            .await
            .assert_redirect_to(there);
    }

    // It is in no list, and its name, its code and its Contact's name find
    // the one that was kept.
    for (uri, names) in [
        ("/contacts?q=me", vec!["Meralco"]),
        ("/contacts?q=manila%20electric", vec!["Meralco"]),
        ("/projects?q=twr", vec!["Tower One"]),
        ("/projects?q=T-01", vec!["Tower One"]),
        ("/projects?q=meralco", vec!["Tower One"]),
    ] {
        let kind = uri[1..].split('?').next().expect("a list");
        let panel = prop(&get(&app, office, jose, uri).await, "panel");
        assert_eq!(each(&panel[kind], "name"), names, "{uri}");
    }
    for uri in ["/contacts/find?q=manila%20electric", "/projects/find?q=twr"] {
        assert_eq!(get(&app, office, jose, uri).await.json(), json!([]));
    }
    let admin = &office.pair.both;
    for (uri, list) in [
        ("/contacts/deleted", "contacts"),
        ("/projects/deleted", "projects"),
    ] {
        let deleted = prop(&get(&app, office, admin, uri).await, list);
        let names = each(&deleted, "name");
        assert!(
            !names.contains(&"Manila Electric Co") && !names.contains(&"Twr 1 fit-out"),
            "{names:?}"
        );
    }

    // On a Document it is the one that was kept, once.
    let contract = get(
        &app,
        office,
        jose,
        &format!("/documents/{}", twins.contract),
    )
    .await;
    let links = prop(&contract, "links");
    assert_eq!(each(&links, "name"), ["Tower One", "Meralco"]);
    assert_eq!(links[1]["record_id"], json!(kept));
    assert_eq!(links[1]["deleted_at"], Value::Null);
    let facts = prop(&contract, "facts")["facts"].clone();
    assert_eq!(facts[0]["about"]["name"], "Meralco");
    assert_eq!(facts[0]["about"]["id"], json!(kept));
    assert_eq!(facts[0]["about"]["deleted"], false);
    assert_eq!(facts[1]["about"]["name"], "Tower One");
    assert_eq!(facts[1]["about"]["id"], json!(twins.tower));
    assert_eq!(facts[1]["about"]["deleted"], false);
    let secret = get(&app, office, jose, &format!("/documents/{}", twins.secret)).await;
    assert_eq!(each(&prop(&secret, "links"), "name"), ["Meralco"]);

    // Search takes either for both.
    for contact in [kept, gone] {
        let body = json!({ "contact": contact });
        let found = send(&app, office, jose, "/search", &body).await;
        assert_eq!(prop(&found, "answer")["total"], 3);
        assert_eq!(prop(&found, "contact"), "Meralco");
    }
    for project in [twins.tower, twins.tower_twin] {
        let body = json!({ "project": project });
        let found = send(&app, office, jose, "/search", &body).await;
        assert_eq!(prop(&found, "answer")["total"], 2);
        assert_eq!(prop(&found, "project"), "Tower One");
    }

    // Said in the history of the one that was kept, by names alone.
    let told = prop(&get(&app, office, jose, &page).await, "activity");
    assert_eq!(
        told["entries"][0]["did"],
        "merged “Manila Electric Co” into it, as a duplicate"
    );
    let entries = logged(office.pair.a.company, "contact.merged").await?;
    assert_eq!(entries, [(kept, admin.id, json!({ "other_id": gone }))]);
    let activity = get(&app, office, admin, "/activity").await;
    assert!(
        activity
            .text()
            .contains("merged “Manila Electric Co” into it")
    );
    assert!(activity.text().contains("merged “Twr 1 fit-out” into it"));
    Ok(())
}

#[laravel::test]
async fn undoing_a_merge_gives_both_back_their_own(app: Application) -> laravel::Result<()> {
    let twins = twins(&app).await?;
    let (office, jose) = (&twins.office, &twins.office.jose);
    let a = office.pair.a.company;
    let pages = [
        format!("/contacts/{}", twins.meralco),
        format!("/contacts/{}", twins.electric),
        format!("/projects/{}", twins.tower),
        format!("/projects/{}", twins.tower_twin),
    ];
    let before = rows(a).await?;
    let mut read = Vec::new();
    for page in &pages {
        read.push(reads(&app, office, jose, page).await);
    }
    for (to, kept, gone) in [
        ("contacts", twins.meralco, twins.electric),
        ("projects", twins.tower, twins.tower_twin),
    ] {
        merge(&app, office, to, kept, gone).await.assert_redirect();
        assert_ne!(rows(a).await?, before);
        undo(&app, office, to, kept, gone)
            .await
            .assert_redirect_to(format!("/{to}/{kept}"));
        assert_eq!(rows(a).await?, before);
        // Once only.
        undo(&app, office, to, kept, gone).await.assert_not_found();
    }
    for (page, read) in pages.iter().zip(read) {
        assert_eq!(reads(&app, office, jose, page).await, read, "{page}");
    }
    let told = prop(&get(&app, office, jose, &pages[2]).await, "activity");
    assert_eq!(
        told["entries"][0]["did"],
        "undid that “Twr 1 fit-out” was merged into it"
    );
    Ok(())
}

#[laravel::test]
async fn what_changes_after_a_merge_stays_with_the_one_it_was_said_of(
    app: Application,
) -> laravel::Result<()> {
    let twins = twins(&app).await?;
    let (office, jose) = (&twins.office, &twins.office.jose);
    let (a, kept, gone) = (office.pair.a.company, twins.meralco, twins.electric);
    // Of the two, only the other says a deposit.
    let deposit = |amount: &str, from: &str, earlier: Value| {
        json!({
            "to": "contact", "id": kept, "name": "Deposit", "kind": "amount", "value": amount,
            "from": from, "page": "1", "earlier": earlier,
        })
    };
    let mut first = deposit("100", "2025-01-01", Value::Null);
    first["id"] = json!(gone);
    let uri = format!("/documents/{}/facts", twins.contract);
    send(&app, office, jose, &uri, &first)
        .await
        .assert_redirect();
    merge(&app, office, "contacts", kept, gone)
        .await
        .assert_redirect();

    // What stands of either is asked about.
    send(
        &app,
        office,
        jose,
        &uri,
        &deposit("120", "2026-01-01", Value::Null),
    )
    .await
    .assert_invalid_messages(&[(
        "earlier",
        "It says already: PHP 100.00 from Jan 1, 2025. Say what is right.",
    )]);
    // It changed, then was wrong: both go on with the one it was said of.
    for (amount, from, earlier) in [
        ("120", "2026-01-01", "changed"),
        ("130", "2026-01-01", "wrong"),
    ] {
        let body = deposit(amount, from, json!(earlier));
        send(&app, office, jose, &uri, &body)
            .await
            .assert_redirect();
    }
    // So does what is changed on the Document's page.
    let rent_of_the_other: Option<Ulid> = db::query!(
        "SELECT id FROM facts WHERE contact_id = {gone} AND name = 'Monthly rent' AND held_until IS NULL"
    )
    .scalar()
    .await?;
    let id = rent_of_the_other.expect("the Fact");
    send(
        &app,
        office,
        jose,
        &format!("{uri}/{id}/end"),
        &json!({ "until": "2026-06-30" }),
    )
    .await
    .assert_redirect();
    // Two that both say a rent: a new one belongs to the one that was kept.
    let bill = format!("/documents/{}/facts", twins.bill);
    let mut newer = rent("contact", kept, "70000", "2026-03-01");
    newer["earlier"] = json!("changed");
    send(&app, office, jose, &bill, &newer)
        .await
        .assert_redirect();

    let of_which: Option<Ulid> =
        db::query!("SELECT contact_id FROM facts WHERE company_id = {a} AND amount_value = 70000")
            .scalar()
            .await?;
    assert_eq!(of_which, Some(kept));

    // Said once more in the same words, whoever it was said of first.
    let mut same = deposit("130", "2026-01-01", Value::Null);
    same["id"] = json!(kept);
    send(&app, office, jose, &bill, &same)
        .await
        .assert_redirect();

    // Linked the same way through the other, it is linked already, and the
    // Link of either goes with the other's.
    link(
        &app,
        office,
        twins.contract,
        ("contact", kept),
        "Contract of",
    )
    .await?
    .assert_invalid(&["id"]);
    link(&app, office, twins.secret, ("contact", kept), "Contract of")
        .await?
        .assert_redirect();
    let secret = format!("/documents/{}", twins.secret);
    let links = prop(&get(&app, office, jose, &secret).await, "links");
    let link = links[0]["id"].as_str().expect("the Link").to_owned();
    app.delete(format!("{secret}/links/{link}"))
        .acting_as(jose)
        .with_session(in_a(office))
        .await
        .assert_redirect();
    let left: Option<i64> =
        db::query!("SELECT count(*) FROM document_links WHERE document_id = {twins.secret}")
            .scalar()
            .await?;
    assert_eq!(left, Some(1), "the one of another type stays");

    // A Project whose Contact nobody changed keeps its own.
    let uri = format!("/projects/{}", twins.tower_twin);
    let project = prop(&get(&app, office, jose, &uri).await, "project");
    assert_eq!(project["contact"], "Meralco");
    assert_eq!(project["contact_id"], json!(kept));
    assert_eq!(project["contact_deleted"], false);
    let save = |name: &str, contact: Ulid, revision: i64| json!({ "revision": revision, "name": name, "code": "T-01", "contact": contact, "status": "active" });
    let revision = project["revision"].as_i64().expect("a number");
    send(&app, office, jose, &uri, &save("Twr 1", kept, revision))
        .await
        .assert_redirect();
    let contact_of = async |project: Ulid| -> laravel::Result<Option<Ulid>> {
        db::query!("SELECT contact_id FROM projects WHERE id = {project}")
            .scalar()
            .await
    };
    assert_eq!(contact_of(twins.tower_twin).await?, Some(gone));
    let changed = logged(a, "project.changed").await?;
    assert_eq!(
        changed[0].2["new"],
        json!({ "name": "Twr 1" }),
        "no change of the Contact"
    );

    undo(&app, office, "contacts", kept, gone)
        .await
        .assert_redirect();
    let of = async |contact: Ulid| {
        reads(&app, office, jose, &format!("/contacts/{contact}")).await["facts"].clone()
    };
    assert_eq!(of(gone).await, json!(["130.00", "61000.00"]));
    assert_eq!(of(kept).await, json!(["50000.00"]));
    let project = prop(&get(&app, office, jose, &uri).await, "project");
    assert_eq!(project["contact"], "Manila Electric Co");
    Ok(())
}

#[laravel::test]
async fn a_form_opened_before_the_merge_still_fits(app: Application) -> laravel::Result<()> {
    let twins = twins(&app).await?;
    let (office, jose) = (&twins.office, &twins.office.jose);
    let (a, kept, gone) = (office.pair.a.company, twins.meralco, twins.electric);
    merge(&app, office, "contacts", kept, gone)
        .await
        .assert_redirect();
    let fresh = official(office, office.contracts, "Fresh").await?;
    link(&app, office, fresh, ("contact", gone), "About")
        .await?
        .assert_redirect();
    let mut fact = rent("contact", gone, "1", "2020-01-01");
    fact["until"] = json!("2020-12-31");
    send(
        &app,
        office,
        jose,
        &format!("/documents/{fresh}/facts"),
        &fact,
    )
    .await
    .assert_redirect();
    let project = json!({ "name": "New line", "contact": gone, "status": "active" });
    send(&app, office, jose, "/projects", &project)
        .await
        .assert_redirect();
    // By the name and Contact of one there is, whichever is chosen.
    let again = json!({ "name": "twr 1 fit-out", "contact": kept, "status": "active" });
    send(&app, office, jose, "/projects", &again)
        .await
        .assert_invalid_messages(&[(
            "already_there",
            "“Twr 1 fit-out” is already there for Meralco.",
        )]);

    let theirs: Option<i64> = db::query!(
        "SELECT (SELECT count(*) FROM document_links WHERE document_id = {fresh} AND contact_id = {kept})
              + (SELECT count(*) FROM facts WHERE contact_id = {kept} AND amount_value = 1)
              + (SELECT count(*) FROM projects WHERE company_id = {a} AND name = 'New line' AND contact_id = {kept})"
    )
    .scalar()
    .await?;
    assert_eq!(theirs, Some(3));
    // Its Projects are listed for whichever of the two is asked.
    for contact in [kept, gone] {
        let uri = format!("/projects?status=all&contact={contact}");
        let panel = prop(&get(&app, office, jose, &uri).await, "panel");
        assert_eq!(
            each(&panel["projects"], "name"),
            ["New line", "Tower One", "Twr 1 fit-out"]
        );
        assert_eq!(panel["contact"], "Meralco");
    }
    Ok(())
}

#[laravel::test]
async fn a_new_contact_is_compared_with_what_was_merged_too(
    app: Application,
) -> laravel::Result<()> {
    let twins = twins(&app).await?;
    let (office, jose) = (&twins.office, &twins.office.jose);
    merge(&app, office, "contacts", twins.meralco, twins.electric)
        .await
        .assert_redirect();
    let add =
        |name: &str, tin: Option<&str>| json!({ "name": name, "kind": "organisation", "tin": tin });
    for (body, warning) in [
        (
            add("manila electric co", None),
            "There is already a Contact “Meralco”.",
        ),
        (
            add("Another", Some("444-555-666-000")),
            "The Contact “Meralco” already has this TIN.",
        ),
    ] {
        send(&app, office, jose, "/contacts", &body)
            .await
            .assert_invalid_messages(&[("already_there", warning)]);
    }
    // Its own duplicate is no surprise to the one that was kept.
    let mut renamed = add("Manila Electric Co", Some("111-222-333-000"));
    renamed["revision"] = json!(1);
    send(
        &app,
        office,
        jose,
        &format!("/contacts/{}", twins.meralco),
        &renamed,
    )
    .await
    .assert_redirect();
    Ok(())
}

#[laravel::test]
async fn only_an_admin_merges_and_only_what_fits(app: Application) -> laravel::Result<()> {
    let twins = twins(&app).await?;
    let (office, jose) = (&twins.office, &twins.office.jose);
    let (a, kept, gone) = (office.pair.a.company, twins.meralco, twins.electric);
    let before = rows(a).await?;
    let body = json!({ "duplicate": gone });
    for (user, times) in [(jose, 1), (&office.vera, 2)] {
        send(
            &app,
            office,
            user,
            &format!("/contacts/{kept}/merge"),
            &body,
        )
        .await
        .assert_forbidden();
        assert_eq!(refused("ability:admin").await?.len(), times);
    }
    let theirs = office.pair.b.contacts[0];
    let deleted = office.pair.a.contacts[1];
    for duplicate in [
        theirs.to_string(),
        deleted.to_string(),
        twins.tower.to_string(),
        str::ulid().to_string(),
        "Manila Electric Co".to_owned(),
        String::new(),
    ] {
        merge(&app, office, "contacts", kept, &duplicate)
            .await
            .assert_invalid_messages(&[("duplicate", CHOOSE)]);
    }
    merge(&app, office, "contacts", kept, kept)
        .await
        .assert_invalid_messages(&[("duplicate", THE_SAME)]);
    for there in [theirs, deleted, twins.tower] {
        merge(&app, office, "contacts", there, gone)
            .await
            .assert_not_found();
    }
    assert_eq!(rows(a).await?, before);

    // One that others were merged into stays, and so does one that was
    // merged: nobody follows two pointers.
    merge(&app, office, "contacts", kept, gone)
        .await
        .assert_redirect();
    let third = fixtures::contact(a, "MERALCO Inc", None, jose.id).await?;
    merge(&app, office, "contacts", third, kept)
        .await
        .assert_invalid_messages(&[(
            "duplicate",
            "Others were merged into “Meralco”. Undo that on its page first, or keep “Meralco” and merge this one into it.",
        )]);
    merge(&app, office, "contacts", third, gone)
        .await
        .assert_invalid_messages(&[("duplicate", CHOOSE)]);
    merge(&app, office, "contacts", gone, third)
        .await
        .assert_not_found();
    merge(&app, office, "contacts", kept, third)
        .await
        .assert_redirect();
    let page = get(&app, office, jose, &format!("/contacts/{kept}")).await;
    assert_eq!(
        each(&prop(&page, "merged"), "name"),
        ["Manila Electric Co", "MERALCO Inc"]
    );

    // It comes back by undoing alone, from the one it is merged into, by an
    // admin.
    let uri = format!("/contacts/{kept}/merged/{gone}/undo");
    send(&app, office, jose, &uri, &json!({}))
        .await
        .assert_forbidden();
    undo(&app, office, "contacts", third, gone)
        .await
        .assert_not_found();
    undo(&app, office, "projects", kept, gone)
        .await
        .assert_not_found();
    let admin = &office.pair.both;
    for uri in [
        format!("/contacts/{gone}/restore"),
        format!("/projects/{}/restore", twins.tower_twin),
    ] {
        merge(&app, office, "projects", twins.tower, twins.tower_twin).await;
        send(&app, office, admin, &uri, &json!({}))
            .await
            .assert_not_found();
    }
    Ok(())
}

#[laravel::test]
async fn a_project_comes_back_once_its_code_is_free(app: Application) -> laravel::Result<()> {
    let twins = twins(&app).await?;
    let (office, jose) = (&twins.office, &twins.office.jose);
    let (kept, gone) = (twins.tower, twins.tower_twin);
    merge(&app, office, "projects", kept, gone)
        .await
        .assert_redirect();
    let save = |code: &str, revision: i32| json!({ "revision": revision, "name": "Tower One", "code": code, "contact": twins.meralco, "status": "active" });
    let uri = format!("/projects/{kept}");
    send(&app, office, jose, &uri, &save("t-01", 1))
        .await
        .assert_redirect();
    undo(&app, office, "projects", kept, gone)
        .await
        .assert_invalid_messages(&[(
            "merged",
            "“Tower One” has the code T-01 now. Change that first, then undo the merge.",
        )]);
    send(&app, office, jose, &uri, &save("T-1", 2))
        .await
        .assert_redirect();
    undo(&app, office, "projects", kept, gone)
        .await
        .assert_redirect();
    Ok(())
}

#[laravel::test]
async fn what_was_recorded_of_a_duplicate_is_read_beside_the_one_kept(
    app: Application,
) -> laravel::Result<()> {
    let twins = twins(&app).await?;
    let office = &twins.office;
    let (a, kept) = (office.pair.a.company, twins.meralco);
    let person = fixtures::contact(a, "Ana Cruz", Some("12312312300000"), office.jose.id).await?;
    db::query!(
        "UPDATE contacts SET kind = 'person', address = '12 Mabini St', phone = '0917' WHERE id = {person}"
    )
    .update()
    .await?;
    db::query!("DELETE FROM contact_people WHERE contact_id = {person}")
        .delete()
        .await?;
    let ben = str::ulid();
    db::query!(
        "INSERT INTO contact_people (company_id, id, contact_id, place, name, job)
         VALUES ({a}, {ben}, {person}, 1, 'Ben', 'Clerk')"
    )
    .insert()
    .await?;
    merge(&app, office, "contacts", kept, person)
        .await
        .assert_redirect();
    let details = async |user: &User, page: &str| {
        prop(&get(&app, office, user, page).await, "merged")[0]["details"].clone()
    };
    let line = |label: &str, value: &str| json!({ "label": label, "value": value });
    let page = format!("/contacts/{kept}");
    let rest = [
        line("Address", "12 Mabini St"),
        line("Phone", "0917"),
        line("Contact persons", "Ben, Clerk"),
    ];
    let tin = line("TIN", "123-123-123-00000");
    assert_eq!(
        details(&office.jose, &page).await,
        json!([tin, rest[0], rest[1], rest[2]])
    );
    // A person's TIN is for those who may change Contacts (D-163).
    let seen = get(&app, office, &office.vera, &page).await;
    assert_eq!(prop(&seen, "merged")[0]["details"], json!(rest));
    assert!(!seen.text().contains("123-123-123"));

    db::query!("UPDATE projects SET starts_on = '2025-02-03' WHERE id = {twins.tower_twin}")
        .update()
        .await?;
    merge(&app, office, "projects", twins.tower, twins.tower_twin)
        .await
        .assert_redirect();
    assert_eq!(
        details(&office.jose, &format!("/projects/{}", twins.tower)).await,
        json!([
            line("Code", "T-01"),
            line("Status", "Active"),
            line("Main Contact", "Manila Electric Co"),
            line("Start date", "Feb 3, 2025"),
        ])
    );
    Ok(())
}

#[laravel::test]
async fn a_report_on_a_person_goes_by_what_was_merged(app: Application) -> laravel::Result<()> {
    let twins = twins(&app).await?;
    let office = &twins.office;
    let (a, admin) = (office.pair.a.company, &office.pair.both);
    let kept = fixtures::contact(a, "Ana Cruz", None, admin.id).await?;
    let gone = fixtures::contact(a, "A. dela Cruz-Reyes", None, admin.id).await?;
    let fact = fixtures::fact(a, twins.bill, gone, "Tenant of 3B", admin.id).await?;
    merge(&app, office, "contacts", kept, gone)
        .await
        .assert_redirect();
    let found = async |name: &str| {
        let page = app
            .post("/personal-data")
            .acting_as(admin)
            .with_session(json!({
                "company_id": a.to_string(),
                "reentry.confirmed_at": laravel::now().timestamp().as_second(),
            }))
            .json(json!({ "names": name }))
            .await;
        prop(&page, "found")
    };
    for name in ["Ana Cruz", "dela Cruz-Reyes"] {
        let found = found(name).await;
        assert_eq!(
            each(&found["contacts"], "name"),
            ["A. dela Cruz-Reyes", "Ana Cruz"],
            "{name}"
        );
        assert_eq!(each(&found["facts"], "id"), [fact.to_string()], "{name}");
    }

    // The duplicate is off the list already, so it can be erased. Then
    // nothing of it is said on the page, and no undoing brings it back.
    personal_data::erase_contact(&reentered(), a, admin.id, gone).await?;
    let page = get(&app, office, admin, &format!("/contacts/{kept}")).await;
    assert_eq!(prop(&page, "merged"), json!([]));
    undo(&app, office, "contacts", kept, gone)
        .await
        .assert_not_found();
    let uri = "/contacts?q=erased";
    let panel = prop(&get(&app, office, admin, uri).await, "panel");
    assert_eq!(panel["contacts"], json!([]));
    Ok(())
}

/// Run one statement as the app's role in `company`.
async fn as_app(company: Ulid, sql: String) -> laravel::Result<()> {
    tenancy::within(company, async |tx| {
        tx.query(db::AssertSqlSafe(sql))
            .unprepared()
            .await
            .map(|_| ())
    })
    .await
}

#[laravel::test]
async fn the_database_keeps_a_merge_one_step_deep(_app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, jose) = (office.pair.a.company, office.jose.id);
    let mut both = Vec::new();
    for table in ["contacts", "projects"] {
        let mut ids = Vec::new();
        for name in ["One", "Two", "Three"] {
            ids.push(if table == "contacts" {
                fixtures::contact(a, name, None, jose).await?
            } else {
                fixtures::project(a, name, None, None, jose).await?
            });
        }
        both.push((
            table,
            ids,
            if table == "contacts" {
                office.pair.b.contacts[0]
            } else {
                office.pair.b.projects[0]
            },
        ));
    }
    for (table, ids, theirs) in both {
        let merged = |id: Ulid, into: Ulid| {
            format!(
                "UPDATE {table} SET merged_into = '{into}', deleted_at = now(), deleted_by = {jose} WHERE id = '{id}'"
            )
        };
        let (one, two, three) = (ids[0], ids[1], ids[2]);
        as_app(a, merged(two, one)).await?;
        let reference = format!("{table}_merged_into_one_that_stands");
        for (sql, refusal) in [
            // Into one that is merged, one that others were merged into,
            // itself and another company's.
            (merged(three, two), reference.as_str()),
            (merged(one, three), &reference),
            (merged(three, three), &reference),
            (merged(three, theirs), &reference),
            (
                format!("UPDATE {table} SET merged_into = '{one}' WHERE id = '{three}'"),
                &format!("{table}_merged_is_off_the_list"),
            ),
            (
                format!(
                    "UPDATE {table} SET deleted_at = NULL, deleted_by = NULL WHERE id = '{two}'"
                ),
                &format!("{table}_merged_is_off_the_list"),
            ),
        ] {
            let refused = as_app(a, sql.clone()).await.expect_err(&sql).to_string();
            assert!(refused.contains(refusal), "{sql}: {refused}");
        }
    }
    Ok(())
}
