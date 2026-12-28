//! W11.2 (D-073, D-235, F11.2): legal hold, through the app's routes, in a
//! look-alike pair of companies. Who places one and who learns of it, what
//! it reaches at once and later, that nobody deletes or erases what is on
//! one, an admin included and whatever the app would ask of the database,
//! and what comes free once it is released. That storage refuses too is in
//! `tests/storage.rs`.

mod support;

use std::collections::BTreeMap;

use app::activity::{self, Event, Reader};
use app::details::Change;
use app::holds::{self, ASK_AN_ADMIN, CHOOSE, ERASES_NOTHING, NAME_TAKEN, ON_IT_ALREADY};
use app::jobs::HoldFiles;
use app::ledger::Item;
use app::models::User;
use app::testing::{fixtures, reentered};
use app::trash::{self, Again, Category};
use app::{abilities, personal_data, tenancy};
use laravel::db;
use laravel::queue;
use laravel::str::{self, Ulid};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Map, Value, json};
use support::folders::{Office, in_a, logged, office, refused};
use support::trash::{filed, trash_document, trash_version};

const CASE: &str = "Cruz case";
const WHY: &str = "The Cruz family sued us";
const KEPT: &str = "a legal hold keeps this";

/// Working in company A with the password typed a moment ago.
fn typed_in_a(office: &Office) -> Value {
    json!({
        "company_id": office.pair.a.company.to_string(),
        "reentry.confirmed_at": laravel::now().timestamp().as_second(),
    })
}

async fn send(
    app: &Application,
    office: &Office,
    by: &User,
    uri: &str,
    body: &Value,
) -> TestResponse {
    app.post(uri)
        .acting_as(by)
        .with_session(in_a(office))
        .json(body)
        .await
}

/// Ask for a hold named `name` as `by`, on this.
async fn ask(
    app: &Application,
    office: &Office,
    by: &User,
    name: &str,
    (what, id): (&str, Ulid),
) -> TestResponse {
    let body = json!({ "name": name, "reason": WHY, "what": what, "id": id });
    send(app, office, by, "/legal-holds", &body).await
}

/// Place one as the company's admin, and give its id.
async fn place(
    app: &Application,
    office: &Office,
    name: &str,
    on: (&str, Ulid),
) -> laravel::Result<Ulid> {
    ask(app, office, &office.pair.both, name, on)
        .await
        .assert_redirect_to("/legal-holds");
    let a = office.pair.a.company;
    let id: Option<Ulid> =
        db::query!("SELECT id FROM holds WHERE company_id = {a} AND name = {name}")
            .scalar()
            .await?;
    Ok(id.expect("the hold"))
}

async fn release(app: &Application, by: &User, hold: Ulid, session: Value) -> TestResponse {
    app.post(format!("/legal-holds/{hold}/release"))
        .acting_as(by)
        .with_session(session)
        .json(json!({ "reason": "The case is closed" }))
        .await
}

/// The Documents on hold, by title, with the name of the hold.
async fn on_hold(company: Ulid) -> laravel::Result<Vec<(String, String)>> {
    db::query!(
        "SELECT d.title, h.name FROM held_documents x
         JOIN documents d ON d.id = x.document_id JOIN holds h ON h.id = x.hold_id
         WHERE x.company_id = {company} ORDER BY d.title, h.name"
    )
    .select_as()
    .await
}

fn pairs(of: &[(&str, &str)]) -> Vec<(String, String)> {
    of.iter()
        .map(|&(title, hold)| (title.to_owned(), hold.to_owned()))
        .collect()
}

/// Delete `item` (`documents/…` or `versions/…`) for good, as the admin.
async fn delete(app: &Application, office: &Office, item: &str, category: &str) -> TestResponse {
    app.delete(format!("/trash/{item}"))
        .acting_as(&office.pair.both)
        .with_session(typed_in_a(office))
        .form([("category", category), ("reason", "Asked for")])
        .await
}

/// What the database answers the app itself, whatever the app forgot.
async fn as_app(company: Ulid, sql: &str) -> String {
    let done = tenancy::within(company, async |tx| {
        tx.query(db::AssertSqlSafe(sql.to_owned()))
            .unprepared()
            .await?;
        Ok(())
    })
    .await;
    match done {
        Ok(()) => "done".to_owned(),
        Err(error) => format!("{error:#}"),
    }
}

