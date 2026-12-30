//! W11.4 (D-215): what a company holds about one person who asks, and
//! erasing what may go. The report has everything that names them and that
//! the admin who asks can open, from every place the company keeps names in,
//! and nothing else; erasing takes who it was out of the records and out of
//! the Activity log, whose chain still verifies.

mod support;

use app::activity::{Access, Event, Origin};
use app::activity_words::ACTIONS;
use app::details::Change;
use app::jobs::ClearExports;
use app::models::User;
use app::personal_data::{self, CHANGED, MOST_AT_ONCE};
use app::reentry::NEEDED;
use app::testing::{fixtures, reentered};
use app::trash::{self, Category};
use app::versions::{self, SentLabels};
use app::{abilities, activity, chain, folders, tenancy};
use laravel::db;
use laravel::queue;
use laravel::str::{self, Ulid};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::net::{IpAddr, Ipv4Addr};
use support::folders::{folder_named, logged, office, refused};
use support::search::{document, says};
use support::trash::{lease, trash_document, trash_version};

const PERSON: &str = "Juan dela Cruz";

/// Rights, exports, how the company is set up, and what we did ourselves.
const STAY: &[&str] = &[
    "activity.details_erased",
    "activity.exported",
    "company.ai_switched",
    "company.corrected",
    "company.export_asked",
    "company.export_downloaded",
    "company.exported",
    "company.fingerprint_emails_changed",
    "company.idle_time_changed",
    "company.mail_address_ended",
    "company.mail_address_made",
    "company.passwords_allowed",
    "company.restored_from_backup",
    "company.share_links_ended",
    "company.sharing_changed",
    "company.sign_in_changed",
    "company.upload_links_changed",
    "company.upload_links_ended",
    // What software may work here, and how it is named (W15.1).
    "connection.ended",
    "connection.made",
    "connection.webhook_removed",
    "connection.webhook_secret_changed",
    "connection.webhook_set",
    "connection.webhook_stopped",
    "contacts.imported",
    // How many went, and never which (W11.3).
    "disposal.cancelled",
    "disposal.done",
    "disposal.prepared",
    "facts.viewed",
    "folder.admin_added_themselves",
    "folder.confidential_changed",
    "folder.grant_changed",
    "folder.moved",
    "folder.outside_changed",
    "folder.restricted_changed",
    // How many files and Folders, and no name of one.
    // Why nothing may be deleted is kept with who said so (W11.2).
    "hold.extended",
    "hold.placed",
    "hold.released",
    "import.started",
    "import.stopped",
    "member.deactivated",
    "member.reactivated",
    "member.role_changed",
    "member.two_step_reset",
    // An industry pack is named by us (W13.1).
    "pack.switched_off",
    "pack.switched_on",
    "pack.updated",
    "personal_data.exported",
    // Who is let in from outside is about rights, and an entry holds an id.
    "portal.all_ended",
    "portal.ended",
    "portal.invited",
    "portal.invited_again",
    "portal.joined",
    "projects.renamed",
    "report.exported",
    "role.abilities_changed",
    "role.created",
    "role.deleted",
    "role.renamed",
    "sensitivity.suggested_folder_changed",
    // What our staff did, and who let them (W9.1).
    "support.approved",
    "support.asked",
    "support.emergency",
    "support.ended",
    "support.opened",
    "support.refused",
    "support.withdrawn",
];

/// A session in `company`, with the password typed just now or not.
fn session(company: Ulid, typed: bool) -> Value {
    let mut session = json!({ "company_id": company.to_string() });
    if typed {
        session["reentry.confirmed_at"] = json!(laravel::now().timestamp().as_second());
    }
    session
}

async fn send(app: &Application, by: (&User, Ulid), uri: &str, body: &Value) -> TestResponse {
    app.post(uri)
        .acting_as(by.0)
        .with_session(session(by.1, true))
        .json(body)
        .await
}

/// What the page shows `by` of the person written as `names`.
async fn found(app: &Application, by: (&User, Ulid), names: &str) -> Value {
    let page = send(app, by, "/personal-data", &json!({ "names": names })).await;
    page.assert_ok();
    page.assert_inertia()
        .prop("found")
        .cloned()
        .expect("a report")
}

/// The values of `field` in the list `what`, in its order.
fn each<'a>(found: &'a Value, what: &str, field: &str) -> Vec<&'a str> {
    let list = found[what].as_array().expect("a list");
    list.iter().filter_map(|one| one[field].as_str()).collect()
}

fn sorted(mut of: Vec<&str>) -> Vec<&str> {
    of.sort_unstable();
    of
}

/// A Contact of `by`'s company, added the way the app does.
async fn contact(app: &Application, by: (&User, Ulid), body: Value) -> laravel::Result<Ulid> {
    let name = body["name"].as_str().expect("a name").to_owned();
    let mut body = body;
    body["anyway"] = json!(true);
    send(app, by, "/contacts", &body).await.assert_redirect();
    let company = by.1;
    let id: Option<Ulid> = db::query!(
        "SELECT id FROM contacts WHERE company_id = {company} AND name = {name} ORDER BY id DESC LIMIT 1"
    )
    .scalar()
    .await?;
    Ok(id.expect("the Contact"))
}

fn person(name: &str) -> Value {
    json!({
        "name": name, "kind": "person", "client": true, "tin": "012-345-678-000",
        "address": "12 Mabini St", "email": "juan@example.test", "phone": "0917 555 0100", "people": [],
    })
}

/// How many entries of `company`'s log hold `text`, in any part of them.
async fn holding(company: Ulid, text: &str) -> laravel::Result<i64> {
    let pattern = format!("%{text}%");
    let many: Option<i64> = db::query!(
        "SELECT count(*) FROM activity_log l
         LEFT JOIN activity_payloads p ON p.company_id = l.company_id AND p.entry_id = l.id
         WHERE l.company_id = {company} AND (l::text ILIKE {pattern} OR p.payload::text ILIKE {pattern})"
    )
    .scalar()
    .await?;
    Ok(many.unwrap_or_default())
}