/// The newest entry of `company` for `action`.
async fn entry(company: Ulid, action: &str) -> laravel::Result<Ulid> {
    let id: Option<Ulid> = db::query!(
        "SELECT id FROM activity_log WHERE company_id = {company} AND action = {action} ORDER BY id DESC LIMIT 1"
    )
    .scalar()
    .await?;
    Ok(id.expect("the entry"))
}

async fn is_there(document: Ulid) -> laravel::Result<bool> {
    let there: Option<bool> =
        db::query!("SELECT EXISTS (SELECT 1 FROM documents WHERE id = {document})")
            .scalar()
            .await?;
    Ok(there == Some(true))
}

/// Link `document` to a Contact or a Project, as the app does it.
async fn link(
    company: Ulid,
    document: Ulid,
    (to, record): (&str, Ulid),
    by: i64,
) -> laravel::Result<()> {
    let id = str::ulid();
    let done = as_app(
        company,
        &format!(
            "INSERT INTO document_links (company_id, id, document_id, type_id, {to}_id, created_by)
             SELECT '{company}', '{id}', '{document}', id, '{record}', {by} FROM link_types WHERE name = 'About'"
        ),
    )
    .await;
    assert_eq!(done, "done");
    Ok(())
}

/// Each hold in the way is named, so that an admin knows all there is to
/// release.
#[laravel::test]
async fn every_hold_in_the_way_is_named(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, office.pair.both.id);
    let lease = filed(a, office.contracts, "Lease", maria).await?;
    trash_document(a, lease, maria).await?;
    for name in ["Audit", "Boundary", "Cruz case"] {
        fixtures::hold(a, name, "document", lease, maria).await?;
    }
    delete(&app, &office, &format!("documents/{lease}"), "clean_up")
        .await
        .assert_invalid_messages(&[(
            "hold",
            "This is on the legal holds “Audit”, “Boundary” and “Cruz case”, so it can’t be deleted until those are released.",
        )]);
    Ok(())
}

#[laravel::test]
async fn nobody_deletes_what_is_on_hold(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, office.pair.both.id);
    let lease = filed(a, office.contracts, "Lease", maria).await?;
    let draft = fixtures::version(a, lease, maria).await?;
    let hold = place(&app, &office, CASE, ("document", lease)).await?;
    assert_eq!(on_hold(a).await?, pairs(&[("Lease", CASE)]));

    // Trash works as ever, for it and for one Version of it.
    trash_version(a, draft, maria).await?;
    let why = [(
        "hold",
        "This is on the legal hold “Cruz case”, so it can’t be deleted until that hold is released.",
    )];
    for category in ["clean_up", "disposal", "erasure"] {
        delete(&app, &office, &format!("versions/{draft}"), category)
            .await
            .assert_invalid_messages(&why);
    }
    // Nor does the database let the app, had it forgotten to ask.
    let purge = async |kind: &str, item: Ulid, erase: bool| {
        // Noted for the ledger, as every permanent delete is (D-199).
        let id = str::ulid();
        let sql = format!(
            "INSERT INTO deletions_due (company_id, id, kind, item_id, category)
             VALUES ('{a}', '{id}', '{kind}', '{item}', 'erasure');
             SELECT storage_key FROM purge_trashed_{kind}('{item}', {erase})"
        );
        let answer = as_app(a, &sql).await;
        assert!(answer.contains(KEPT), "{kind} {erase}: {answer}");
    };
    for erase in [false, true] {
        purge("version", draft, erase).await;
    }
    send(
        &app,
        &office,
        &office.pair.both,
        &format!("/documents/{lease}/trash"),
        &json!({}),
    )
    .await
    .assert_redirect();
    for category in ["clean_up", "disposal", "erasure"] {
        delete(&app, &office, &format!("documents/{lease}"), category)
            .await
            .assert_invalid_messages(&why);
    }
    for erase in [false, true] {
        purge("document", lease, erase).await;
    }
    for table in ["holds", "hold_items", "held_documents"] {
        let answer = as_app(a, &format!("DELETE FROM {table}")).await;
        assert!(answer.contains("permission denied"), "{table}: {answer}");
    }
    assert!(is_there(lease).await?);

    // Two holds: releasing one leaves the other's.
    let audit = place(&app, &office, "BIR audit", ("folder", office.contracts)).await?;
    release(&app, &office.pair.both, hold, typed_in_a(&office))
        .await
        .assert_redirect_to("/legal-holds");
    delete(&app, &office, &format!("documents/{lease}"), "clean_up")
        .await
        .assert_invalid(&["hold"]);
    release(&app, &office.pair.both, audit, typed_in_a(&office))
        .await
        .assert_redirect_to("/legal-holds");
    assert_eq!(on_hold(a).await?, []);
    delete(&app, &office, &format!("documents/{lease}"), "clean_up")
        .await
        .assert_redirect_to("/trash");
    assert!(!is_there(lease).await?);
    Ok(())
}

#[laravel::test]
async fn a_hold_reaches_what_is_there_and_what_comes(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, office.pair.both.id);
    let top = fixtures::folder(a, None, "Cases", false).await?;
    let inside = fixtures::folder(a, Some(top), "2026", false).await?;
    let elsewhere = fixtures::folder(a, None, "Elsewhere", false).await?;
    let deep = filed(a, inside, "Deep", maria).await?;
    let other = filed(a, elsewhere, "Other", maria).await?;
    let hold = place(&app, &office, CASE, ("folder", top)).await?;
    assert_eq!(on_hold(a).await?, pairs(&[("Deep", CASE)]));

    // What is filed there later.
    let inbox = fixtures::document(a, "Later", maria).await?;
    fixtures::version(a, inbox, maria).await?;
    let sql = format!(
        "UPDATE documents SET folder_id = '{inside}', status = 'filed', filed_at = now(), filed_by = {maria},
            document_type_id = (SELECT id FROM document_types WHERE company_id = '{a}' ORDER BY name LIMIT 1)
         WHERE id = '{inbox}'"
    );
    // The worker files too, with rights of its own (W6.4).
    tenancy::within_for_worker(a, async |tx| {
        tx.query(db::AssertSqlSafe(sql.clone())).unprepared().await
    })
    .await?;
    assert_eq!(on_hold(a).await?, pairs(&[("Deep", CASE), ("Later", CASE)]));
    // What is moved in; and what is moved out stays on hold.
    for (document, folder) in [(other, inside), (deep, elsewhere)] {
        send(
            &app,
            &office,
            &office.pair.both,
            &format!("/documents/{document}/move"),
            &json!({ "folder": folder }),
        )
        .await
        .assert_redirect();
    }
    let all = pairs(&[("Deep", CASE), ("Later", CASE), ("Other", CASE)]);
    assert_eq!(on_hold(a).await?, all);
    // A Folder that is moved in, with what is in it.
    let box_ = fixtures::folder(a, None, "Box", false).await?;
    filed(a, box_, "Boxed", maria).await?;
    let held = abilities::of(a, maria).await?;
    app::folders::move_folder(&reentered(), a, maria, held, box_, Some(inside)).await?;
    assert_eq!(on_hold(a).await?.len(), 4);
    // The Folder a hold is about stays, once it is empty too.
    let empty = fixtures::folder(a, None, "Empty", false).await?;
    send(
        &app,
        &office,
        &office.pair.both,
        &format!("/legal-holds/{hold}/items"),
        &json!({ "what": "folder", "id": empty }),
    )
    .await
    .assert_redirect_to("/legal-holds");
    app.delete(format!("/folders/{empty}"))
        .acting_as(&office.pair.both)
        .with_session(typed_in_a(&office))
        .await
        .assert_invalid_messages(&[("folder", ASK_AN_ADMIN)]);
    let answer = as_app(a, &format!("DELETE FROM folders WHERE id = '{empty}'")).await;
    assert!(answer.contains(KEPT), "{answer}");
    release(&app, &office.pair.both, hold, typed_in_a(&office)).await;
    app.delete(format!("/folders/{empty}"))
        .acting_as(&office.pair.both)
        .with_session(typed_in_a(&office))
        .await
        .assert_redirect_to("/folders");
    Ok(())
}