/// The newest entry of `company` for `action`.
async fn entry(company: Ulid, action: &str) -> laravel::Result<Ulid> {
    let id: Option<Ulid> = db::query!(
        "SELECT l.id FROM activity_log l JOIN activity_chain c ON c.entry_id = l.id
         WHERE l.company_id = {company} AND l.action = {action} ORDER BY c.position DESC LIMIT 1"
    )
    .scalar()
    .await?;
    Ok(id.expect("an entry"))
}

/// How the exports of `company` stand.
async fn exports(company: Ulid) -> laravel::Result<Vec<String>> {
    let states = db::query!("SELECT state FROM company_exports WHERE company_id = {company}")
        .select_as::<(String,)>()
        .await?;
    Ok(states.into_iter().map(|(state,)| state).collect())
}

/// What the report finds is in the file too, each kind with what tells it
/// apart, and a report that is not whole says so.
async fn every_section_is_in_the_file(
    app: &Application,
    by: (&User, Ulid),
    folder: Ulid,
) -> laravel::Result<()> {
    let (maria, a) = by;
    let annex = document(a, folder, "Annex 1, Juan dela Cruz", maria.id).await?;
    fixtures::version(a, annex, maria.id).await?;
    let second = fixtures::version(a, annex, maria.id).await?;
    trash_version(a, second, maria.id).await?;
    let case = json!({ "name": "Juan dela Cruz, leave", "code": "HR-7", "status": "active" });
    send(app, by, "/projects", &case).await.assert_redirect();
    let shop = json!({
        "name": "Rizal Trading", "kind": "organisation",
        "people": [{ "name": PERSON, "job": "Owner" }],
    });
    let shop = contact(app, by, shop).await?;
    app.delete(format!("/contacts/{shop}"))
        .acting_as(maria)
        .with_session(session(a, false))
        .await
        .assert_redirect();
    let shared = fixtures::version(a, annex, maria.id).await?;
    let _link = fixtures::share_link(a, shared, "Juan dela Cruz", maria.id).await?;
    let sends = fixtures::upload_link(a, PERSON, maria.id).await?;
    let writes = "juan.dela-cruz@client.test";
    fixtures::mail_sender(a, writes, maria.id, maria.id).await?;
    fixtures::held_mail(a, writes).await?;
    fixtures::held_mail(a, writes).await?;
    fixtures::held_mail(a, "someone@client.test").await?;
    let client = fixtures::user(PERSON, "juan@client.test").await?;
    let client = fixtures::outside(a, &client, maria.id).await?;
    let theirs = found(app, by, PERSON).await;
    assert_eq!(
        theirs["outside"],
        json!([{ "id": client, "name": PERSON, "email": "juan@client.test" }])
    );
    assert_eq!(
        theirs["upload_links"],
        json!([{ "id": sends, "for_whom": PERSON, "needed": "Bank statements for October" }])
    );
    assert_eq!(
        theirs["mail_senders"],
        json!([{ "email": writes, "approved": true, "messages": 2 }])
    );
    let by_address = found(app, by, writes).await;
    assert_eq!(by_address["mail_senders"], theirs["mail_senders"]);
    assert_eq!(
        theirs["share_links"],
        json!([{ "document": annex, "title": "Annex 1, Juan dela Cruz", "for_whom": PERSON }])
    );
    let file = async || {
        let names = json!({ "names": PERSON });
        let file = send(app, by, "/personal-data/download", &names).await;
        file.assert_ok();
        file.text()
    };
    let text = file().await;
    for line in [
        r#""Contact","Santos Hardware","","Among its people","","""#,
        r#""Contact","Juan Paolo dela Cruz","","Deleted","","""#,
        r#""Contact","Rizal Trading","","Deleted, among its people","","""#,
        r#""Project","Dela Cruz, Juan v. Santos","","","","""#,
        r#""Project","Juan dela Cruz, leave (HR-7)","","","","""#,
        r#""Folder","201 file, Juan dela Cruz","","","","""#,
        r#""Member","Juan dela Cruz","","jdc@delacruz.test","","""#,
        r#""Outside the company","Juan dela Cruz","","juan@client.test","","""#,
        r#""In Trash","Juan dela Cruz, old CV","Contracts","","","""#,
        r#""In Trash","Annex 1, Juan dela Cruz","Contracts","v2","","""#,
        r#""Share link","Annex 1, Juan dela Cruz","","For Juan dela Cruz","","""#,
    ] {
        assert!(text.lines().any(|one| one == line), "{line} in {text}");
    }
    assert!(!text.contains("There is more"), "{text}");
    db::query!(
        "INSERT INTO documents (company_id, id, title, document_type_id, created_by, folder_id, status, filed_by, filed_at)
         SELECT company_id, '01JZ' || lpad(n::text, 22, '0'), title, document_type_id, created_by, folder_id, status, filed_by, filed_at
         FROM documents, generate_series(1, 2000) n WHERE id = {annex}"
    )
    .insert()
    .await?;
    let text = file().await;
    let last = text.lines().last().unwrap_or_default();
    assert!(
        last.starts_with(r#""There is more than one report holds (2000 of each)."#),
        "{last}"
    );
    Ok(())
}

/// Set when the entries of `action` happened, as nothing in the app can.
async fn happened(company: Ulid, action: &str, at: &str) -> laravel::Result<()> {
    for role in ["replica", "origin"] {
        db::query!("SET CONSTRAINTS ALL IMMEDIATE")
            .statement()
            .await?;
        db::query!("SELECT set_config('session_replication_role', {role}, true)")
            .select()
            .await?;
        if role == "replica" {
            db::query!(
                "UPDATE activity_log SET occurred_at = {at}::timestamptz
                 WHERE company_id = {company} AND action = {action}"
            )
            .update()
            .await?;
        }
    }
    db::query!("SET CONSTRAINTS ALL DEFERRED")
        .statement()
        .await?;
    Ok(())
}

/// The log of `company` verifies, with so many entries erased.
async fn verifies(company: Ulid, erased: i64) -> laravel::Result<()> {
    let checked = chain::check(company, &BTreeSet::new()).await?;
    assert!(checked.broken.is_none(), "{:?}", checked.broken);
    assert_eq!(checked.erased, erased);
    Ok(())
}

/// Give `document` another title, so that only the log has the first.
async fn rename(company: Ulid, by: i64, document: Ulid, title: &str) -> laravel::Result<()> {
    let old: Option<String> = db::query!("SELECT title FROM documents WHERE id = {document}")
        .scalar()
        .await?;
    let change = Change {
        old: Map::from_iter([("title".to_owned(), json!(old))]),
        new: Map::from_iter([("title".to_owned(), json!(title))]),
        labels: BTreeMap::new(),
    };
    tenancy::within(company, async |tx| {
        db::query!(
            tx,
            "UPDATE documents SET title = {title} WHERE id = {document}"
        )
        .update()
        .await?;
        let event = Event::DetailsChanged {
            document,
            change: &change,
        };
        activity::record(tx, company, Some(by), &event).await
    })
    .await
}

/// The first criterion. The person is in a title, in the text of a file, in
/// an older Version, in Trash, in three Contacts, a Project, a Folder, a
/// member and the log; in a Folder closed to the admin too, and everywhere in
/// the look-alike company.
#[laravel::test]
async fn it_finds_every_place_that_names_them_and_no_other(
    app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let (a, b, maria) = (
        office.pair.a.company,
        office.pair.b.company,
        &office.pair.both,
    );
    let mut ours = Vec::new();
    for (company, contracts) in [(a, office.contracts), (b, office.pair.b.folders[1])] {
        let by = (maria, company);
        let titled = document(company, contracts, "Contract of Dela Cruz, Juan", maria.id).await?;
        let inside = document(company, contracts, "Payroll, March", maria.id).await?;
        says(
            company,
            inside,
            maria.id,
            ("official", &["Net pay", "JUAN DELA CRUZ 12,000"]),
        )
        .await?;
        let before = document(company, contracts, "Offer letter", maria.id).await?;
        says(
            company,
            before,
            maria.id,
            ("withdrawn", &["Dear Juan dela Cruz"]),
        )
        .await?;
        let thrown = document(company, contracts, "Juan dela Cruz, old CV", maria.id).await?;
        trash_document(company, thrown, maria.id).await?;
        document(company, contracts, "Contract of Juan Santos", maria.id).await?;

        // In Trash as well, and about nobody.
        let menu = document(company, contracts, "Old menu", maria.id).await?;
        trash_document(company, menu, maria.id).await?;
        let page = fixtures::version(company, before, maria.id).await?;
        trash_version(company, page, maria.id).await?;

        let theirs = contact(&app, by, person(PERSON)).await?;
        // An entry about them that does not say their name.
        let mut moved = person(PERSON);
        moved["address"] = json!("9 Rizal St");
        moved["revision"] = json!(1);
        moved["anyway"] = json!(true);
        send(&app, by, &format!("/contacts/{theirs}"), &moved)
            .await
            .assert_redirect();
        let shop = json!({
            "name": "Santos Hardware", "kind": "organisation",
            "people": [{ "name": PERSON, "job": "Buyer" }],
        });
        contact(&app, by, shop).await?;
        let gone = contact(&app, by, person("Juan Paolo dela Cruz")).await?;
        app.delete(format!("/contacts/{gone}"))
            .acting_as(maria)
            .with_session(session(company, false))
            .await
            .assert_redirect();
        contact(
            &app,
            by,
            json!({ "name": "Ana Reyes", "kind": "person", "people": [] }),
        )
        .await?;
        for name in ["Dela Cruz, Juan v. Santos", "Santos v. Reyes"] {
            send(
                &app,
                by,
                "/projects",
                &json!({ "name": name, "status": "active" }),
            )
            .await
            .assert_redirect();
        }
        fixtures::folder(company, None, "201 file, Juan dela Cruz", false).await?;
        ours.push([titled, inside, before, thrown]);
    }
    let juan = fixtures::user(PERSON, "jdc@delacruz.test").await?;
    fixtures::member(a, juan.id, "Staff").await?;
    // What they wrote is about them, whether or not it names them.
    for (by, body) in [
        (juan.id, "Please file this one"),
        (maria.id, "Ask Juan dela Cruz first"),
        (maria.id, "Lunch at noon"),
    ] {
        let on = ours[0][1];
        db::query!(
            "INSERT INTO comments (company_id, id, document_id, author_id, body, created_at)
             VALUES ({a}, new_ulid(), {on}, {by}, {body}, clock_timestamp())"
        )
        .insert()
        .await?;
    }
    // Where Maria, an admin, may not look.
    let closed = document(
        a,
        office.personnel,
        "Warning letter, Juan dela Cruz",
        office.jose.id,
    )
    .await?;
    rename(a, office.jose.id, closed, "Dismissal of Juan dela Cruz").await?;
    // No title says it any more, and the log does.
    let once = document(a, office.contracts, "Leave of Juan dela Cruz", maria.id).await?;
    rename(a, maria.id, once, "Leave form 12").await?;
    let titled = ours[0][0];
    let origin = Origin::new(IpAddr::V4(Ipv4Addr::LOCALHOST), "curl/8.0");
    fixtures::version(a, titled, maria.id).await?;
    let _seen =
        activity::record_access(a, maria.id, Access::Downloaded, titled, 1, &origin).await?;

    let report = found(&app, (maria, a), PERSON).await;
    assert_eq!(
        each(&report, "documents", "title"),
        [
            "Contract of Dela Cruz, Juan",
            "Offer letter",
            "Payroll, March"
        ]
    );
    assert_eq!(
        sorted(each(&report, "documents", "id")),
        sorted(
            ours[0][..3]
                .iter()
                .map(|id| id.to_string().leak() as &str)
                .collect()
        )
    );
    assert_eq!(report["documents"][0]["folder"], "Contracts");
    assert!(report["documents"][0]["opened_at"].is_string(), "{report}");
    assert_eq!(report["documents"][2]["opened_at"], Value::Null);
    assert_eq!(each(&report, "trash", "title"), ["Juan dela Cruz, old CV"]);
    assert_eq!(
        each(&report, "contacts", "name"),
        [PERSON, "Juan Paolo dela Cruz", "Santos Hardware"]
    );
    let said = |at: usize, field: &str| report["contacts"][at][field] == json!(true);
    assert_eq!(
        [0, 1, 2].map(|at| (said(at, "deleted"), said(at, "among_people"))),
        [(false, false), (true, false), (false, true)]
    );
    assert_eq!(
        each(&report, "projects", "name"),
        ["Dela Cruz, Juan v. Santos"]
    );
    assert_eq!(
        each(&report, "folders", "path"),
        ["201 file, Juan dela Cruz"]
    );
    assert_eq!(each(&report, "members", "email"), ["jdc@delacruz.test"]);
    assert_eq!(
        each(&report, "comments", "says"),
        ["Ask Juan dela Cruz first", "Please file this one"]
    );
    let actions = sorted(each(&report, "entries", "action"));
    assert_eq!(
        actions,
        [
            "contact.added",
            "contact.added",
            "contact.added",
            "contact.changed",
            "contact.deleted",
            "document.details_changed",
            "project.added",
        ],
        "{report}"
    );
    let text = report.to_string();
    for hidden in ["Dismissal", "Warning letter", "Reyes", "Juan Santos"] {
        assert!(!text.contains(hidden), "{hidden} is in the report");
    }
    assert_eq!(
        (&report["more_documents"], &report["more_entries"]),
        (&json!(false), &json!(false))
    );

    let twice = found(&app, (maria, a), "Juan dela Cruz\nDela Cruz, Juan").await;
    assert_eq!(twice, report, "each once");
    // Any of several ways to write them, and a TIN however it is written.
    let both = found(
        &app,
        (maria, a),
        "Leave form\n  jdc@delacruz.test \nLeave form",
    )
    .await;
    assert_eq!(each(&both, "documents", "title"), ["Leave form 12"]);
    assert_eq!(each(&both, "members", "name"), [PERSON]);
    let by_tin = found(&app, (maria, a), "012345678").await;
    assert_eq!(
        each(&by_tin, "contacts", "name"),
        [PERSON, "Juan Paolo dela Cruz"]
    );
    // Whoever may open the closed Folder finds what is there, and is told of
    // times only where they manage it.
    fixtures::role(a, "Records", &["use", "admin", "export"]).await?;
    fixtures::role(a, "Clerk", &["use", "export"]).await?;
    let pia = &office.pia;
    db::query!(
        "UPDATE memberships SET role_id = (SELECT id FROM roles WHERE company_id = {a} AND name = 'Records')
         WHERE company_id = {a} AND user_id = {pia.id}"
    )
    .update()
    .await?;
    fixtures::grant_person(a, office.personnel, pia.id, "contribute").await?;
    let theirs = found(&app, (pia, a), "Dismissal").await;
    assert_eq!(
        each(&theirs, "documents", "title"),
        ["Dismissal of Juan dela Cruz"]
    );
    assert_eq!(each(&theirs, "documents", "folder"), ["Personnel"]);
    assert_eq!(
        theirs["documents"][0]["changed_at"],
        Value::Null,
        "{theirs}"
    );
    fixtures::grant_person(a, office.personnel, maria.id, "manage").await?;
    let now = found(&app, (maria, a), "Dismissal").await;
    assert!(now["documents"][0]["changed_at"].is_string(), "{now}");
    every_section_is_in_the_file(&app, (maria, a), office.contracts).await?;
    Ok(())
}

/// Admins who may export, and only after their password for what leaves or
/// goes. What was typed is nowhere afterwards.
#[laravel::test]
async fn an_admin_takes_the_report_away_and_the_log_says_only_that(
    app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, &office.pair.both);
    fixtures::role(a, "Clerk", &["use", "export"]).await?;
    fixtures::role(a, "Keeper", &["use", "admin"]).await?;
    for role in ["Clerk", "Keeper"] {
        let user = fixtures::user(role, &format!("{role}@delacruz.test").to_lowercase()).await?;
        fixtures::member(a, user.id, role).await?;
        let names = json!({ "names": PERSON });
        app.get("/personal-data")
            .acting_as(&user)
            .with_session(session(a, true))
            .await
            .assert_forbidden();
        for uri in [
            "/personal-data",
            "/personal-data/download",
            "/personal-data/erase",
        ] {
            send(&app, (&user, a), uri, &names).await.assert_forbidden();
        }
    }
    let document = document(a, office.contracts, "=Offer to Juan dela Cruz", maria.id).await?;
    contact(&app, (maria, a), person(PERSON)).await?;

    for (typed, says) in [
        ("  \n ", "Type the person's name."),
        (
            "ab",
            "Each line needs at least 3 letters or digits, and at most 200.",
        ),
        (
            "Juan dela Cruz\nab",
            "Each line needs at least 3 letters or digits, and at most 200.",
        ),
        (
            "a . . .",
            "Each line needs at least 3 letters or digits, and at most 200.",
        ),
        ("one\ntwo\nsix\nten\nfour\nfive", "Type at most 5 lines."),
    ] {
        let answer = send(
            &app,
            (maria, a),
            "/personal-data",
            &json!({ "names": typed }),
        )
        .await;
        assert_eq!(answer.status().as_u16(), 422, "{typed}");
        let answer: Value = serde_json::from_str(&answer.text())?;
        assert_eq!(answer["errors"]["names"][0], says);
    }
    let long = "x".repeat(201);
    let answer = send(
        &app,
        (maria, a),
        "/personal-data",
        &json!({ "names": long }),
    )
    .await;
    assert_eq!(answer.status().as_u16(), 422);

    // Changed in March and opened in May, in Manila's time.
    fixtures::version(a, document, maria.id).await?;
    rename(a, maria.id, document, "=Offer to Juan dela Cruz").await?;
    let origin = Origin::new(IpAddr::V4(Ipv4Addr::LOCALHOST), "curl/8.0");
    let _seen = activity::record_access(a, maria.id, Access::Viewed, document, 1, &origin).await?;
    for (action, at) in [
        ("document.details_changed", "2026-03-01 17:00+00"),
        ("document.viewed", "2026-05-01 01:00+00"),
    ] {
        happened(a, action, at).await?;
    }
    let before = holding(a, "").await?;
    found(&app, (maria, a), PERSON).await;
    assert_eq!(holding(a, "").await?, before, "looking is not logged");
    let names = json!({ "names": "Juan dela Cruz\nnobody at all" });
    let asked = app
        .post("/personal-data/download")
        .acting_as(maria)
        .with_session(session(a, false))
        .json(&names)
        .await;
    assert!(asked.text().contains(NEEDED), "{}", asked.text());
    assert_eq!(holding(a, "").await?, before);

    let file = send(&app, (maria, a), "/personal-data/download", &names).await;
    file.assert_ok();
    let disposition = file.headers().get("content-disposition").expect("a file");
    assert!(
        disposition.to_str()?.contains("recordant-personal-data-"),
        "{disposition:?}"
    );
    let lines: Vec<String> = file.text().lines().map(str::to_owned).collect();
    assert!(
        lines[0].contains(r#""What","Name","Where","Details","#),
        "{}",
        lines[0]
    );
    assert_eq!(lines[1], r#""Contact","Juan dela Cruz","","","","""#);
    // Not a formula in a spreadsheet, and when it was changed, then opened.
    assert!(
        lines[2].starts_with(r#""Document","'=Offer to Juan dela Cruz","Contracts","#)
            && lines[2].ends_with(r#","2026-03-02 01:00:00 +08:00","2026-05-01 09:00:00 +08:00""#),
        "{}",
        lines[2]
    );
    // The latest entry first.
    for (line, starts) in [
        (
            3,
            r#""Activity log","'=Offer to Juan dela Cruz","","Maria Santos changed the details"#,
        ),
        (
            4,
            r#""Activity log","Juan dela Cruz","","Maria Santos added it","20"#,
        ),
    ] {
        assert!(lines[line].starts_with(starts), "{}", lines[line]);
    }
    assert_eq!(lines.len(), 5, "{lines:?}");
    let id = entry(a, "personal_data.exported").await?;
    let kept: Option<bool> = db::query!(
        "SELECT NOT EXISTS (SELECT 1 FROM activity_payloads WHERE entry_id = {id}) AND l.subject_id IS NULL
         FROM activity_log l WHERE l.id = {id}"
    )
    .scalar()
    .await?;
    assert_eq!(kept, Some(true), "it says of nobody");
    assert_eq!(holding(a, "nobody at all").await?, 0);
    Ok(())
}

/// The second criterion, for the details of chosen entries.
#[laravel::test]
async fn erased_details_are_gone_and_the_chain_verifies(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, b, maria) = (
        office.pair.a.company,
        office.pair.b.company,
        &office.pair.both,
    );
    let leave = document(a, office.contracts, "Leave of Juan dela Cruz", maria.id).await?;
    rename(a, maria.id, leave, "Leave form 12").await?;
    let named = entry(a, "document.details_changed").await?;
    let theirs = document(
        b,
        office.pair.b.folders[1],
        "Leave of Juan dela Cruz",
        maria.id,
    )
    .await?;
    rename(b, maria.id, theirs, "Leave form 12").await?;
    let other_company = entry(b, "document.details_changed").await?;
    let closed = document(
        a,
        office.personnel,
        "Warning to Juan dela Cruz",
        office.jose.id,
    )
    .await?;
    rename(a, office.jose.id, closed, "Warning 3").await?;
    let hidden = entry(a, "document.details_changed").await?;
    let role = fixtures::role(a, "Juan dela Cruz", &["use"]).await?;
    app::roles::change_member_role(&reentered(), a, maria.id, office.vera.id, role).await?;
    let rights = entry(a, "member.role_changed").await?;

    let report = found(&app, (maria, a), PERSON).await;
    let can: Vec<_> = report["entries"]
        .as_array()
        .expect("entries")
        .iter()
        .map(|one| {
            (
                one["id"].as_str().expect("an id").to_owned(),
                one["erasable"] == json!(true),
            )
        })
        .collect();
    assert_eq!(
        can,
        [(rights.to_string(), false), (named.to_string(), true)]
    );

    let erase = async |entries: Value| {
        send(
            &app,
            (maria, a),
            "/personal-data/erase",
            &json!({ "entries": entries }),
        )
        .await
    };
    let says = |answer: &TestResponse| {
        assert_eq!(answer.status().as_u16(), 422, "{}", answer.text());
        let answer: Value = serde_json::from_str(&answer.text()).expect("JSON");
        answer["errors"]["entries"][0]
            .as_str()
            .expect("why")
            .to_owned()
    };
    assert_eq!(says(&erase(json!([])).await), "Choose at least one entry.");
    assert_eq!(says(&erase(json!(["not an id"])).await), CHANGED);
    assert_eq!(says(&erase(json!([named, rights])).await), CHANGED);
    let many: Vec<_> = (0..=MOST_AT_ONCE).map(|_| str::ulid()).collect();
    assert_eq!(
        says(&erase(json!(many)).await),
        "Choose at most 200 entries at a time."
    );
    // As many as may be chosen at once, though none of them is there.
    erase(json!(many[1..])).await.assert_not_found();
    for unseen in [other_company, hidden, str::ulid()] {
        erase(json!([named, unseen])).await.assert_not_found();
    }
    let asked = app
        .post("/personal-data/erase")
        .acting_as(maria)
        .with_session(session(a, false))
        .json(json!({ "entries": [named] }))
        .await;
    assert!(asked.text().contains(NEEDED), "{}", asked.text());
    verifies(a, 0).await?;
    assert_eq!(holding(a, "Leave of Juan").await?, 1);

    let queue = queue::fake().only::<ClearExports>();
    erase(json!([named, named]))
        .await
        .assert_redirect_to("/personal-data");
    queue.assert_pushed_where::<ClearExports>(|job| job.company_id == a);
    assert_eq!(holding(a, "Leave of Juan").await?, 0);
    assert_eq!(holding(a, "Warning to Juan").await?, 1);
    assert_eq!(holding(b, "Leave of Juan").await?, 1);
    verifies(a, 1).await?;
    let told = logged_details(a).await?;
    assert_eq!(told, [(maria.id, json!({ "entries": 1 }))]);
    let kept: Option<String> = db::query!(
        "SELECT string_agg(kind || ' ' || item_id || ' ' || category, ',') FROM deletions_due WHERE company_id = {a}"
    )
    .scalar()
    .await?;
    assert_eq!(kept, Some(format!("entry {named} erasure")));
    assert_eq!(exports(a).await?, ["withdrawn"]);
    assert_eq!(exports(b).await?, ["ready"]);
    // It says so, and cannot be chosen again.
    let page = app
        .get("/activity")
        .acting_as(maria)
        .with_session(session(a, false))
        .await;
    let entries = page
        .assert_inertia()
        .prop("entries")
        .cloned()
        .expect("entries");
    let shown = entries
        .as_array()
        .expect("a list")
        .iter()
        .find(|one| one["id"] == json!(named));
    assert_eq!(
        shown.expect("the entry")["notes"],
        json!(["Details erased"])
    );
    assert_eq!(
        entries[0]["did"],
        "erased the details of 1 entry of this log"
    );
    assert_eq!(says(&erase(json!([named])).await), CHANGED);
    Ok(())
}

/// A report holds 2,000 of each kind, and says when there are more of one.
#[laravel::test]
async fn a_report_says_when_it_does_not_hold_everything(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, &office.pair.both);
    let by = (maria, a);
    let deed = document(a, office.contracts, "Deed of Juan dela Cruz", maria.id).await?;
    let others = async |from: i32, until: i32| {
        db::query!(
            "INSERT INTO documents (company_id, id, title, document_type_id, created_by, folder_id, status, filed_by, filed_at)
             SELECT company_id, '01JZ' || lpad(n::text, 22, '0'), title, document_type_id, created_by, folder_id, status, filed_by, filed_at
             FROM documents, generate_series({from}, {until}) n WHERE id = {deed}"
        )
        .insert()
        .await
    };
    // Five lines are allowed, and an empty one or a second one counts for nothing.
    let names = format!("{PERSON}\n\n{PERSON}\nPedro Penduko\nAna Roces\nLuz Reyes\nBen Go Tan");
    let has = async || {
        let report = found(&app, by, &names).await;
        let many = |of: &str| report[of].as_array().map_or(0, Vec::len);
        (
            (many("documents"), report["more_documents"] == json!(true)),
            (many("entries"), report["more_entries"] == json!(true)),
        )
    };
    let renamed = async |times: usize| {
        let change = Change {
            old: Map::from_iter([("title".to_owned(), json!(PERSON))]),
            new: Map::from_iter([("title".to_owned(), json!("Lease"))]),
            labels: BTreeMap::new(),
        };
        let event = Event::DetailsChanged {
            document: deed,
            change: &change,
        };
        tenancy::within(a, async |tx| {
            for _ in 0..times {
                activity::record(tx, a, Some(maria.id), &event).await?;
            }
            Ok(())
        })
        .await
    };
    others(1, 1999).await?;
    renamed(2000).await?;
    assert_eq!(has().await, ((2000, false), (2000, false)));
    others(2000, 2000).await?;
    assert_eq!(has().await, ((2000, true), (2000, false)));
    // It names nobody now.
    db::query!("UPDATE documents SET title = 'Lease' WHERE id = '01JZ' || lpad('2000', 22, '0')")
        .update()
        .await?;
    renamed(1).await?;
    assert_eq!(has().await, ((2000, false), (2000, true)));
    let file = send(
        &app,
        by,
        "/personal-data/download",
        &json!({ "names": PERSON }),
    )
    .await;
    file.assert_ok();
    assert!(file.text().contains("There is more"));
    Ok(())
}

/// Whatever is written of someone finds them, not their name alone, and what
/// was deleted is still held. In the log, the newest comes first.
#[laravel::test]
async fn it_finds_them_by_an_address_a_number_and_a_code(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, b, maria) = (
        office.pair.a.company,
        office.pair.b.company,
        &office.pair.both,
    );
    let mut one = person("Liza Reyes");
    one["email"] = json!("liza@home.test");
    one["phone"] = json!("0918 222 3344");
    one["people"] = json!([
        { "name": "Liza Reyes", "job": "Herself", "email": "work@reyes.test", "phone": "0919 777 8899" },
    ]);
    for company in [a, b] {
        contact(&app, (maria, company), one.clone()).await?;
        let case = json!({ "name": "Leave", "code": "HR-7718", "status": "active" });
        send(&app, (maria, company), "/projects", &case)
            .await
            .assert_redirect();
    }
    for (asked, among) in [
        ("liza@home.test", false),
        ("0918 222 3344", false),
        ("work@reyes.test", true),
        ("0919 777 8899", true),
        // By their own name and among its people: it is theirs.
        ("Liza Reyes", false),
    ] {
        let report = found(&app, (maria, a), asked).await;
        assert_eq!(each(&report, "contacts", "name"), ["Liza Reyes"], "{asked}");
        assert_eq!(
            report["contacts"][0]["among_people"],
            json!(among),
            "{asked}"
        );
    }
    // What finds them in the log is the company's own.
    let entries: Option<i64> = tenancy::within(a, async |tx| {
        db::query!(
            tx,
            "SELECT count(*) FROM entries_with(ARRAY['liza'::tsquery])"
        )
        .scalar()
        .await
    })
    .await?;
    assert_eq!(entries, Some(1));
    db::query!(
        "UPDATE projects SET deleted_at = now(), deleted_by = {maria.id} WHERE company_id = {a}"
    )
    .update()
    .await?;
    let report = found(&app, (maria, a), "HR-7718").await;
    assert_eq!(each(&report, "projects", "name"), ["Leave"]);
    assert_eq!(report["projects"][0]["deleted"], json!(true));

    // Company A has other Contacts, deleted ones too.
    let id: Option<Ulid> =
        db::query!("SELECT id FROM contacts WHERE company_id = {a} AND name = 'Liza Reyes'")
            .scalar()
            .await?;
    one["phone"] = json!("0918 222 0000");
    one["revision"] = json!(1);
    one["anyway"] = json!(true);
    let uri = format!("/contacts/{}", id.expect("the Contact"));
    send(&app, (maria, a), &uri, &one).await.assert_redirect();
    let report = found(&app, (maria, a), "Liza Reyes").await;
    assert_eq!(
        each(&report, "entries", "action"),
        ["contact.changed", "contact.added"]
    );
    Ok(())
}

async fn logged_details(company: Ulid) -> laravel::Result<Vec<(i64, Value)>> {
    db::query!(
        "SELECT l.actor_id, p.payload::text AS payload FROM activity_log l
         JOIN activity_payloads p ON p.entry_id = l.id
         WHERE l.company_id = {company} AND l.action = 'activity.details_erased' ORDER BY l.id"
    )
    .select()
    .await?
    .iter()
    .map(|row| {
        let payload: String = row.try_get("payload")?;
        Ok((row.try_get("actor_id")?, serde_json::from_str(&payload)?))
    })
    .collect()
}

/// The second criterion, for a Contact: who it was is nowhere, and what had
/// it still says that there was one.
#[laravel::test]
async fn an_erased_contact_is_nobody(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, b, maria) = (
        office.pair.a.company,
        office.pair.b.company,
        &office.pair.both,
    );
    let id = contact(&app, (maria, a), person(PERSON)).await?;
    let mut changed = person("Juan dela Cruz Jr");
    changed["revision"] = json!(1);
    changed["anyway"] = json!(true);
    changed["people"] = json!([{ "name": "Liza dela Cruz", "job": "Wife" }]);
    send(&app, (maria, a), &format!("/contacts/{id}"), &changed)
        .await
        .assert_redirect();
    let theirs = contact(&app, (maria, b), person(PERSON)).await?;
    let (lease, _, _) = lease(&office);
    let kind: Option<Ulid> =
        db::query!("SELECT id FROM link_types WHERE company_id = {a} ORDER BY id LIMIT 1")
            .scalar()
            .await?;
    let link = json!({ "to": "contact", "id": id, "link_type": kind.expect("a type") });
    send(
        &app,
        (maria, a),
        &format!("/documents/{lease}/links"),
        &link,
    )
    .await
    .assert_redirect();

    let uri = format!("/contacts/{id}/erase");
    // Deleted first, by an admin, with their password.
    send(&app, (maria, a), &uri, &json!({}))
        .await
        .assert_not_found();
    app::contacts::set_deleted(a, maria.id, id, true).await?;
    app::contacts::set_deleted(b, maria.id, theirs, true).await?;
    send(&app, (&office.jose, a), &uri, &json!({}))
        .await
        .assert_forbidden();
    send(
        &app,
        (maria, a),
        &format!("/contacts/{theirs}/erase"),
        &json!({}),
    )
    .await
    .assert_not_found();
    let asked = app
        .post(&uri)
        .acting_as(maria)
        .with_session(session(a, false))
        .json(json!({}))
        .await;
    assert!(asked.text().contains(NEEDED), "{}", asked.text());
    assert_eq!(holding(a, "dela Cruz Jr").await?, 2);

    send(&app, (maria, a), &uri, &json!({}))
        .await
        .assert_redirect_to("/contacts/deleted");
    for text in [
        "dela Cruz",
        "012345678",
        "juan@example",
        "Mabini",
        "0917 555",
        "Wife",
    ] {
        assert_eq!(holding(a, text).await?, 0, "{text}");
    }
    let left: Option<String> =
        db::query!("SELECT to_jsonb(c)::text FROM contacts c WHERE c.id = {id}")
            .scalar()
            .await?;
    let left: Value = serde_json::from_str(&left.expect("its row"))?;
    assert_eq!(left["name"], "Erased Contact");
    for field in ["tin", "address", "email", "phone"] {
        assert_eq!(left[field], Value::Null, "{field}");
    }
    let people: Option<i64> =
        db::query!("SELECT count(*) FROM contact_people WHERE contact_id = {id}")
            .scalar()
            .await?;
    assert_eq!(people, Some(0));
    verifies(a, 3).await?;
    assert_eq!(exports(a).await?, ["withdrawn"]);
    assert_eq!(exports(b).await?, ["ready"]);
    let [(subject, actor, payload)] = &logged(a, "contact.erased").await?[..] else {
        panic!("not one entry");
    };
    assert_eq!((*subject, *actor, payload), (id, maria.id, &json!({})));

    let page = app
        .get(format!("/documents/{lease}"))
        .acting_as(maria)
        .with_session(session(a, false))
        .await;
    page.assert_ok();
    assert!(page.text().contains("Erased Contact"));
    assert_eq!(
        each(
            &found(&app, (maria, a), "Erased Contact").await,
            "contacts",
            "id"
        )
        .len(),
        0
    );
    let deleted = app
        .get("/contacts/deleted")
        .acting_as(maria)
        .with_session(session(a, false))
        .await;
    deleted.assert_ok();
    assert!(!deleted.text().contains(&id.to_string()));
    for again in ["restore", "erase"] {
        send(
            &app,
            (maria, a),
            &format!("/contacts/{id}/{again}"),
            &json!({}),
        )
        .await
        .assert_not_found();
    }
    assert_eq!(
        each(&found(&app, (maria, b), PERSON).await, "contacts", "name"),
        [PERSON]
    );
    Ok(())
}