#[laravel::test]
async fn a_hold_on_a_contact_reaches_all_that_is_linked(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, office.pair.both.id);
    let cruz = fixtures::contact(a, "Ana Cruz", None, maria).await?;
    let twin = fixtures::contact(a, "Anna Cruz", None, maria).await?;
    let third = fixtures::contact(a, "A. Cruz", None, maria).await?;
    let tower = fixtures::project(a, "Tower", None, None, maria).await?;
    let mut documents = Vec::new();
    for title in ["One", "Two", "Three", "Four", "Five"] {
        documents.push(filed(a, office.contracts, title, maria).await?);
    }
    link(a, documents[0], ("contact", cruz), maria).await?;
    link(a, documents[1], ("contact", twin), maria).await?;
    place(&app, &office, CASE, ("contact", cruz)).await?;
    assert_eq!(on_hold(a).await?, pairs(&[("One", CASE)]));

    // A Link added later, and one that is removed again.
    link(a, documents[2], ("contact", cruz), maria).await?;
    let sql = format!(
        "DELETE FROM document_links WHERE document_id = '{}'",
        documents[2]
    );
    assert_eq!(as_app(a, &sql).await, "done");
    assert_eq!(on_hold(a).await?, pairs(&[("One", CASE), ("Three", CASE)]));
    // A duplicate that is merged brings its own (D-225), then and later.
    let body = json!({ "duplicate": twin });
    let uri = format!("/contacts/{cruz}/merge");
    send(&app, &office, &office.pair.both, &uri, &body)
        .await
        .assert_redirect();
    let three = pairs(&[("One", CASE), ("Three", CASE), ("Two", CASE)]);
    assert_eq!(on_hold(a).await?, three);
    link(a, documents[3], ("contact", twin), maria).await?;
    assert_eq!(on_hold(a).await?.len(), 4);
    // Merged away itself, one on hold brings those of the one that is kept.
    let last = fixtures::contact(a, "A. B. Cruz", None, maria).await?;
    place(&app, &office, "Audit", ("contact", last)).await?;
    link(a, documents[4], ("contact", third), maria).await?;
    assert_eq!(on_hold(a).await?.len(), 4);
    let uri = format!("/contacts/{third}/merge");
    let body = json!({ "duplicate": last });
    send(&app, &office, &office.pair.both, &uri, &body)
        .await
        .assert_redirect();
    let held = on_hold(a).await?;
    assert!(held.contains(&("Five".to_owned(), "Audit".to_owned())));
    assert_eq!(held.len(), 5);

    // A Project the same way.
    let plan = filed(a, office.contracts, "Plan", maria).await?;
    link(a, plan, ("project", tower), maria).await?;
    place(&app, &office, "Tower audit", ("project", tower)).await?;
    let audited: Vec<_> = on_hold(a).await?;
    assert!(audited.contains(&("Plan".to_owned(), "Tower audit".to_owned())));
    assert_eq!(audited.len(), 6);
    Ok(())
}

#[laravel::test]
async fn only_admins_place_one_or_learn_of_it(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, &office.pair.both);
    let lease = filed(a, office.contracts, "Lease", office.jose.id).await?;
    let secret = filed(a, office.personnel, "Secret", office.jose.id).await?;
    for by in [&office.jose, &office.vera] {
        app.get("/legal-holds")
            .acting_as(by)
            .with_session(in_a(&office))
            .await
            .assert_forbidden();
        ask(&app, &office, by, CASE, ("document", lease))
            .await
            .assert_forbidden();
    }
    assert_eq!(refused("ability:admin").await?.len(), 4);
    // What the admin cannot open is not there for them.
    for on in [("document", secret), ("folder", office.personnel)] {
        ask(&app, &office, maria, CASE, on).await.assert_not_found();
    }
    // Nor is what the other company has, which looks the same.
    let b = &office.pair.b;
    for on in [
        ("document", b.documents[b.documents.len() - 1]),
        ("folder", b.folders[1]),
    ] {
        ask(&app, &office, maria, CASE, on).await.assert_not_found();
    }
    let theirs = fixtures::contact(b.company, "Ana Cruz", None, maria.id).await?;
    ask(&app, &office, maria, CASE, ("contact", theirs))
        .await
        .assert_invalid_messages(&[("id", CHOOSE)]);
    let gone = fixtures::contact(a, "Ana Cruz", None, maria.id).await?;
    app::contacts::set_deleted(a, maria.id, gone, true).await?;
    ask(&app, &office, maria, CASE, ("contact", gone))
        .await
        .assert_invalid_messages(&[("id", CHOOSE)]);
    let empty = json!({ "name": " ", "reason": "", "what": "folder", "id": "" });
    send(&app, &office, maria, "/legal-holds", &empty)
        .await
        .assert_invalid(&["name", "reason", "id"]);
    queue.assert_pushed_times::<HoldFiles>(0);

    let hold = place(&app, &office, CASE, ("folder", office.contracts)).await?;
    queue.assert_pushed_where::<HoldFiles>(|job| job.company_id == a && !job.again);
    ask(&app, &office, maria, "cruz CASE", ("document", lease))
        .await
        .assert_invalid_messages(&[("name", NAME_TAKEN)]);
    let more = format!("/legal-holds/{hold}/items");
    let same = json!({ "what": "folder", "id": office.contracts });
    send(&app, &office, maria, &more, &same)
        .await
        .assert_invalid_messages(&[("id", ON_IT_ALREADY)]);
    send(&app, &office, &office.jose, &more, &same)
        .await
        .assert_forbidden();
    let about = json!({ "what": "document", "id": lease });
    send(&app, &office, maria, &more, &about)
        .await
        .assert_redirect_to(format!("/documents/{lease}"));

    // The Document's page and Trash say so to an admin alone.
    let holds = async |by: &User| {
        let page = app
            .get(format!("/documents/{lease}"))
            .acting_as(by)
            .with_session(in_a(&office))
            .await;
        page.assert_ok();
        page.assert_inertia().prop("holds").cloned()
    };
    assert_eq!(
        holds(maria).await,
        Some(json!({ "on": [{ "id": hold, "name": CASE }], "others": [] }))
    );
    assert_eq!(holds(&office.jose).await, None);
    fixtures::grant_person(a, office.contracts, office.pia.id, "manage").await?;
    trash_document(a, lease, maria.id).await?;
    for (by, told) in [
        (maria, json!([{ "id": hold, "name": CASE }])),
        (&office.pia, json!([])),
    ] {
        let page = app
            .get("/trash")
            .acting_as(by)
            .with_session(in_a(&office))
            .await;
        page.assert_inertia().equals("items.0.holds", told);
    }

    // Released with a password, a reason, and once.
    release(&app, maria, hold, in_a(&office))
        .await
        .assert_invalid(&["reentry"]);
    app.post(format!("/legal-holds/{hold}/release"))
        .acting_as(maria)
        .with_session(typed_in_a(&office))
        .json(json!({ "reason": " " }))
        .await
        .assert_invalid(&["reason"]);
    release(&app, &office.jose, hold, typed_in_a(&office))
        .await
        .assert_forbidden();
    release(&app, maria, hold, typed_in_a(&office))
        .await
        .assert_redirect_to("/legal-holds");
    for answer in [
        release(&app, maria, hold, typed_in_a(&office)).await,
        send(&app, &office, maria, &more, &about).await,
    ] {
        answer.assert_not_found();
    }
    assert_eq!(
        logged(a, "hold.placed").await?,
        [(
            hold,
            maria.id,
            json!({ "name": CASE, "reason": WHY, "on": "folder", "other_id": office.contracts })
        )]
    );
    assert_eq!(
        logged(a, "hold.extended").await?,
        [(
            hold,
            maria.id,
            json!({ "name": CASE, "on": "document", "other_id": lease })
        )]
    );
    assert_eq!(
        logged(a, "hold.released").await?,
        [(
            hold,
            maria.id,
            json!({ "name": CASE, "reason": "The case is closed" })
        )]
    );
    // The name is free again.
    place(&app, &office, "Another", ("folder", office.contracts)).await?;
    Ok(())
}