/// Blanked, an entry no longer says that its Folder was Confidential or which
/// Document its Version was of. The first stays closed to whom it was closed
/// to, and the second is still found when that Document is erased.
#[laravel::test]
async fn erasing_details_opens_nothing_and_loses_nothing(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, maria, jose) = (office.pair.a.company, &office.pair.both, &office.jose);
    let secret = fixtures::folder(a, None, "Case of Juan dela Cruz", false).await?;
    fixtures::grant_person(a, secret, jose.id, "manage").await?;
    // What she deleted there while it was open to her.
    let paper = document(a, secret, "Papers", maria.id).await?;
    trash_document(a, paper, maria.id).await?;
    let held = abilities::of(a, maria.id).await?;
    let (proof, clean_up) = (reentered(), Category::CleanUp);
    trash::delete_document(&proof, a, maria.id, held, paper, clean_up, "Twice there").await?;
    let deleted = entry(a, "document.permanently_deleted").await?;
    db::query!("UPDATE folders SET marked_confidential = true WHERE id = {secret}")
        .update()
        .await?;
    folders::delete(a, jose.id, secret).await?;
    assert_eq!(folder_named(a, "Case of Juan dela Cruz").await?, None);
    let gone = entry(a, "folder.deleted").await?;
    let sees = async || -> laravel::Result<bool> {
        let entries = activity::entries(a, maria.id, held, 100).await?;
        Ok(entries.iter().any(|one| [gone, deleted].contains(&one.id)))
    };
    assert!(!sees().await?, "it says a Confidential folder was there");
    let id = str::ulid();
    tenancy::within(a, async |tx| {
        db::query!(
            tx,
            "INSERT INTO deletions_due (company_id, id, kind, item_id, category)
             VALUES ({a}, {id}, 'entry', {gone}, 'erasure')"
        )
        .insert()
        .await?;
        db::query!(tx, "SELECT erase_details(ARRAY[{gone}]::varchar[])")
            .statement()
            .await
    })
    .await?;
    assert_eq!(holding(a, "Case of Juan").await?, 0);
    assert!(!sees().await?);

    let (lease, _, draft) = lease(&office);
    let labels = SentLabels {
        revision_label: Some(Some("For Juan")),
        issue_status: None,
    };
    versions::label(a, maria.id, draft, labels).await?;
    trash_version(a, draft, maria.id).await?;
    trash::delete_version(&proof, a, maria.id, held, draft, clean_up, "Of Juan").await?;
    let says = entry(a, "version.permanently_deleted").await?;
    let reader = activity::Reader {
        user: maria.id,
        abilities: held,
    };
    personal_data::erase_details(&proof, a, reader, &[says]).await?;
    assert_eq!(holding(a, "For Juan").await?, 1);
    trash_document(a, lease, maria.id).await?;
    trash::delete_document(&proof, a, maria.id, held, lease, Category::Erasure, "Asked").await?;
    assert_eq!(holding(a, "For Juan").await?, 0);
    let checked = chain::check(a, &BTreeSet::new()).await?;
    assert!(checked.broken.is_none(), "{:?}", checked.broken);
    let _ = (app, refused("role").await?);
    Ok(())
}