/// A hold reaches what its admin cannot open, and the page gives no more
/// than that it may: its count and its names are of what they can open.
#[laravel::test]
async fn the_page_names_only_what_the_admin_can_open(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, &office.pair.both);
    let anna = fixtures::user("Anna Reyes", "anna@delacruz.test").await?;
    fixtures::member(a, anna.id, "Admin").await?;
    let top = fixtures::folder(a, None, "Cases", false).await?;
    let closed = fixtures::folder(a, Some(top), "Closed", true).await?;
    fixtures::grant_person(a, closed, office.jose.id, "manage").await?;
    fixtures::confidential(a, closed).await?;
    fixtures::grant_person(a, closed, anna.id, "manage").await?;
    let open = filed(a, top, "Open", maria.id).await?;
    filed(a, closed, "Hidden", anna.id).await?;
    let hold = place(&app, &office, CASE, ("folder", top)).await?;
    assert_eq!(on_hold(a).await?.len(), 2, "both are on hold");
    // Anna adds what only she can open.
    holds::extend(
        a,
        anna.id,
        hold,
        (holds::What::Folder, Some(&closed.to_string())),
    )
    .await?;
    let read = async |by: &User| {
        let page = app
            .get(format!("/legal-holds?document={open}"))
            .acting_as(by)
            .with_session(in_a(&office))
            .await;
        page.assert_ok();
        let page = page.assert_inertia();
        page.component("legal-holds/Index");
        page.equals("document", json!({ "id": open, "name": "Open" }));
        (
            page.prop("holds.0.documents").cloned(),
            page.prop("holds.0.items").cloned(),
        )
    };
    assert_eq!(
        read(maria).await,
        (
            Some(json!(1)),
            Some(json!([
                { "what": "folder", "id": top, "name": "Cases" },
                { "what": "folder", "id": closed, "name": null },
            ]))
        )
    );
    assert_eq!(
        read(&anna).await,
        (
            Some(json!(2)),
            Some(json!([
                { "what": "folder", "id": top, "name": "Cases" },
                { "what": "folder", "id": closed, "name": "Cases › Closed" },
            ]))
        )
    );
    // Everything else on it is named too: a Document by its title.
    let ang = fixtures::contact(a, "Ang Realty", None, maria.id).await?;
    let unit = fixtures::project(a, "Unit 3B", None, None, maria.id).await?;
    for (what, id) in [
        (holds::What::Document, open),
        (holds::What::Contact, ang),
        (holds::What::Project, unit),
    ] {
        holds::extend(a, maria.id, hold, (what, Some(&id.to_string()))).await?;
    }
    let items = read(maria).await.1.expect("what is on it");
    assert_eq!(
        items.as_array().map(|items| items[2..].to_vec()),
        Some(vec![
            json!({ "what": "document", "id": open, "name": "Open" }),
            json!({ "what": "contact", "id": ang, "name": "Ang Realty" }),
            json!({ "what": "project", "id": unit, "name": "Unit 3B" }),
        ])
    );
    // Nothing of it for a Document that is not theirs to open.
    let b = &office.pair.b;
    let theirs = b.documents[b.documents.len() - 1];
    app.get(format!("/legal-holds?document={theirs}"))
        .acting_as(maria)
        .with_session(in_a(&office))
        .await
        .assert_not_found();
    // The other company has no hold, and its own look-alike is free.
    tenancy::within(b.company, async |tx| {
        let there: Option<i64> = db::query!(tx, "SELECT count(*) FROM holds")
            .scalar()
            .await?;
        assert_eq!(there, Some(0));
        Ok(())
    })
    .await
}