/// The app's own database role cannot erase what the ledger does not have,
/// what stays, or a Contact that is not deleted, and cannot bring one back.
#[laravel::test]
async fn the_database_refuses_an_erasure_that_is_not_one(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, &office.pair.both);
    let id = contact(&app, (maria, a), person(PERSON)).await?;
    let added = entry(a, "contact.added").await?;
    let role = fixtures::role(a, "Copier", &["use"]).await?;
    app::roles::change_member_role(&reentered(), a, maria.id, office.vera.id, role).await?;
    let rights = entry(a, "member.role_changed").await?;
    let noted = async |tx: &mut db::Transaction<'_>, kind: &str, item: Ulid, category: &str| {
        let id = str::ulid();
        db::query!(
            tx,
            "INSERT INTO deletions_due (company_id, id, kind, item_id, category)
             VALUES ({a}, {id}, {kind}, {item}, {category})"
        )
        .insert()
        .await
        .map(|_| ())
    };
    let kept = "an erasure is kept outside the database too";
    for (note, what, why) in [
        (None, "details", kept),
        (Some(("entry", rights, "erasure")), "details", kept),
        (Some(("entry", added, "clean_up")), "details", kept),
        (Some(("contact", added, "erasure")), "details", kept),
        (
            Some(("entry", rights, "erasure")),
            "rights",
            "the details of such an entry stay",
        ),
        (None, "contact", kept),
        (
            Some(("contact", id, "erasure")),
            "contact",
            "only a deleted Contact can be erased",
        ),
    ] {
        let refused = tenancy::within(a, async |tx| {
            if let Some((kind, item, category)) = note {
                noted(tx, kind, item, category).await?;
            }
            match what {
                "details" => {
                    db::query!(tx, "SELECT erase_details(ARRAY[{added}]::varchar[])")
                        .statement()
                        .await
                }
                "rights" => {
                    db::query!(tx, "SELECT erase_details(ARRAY[{rights}]::varchar[])")
                        .statement()
                        .await
                }
                _ => {
                    db::query!(tx, "SELECT erase_contact({id})")
                        .statement()
                        .await
                }
            }
        })
        .await;
        let refused = format!("{:#}", refused.expect_err("refused"));
        assert!(refused.contains(why), "{what} {note:?}: {refused}");
    }

    app::contacts::set_deleted(a, maria.id, id, true).await?;
    personal_data::erase_contact(&reentered(), a, maria.id, id).await?;
    for (change, why) in [
        (
            "UPDATE contacts SET name = 'Juan dela Cruz'",
            "contacts_erased_holds_nothing",
        ),
        (
            "UPDATE contacts SET phone = '0917'",
            "contacts_erased_holds_nothing",
        ),
        (
            "UPDATE contacts SET deleted_at = NULL, deleted_by = NULL",
            "contacts_erased_holds_nothing",
        ),
        ("UPDATE contacts SET erased_at = NULL", "permission denied"),
    ] {
        let refused = tenancy::within(a, async |tx| tx.query(change).unprepared().await).await;
        let refused = format!("{:#}", refused.expect_err("refused"));
        assert!(refused.contains(why), "{change}: {refused}");
    }
    Ok(())
}