#[laravel::test]
async fn nothing_on_hold_is_erased(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, &office.pair.both);
    let card = json!({ "name": "Ana Cruz", "kind": "person", "client": true, "people": [] });
    send(&app, &office, maria, "/contacts", &card)
        .await
        .assert_redirect();
    let of_contact = entry(a, "contact.added").await?;
    let cruz: Option<Ulid> =
        db::query!("SELECT subject_id FROM activity_log WHERE id = {of_contact}")
            .scalar()
            .await?;
    let cruz = cruz.expect("the Contact");
    let lease = filed(a, office.contracts, "Lease of Ana Cruz", maria.id).await?;
    let version: Option<Ulid> = db::query!("SELECT id FROM versions WHERE document_id = {lease}")
        .scalar()
        .await?;
    fixtures::state(a, version.expect("a Version"), "official").await?;
    let comment = fixtures::comment(a, lease, "Ana Cruz called", maria.id).await?;
    let fact = fixtures::fact(a, lease, cruz, "Ana Cruz", maria.id).await?;
    let change = Change {
        old: Map::from_iter([("title".to_owned(), json!("Lease of Ana Cruz"))]),
        new: Map::from_iter([("title".to_owned(), json!("Lease"))]),
        labels: BTreeMap::new(),
    };
    tenancy::within(a, async |tx| {
        let event = Event::DetailsChanged {
            document: lease,
            change: &change,
        };
        activity::record(tx, a, Some(maria.id), &event).await
    })
    .await?;
    let of_document = entry(a, "document.details_changed").await?;
    let hold = place(&app, &office, CASE, ("contact", cruz)).await?;
    let more = json!({ "what": "document", "id": lease });
    send(
        &app,
        &office,
        maria,
        &format!("/legal-holds/{hold}/items"),
        &more,
    )
    .await
    .assert_redirect();
    app::contacts::set_deleted(a, maria.id, cruz, true).await?;

    let held = abilities::of(a, maria.id).await?;
    let reader = Reader {
        user: maria.id,
        abilities: held,
    };
    let erase = async |uri: String| {
        app.post(uri)
            .acting_as(maria)
            .with_session(typed_in_a(&office))
            .json(json!({ "entries": [] }))
            .await
    };
    erase(format!("/contacts/{cruz}/erase"))
        .await
        .assert_invalid_messages(&[("contact", ERASES_NOTHING)]);
    erase(format!("/personal-data/facts/{fact}/erase"))
        .await
        .assert_invalid_messages(&[("fact", ERASES_NOTHING)]);
    app.delete(format!("/documents/{lease}/comments/{comment}"))
        .acting_as(maria)
        .with_session(in_a(&office))
        .await
        .assert_invalid_messages(&[("comment", ASK_AN_ADMIN)]);
    for one in [of_document, of_contact] {
        let refused = personal_data::erase_details(&reentered(), a, reader, &[one]).await;
        assert!(refused.is_err(), "{one}");
    }
    // The report still has them, and says that they cannot be chosen.
    let found = send(
        &app,
        &office,
        maria,
        "/personal-data",
        &json!({ "names": "Cruz" }),
    )
    .await;
    let found = found.assert_inertia();
    let erasable: Vec<Value> = found
        .prop("found.entries")
        .and_then(Value::as_array)
        .expect("entries")
        .iter()
        .filter(|entry| entry["erasable"] == json!(true))
        .cloned()
        .collect();
    assert_eq!(erasable, Vec::<Value>::new());
    found.equals(
        "found.holds",
        json!([{ "id": hold, "name": CASE, "reason": WHY }]),
    );

    // The database, had the app forgotten: each is noted as an erasure is.
    for (kind, item, sql) in [
        ("contact", cruz, format!("SELECT erase_contact('{cruz}')")),
        ("fact", fact, format!("SELECT erase_fact('{fact}')")),
        (
            "comment",
            comment,
            format!("SELECT delete_comment('{comment}', NULL)"),
        ),
        (
            "entry",
            of_document,
            format!("SELECT erase_details(ARRAY['{of_document}']::varchar[])"),
        ),
        (
            "entry",
            of_contact,
            format!("SELECT erase_details(ARRAY['{of_contact}']::varchar[])"),
        ),
    ] {
        let id = str::ulid();
        let noted = format!(
            "INSERT INTO deletions_due (company_id, id, kind, item_id, category)
             VALUES ('{a}', '{id}', '{kind}', '{item}', 'erasure'); {sql}"
        );
        let answer = as_app(a, &noted).await;
        assert!(answer.contains(KEPT), "{kind}: {answer}");
    }

    release(&app, maria, hold, typed_in_a(&office))
        .await
        .assert_redirect();
    personal_data::erase_details(&reentered(), a, reader, &[of_document, of_contact]).await?;
    erase(format!("/personal-data/facts/{fact}/erase"))
        .await
        .assert_redirect_to("/personal-data");
    app.delete(format!("/documents/{lease}/comments/{comment}"))
        .acting_as(maria)
        .with_session(in_a(&office))
        .await
        .assert_redirect();
    erase(format!("/contacts/{cruz}/erase"))
        .await
        .assert_redirect_to("/contacts/deleted");
    Ok(())
}