/// Which entries keep their details whatever a person asks: a new kind of
/// entry is in one of the two on purpose.
#[laravel::test]
async fn what_stays_in_the_log_is_decided(_app: Application) -> laravel::Result<()> {
    let mut stay = Vec::new();
    for &(action, _) in ACTIONS {
        let erasable: Option<bool> = db::query!("SELECT details_can_be_erased({action})")
            .scalar()
            .await?;
        if erasable != Some(true) {
            stay.push(action);
        }
    }
    stay.sort_unstable();
    assert_eq!(stay, STAY);
    Ok(())
}

/// The log is looked through 5,000 entries at a time, the newest first: one
/// far down is found though none of the first can be told of (Q3).
#[laravel::test]
async fn an_entry_far_down_the_log_is_found(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, &office.pair.both);
    let closed = document(a, office.personnel, "Review", office.jose.id).await?;
    let ang = fixtures::contact(a, "Ang Realty", None, maria.id).await?;
    let by = maria.id;
    for (action, kind, about, many) in [
        ("contact.changed", "contact", ang, 1),
        ("document.details_changed", "document", closed, 5001),
    ] {
        db::query!(
            "SELECT count(activity_add({a}, new_ulid(), {by}, {action}, {kind}, {about},
                                       jsonb_build_object('new', jsonb_build_object('name', 'Rosalinda Bituin'))))
             FROM generate_series(1, {many})"
        )
        .select()
        .await?;
        db::query!("SELECT chain_new_entries()").select().await?;
    }
    let report = found(&app, (maria, a), "Rosalinda Bituin").await;
    assert_eq!(each(&report, "entries", "action"), ["contact.changed"]);
    assert_eq!(report["more_entries"], json!(false));
    Ok(())
}