/// The database holds who places and releases one, that it is over once, and
/// that it is about something of this company.
#[laravel::test]
async fn the_database_keeps_a_hold_in_order(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let office = office().await?;
    let (a, maria, jose) = (office.pair.a.company, office.pair.both.id, office.jose.id);
    let hold = place(&app, &office, CASE, ("folder", office.contracts)).await?;
    let over = place(&app, &office, "Over", ("folder", office.contracts)).await?;
    release(&app, &office.pair.both, over, typed_in_a(&office))
        .await
        .assert_redirect();
    let id = str::ulid();
    let theirs = office.pair.b.folders[1];
    let new = |by: i64| {
        format!(
            "INSERT INTO holds (company_id, id, name, reason, placed_by) VALUES ('{a}', '{id}', 'New', 'Why', {by})"
        )
    };
    let item = |hold: Ulid, folder: Ulid| {
        format!(
            "INSERT INTO hold_items (company_id, id, hold_id, folder_id, added_by) VALUES ('{a}', '{id}', '{hold}', '{folder}', {maria})"
        )
    };
    for (sql, why) in [
        (new(jose), "only an admin places or releases a legal hold"),
        (
            format!(
                "UPDATE holds SET released_by = {jose}, release_reason = 'No' WHERE id = '{hold}'"
            ),
            "only an admin places or releases a legal hold",
        ),
        (
            format!(
                "UPDATE holds SET released_by = NULL, release_reason = NULL WHERE id = '{over}'"
            ),
            "a legal hold is released once",
        ),
        (
            format!(
                "UPDATE holds SET released_by = {maria}, release_reason = 'Again' WHERE id = '{over}'"
            ),
            "a legal hold is released once",
        ),
        (
            format!("UPDATE holds SET released_by = {maria} WHERE id = '{hold}'"),
            "holds_say_who_released",
        ),
        (
            format!("UPDATE holds SET reason = 'Another' WHERE id = '{hold}'"),
            "permission denied",
        ),
        (
            item(over, office.general),
            "nothing is added to a legal hold that is over",
        ),
        (item(hold, office.contracts), "hold_items_once"),
        (item(hold, theirs), "hold_items_folder"),
        ("SELECT let_go()".to_owned(), "permission denied"),
    ] {
        let answer = as_app(a, &sql).await;
        assert!(answer.contains(why), "{sql}: {answer}");
    }
    assert_eq!(as_app(a, &new(maria)).await, "done");
    Ok(())
}

/// What was deleted before the backup was not on hold when it was deleted,
/// so a restore deletes it again though the backup says it was (D-199).
#[laravel::test]
async fn a_restore_deletes_again_what_was_on_hold(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, office.pair.both.id);
    let lease = filed(a, office.contracts, "Lease", maria).await?;
    place(&app, &office, CASE, ("document", lease)).await?;
    let again = trash::delete_again(a, Item::Document(lease), Category::Disposal).await?;
    assert_eq!(again, Again::Deleted);
    assert!(!is_there(lease).await?);
    assert_eq!(on_hold(a).await?, []);
    Ok(())
}

/// The scheduler asks for a company in which storage and the holds differ,
/// and for no other.
#[laravel::test]
async fn the_worker_is_asked_when_something_changed(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let office = office().await?;
    let (a, b, maria) = (
        office.pair.a.company,
        office.pair.b.company,
        office.pair.both.id,
    );
    app.command("holds:lock")
        .await
        .assert_successful()
        .assert_error_output_contains("Storage has what it should.");
    let lease = filed(a, office.contracts, "Lease", maria).await?;
    place(&app, &office, CASE, ("document", lease)).await?;
    app.command("holds:lock")
        .await
        .assert_successful()
        .assert_error_output_contains("the files of 1 company.");
    app.command(&format!("holds:lock {b}"))
        .await
        .assert_error_output_contains("Storage has what it should.");
    db::query!(
        "INSERT INTO held_files (company_id, storage_key)
         SELECT DISTINCT o.company_id, o.storage_key FROM original_files o
         JOIN versions v ON v.id = o.version_id WHERE v.document_id = {lease}"
    )
    .insert()
    .await?;
    app.command("holds:lock")
        .await
        .assert_error_output_contains("Storage has what it should.");
    // One that no hold is about any more is let go.
    db::query!("INSERT INTO held_files (company_id, storage_key) VALUES ({b}, 'one')")
        .insert()
        .await?;
    app.command("holds:lock")
        .await
        .assert_error_output_contains("the files of 1 company.");
    app.command("holds:lock --again")
        .await
        .assert_error_output_contains("the files of 2 companies.");
    let asked = queue.pushed::<HoldFiles>();
    let asked: Vec<_> = asked
        .iter()
        .map(|job| (job.company_id, job.again))
        .collect();
    assert_eq!(asked[..3], [(a, false), (a, false), (b, false)]);
    let mut again = asked[3..].to_vec();
    again.sort_unstable();
    let mut both = vec![(a, true), (b, true)];
    both.sort_unstable();
    assert_eq!(again, both);
    Ok(())
}
