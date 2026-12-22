//! W6.1 (D-163): Contacts. Everyone who works in the company sees them;
//! whoever can file a Document somewhere may change them; only admins
//! delete and restore. A person's TIN is given only to those who may change
//! Contacts, and nothing hints at it to the others.

mod support;

use app::contacts::{NOT_YOURS, STALE};
use app::models::User;
use app::testing::fixtures;
use app::tin::NOT_A_TIN;
use laravel::db;
use laravel::str::Ulid;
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
    contact: &Value,
) -> TestResponse {
    app.post(uri)
        .acting_as(user)
        .with_session(in_a(office))
        .json(contact)
        .await
}

/// The first error of each field in a refused save.
fn errors(response: &TestResponse) -> Value {
    assert_eq!(response.status().as_u16(), 422, "{}", response.text());
    let body: Value = serde_json::from_str(&response.text()).expect("JSON");
    let errors = body["errors"].as_object().expect("errors");
    errors
        .iter()
        .map(|(field, messages)| (field.clone(), messages[0].clone()))
        .collect::<serde_json::Map<_, _>>()
        .into()
}

fn prop(page: &TestResponse, name: &str) -> Value {
    page.assert_ok();
    page.assert_inertia()
        .prop(name)
        .cloned()
        .unwrap_or(Value::Null)
}

/// The names the list shows `user` for `query`.
async fn found(app: &Application, office: &Office, user: &User, query: &str) -> Vec<String> {
    let page = get(app, office, user, &format!("/contacts?{query}")).await;
    prop(&page, "panel")["contacts"]
        .as_array()
        .expect("the Contacts")
        .iter()
        .filter_map(|contact| contact["name"].as_str().map(ToOwned::to_owned))
        .collect()
}

/// The Contact of company A named `name`.
async fn named(office: &Office, name: &str) -> laravel::Result<Ulid> {
    let a = office.pair.a.company;
    let id: Option<Ulid> =
        db::query!("SELECT id FROM contacts WHERE company_id = {a} AND name = {name}")
            .scalar()
            .await?;
    Ok(id.expect("the Contact"))
}

fn ana() -> Value {
    json!({
        "name": "  Ana   Reyes ",
        "kind": "person",
        "client": true,
        "tin": "012-345-678-000",
        "address": " 12 Mabini St \n\n Quezon  City ",
        "email": "ana@example.test",
        "phone": "0917 555 0100",
        "people": [
            { "name": "", "job": " ", "email": null },
            { "name": "Ben Cruz", "job": "Assistant", "email": "ben@example.test", "phone": "" },
        ],
    })
}

#[laravel::test]
async fn a_contact_is_added_tidy_and_logged(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, jose) = (office.pair.a.company, &office.jose);
    send(&app, &office, jose, "/contacts", &ana())
        .await
        .assert_redirect();
    let id = named(&office, "Ana Reyes").await?;

    let page = get(&app, &office, jose, &format!("/contacts/{id}")).await;
    let contact = prop(&page, "contact");
    for (field, value) in [
        ("kind", json!("person")),
        ("client", json!(true)),
        ("supplier", json!(false)),
        ("tin", json!("01234567800000")),
        ("tin_recorded", json!(true)),
        ("address", json!("12 Mabini St\nQuezon City")),
        ("email", json!("ana@example.test")),
        ("phone", json!("0917 555 0100")),
        ("revision", json!(1)),
        ("imported", json!(false)),
        (
            "people",
            json!([{ "name": "Ben Cruz", "job": "Assistant", "email": "ben@example.test", "phone": null }]),
        ),
    ] {
        assert_eq!(contact[field], value, "{field}");
    }
    assert_eq!(contact["added_by"]["name"], json!("Jose Reyes"));

    let entries = logged(a, "contact.added").await?;
    let [(subject, actor, payload)] = entries.as_slice() else {
        panic!("not one entry: {entries:?}");
    };
    assert_eq!((*subject, *actor), (id, jose.id));
    assert_eq!(payload["tin"], json!("01234567800000"));
    assert_eq!(payload["people"][0]["name"], json!("Ben Cruz"));
    let activity = prop(&page, "activity");
    assert_eq!(activity["entries"][0]["action"], json!("contact.added"));
    assert_eq!(activity["entries"][0]["did"], json!("added it"));
    Ok(())
}

#[laravel::test]
async fn what_does_not_fit_is_said_field_by_field(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let jose = &office.jose;
    let long = "x".repeat(201);
    let refused = send(&app, &office, jose, "/contacts", &json!({
        "name": long, "tin": "12-34", "email": "ana at example", "address": "a\u{0007}b", "phone": "1".repeat(51),
        "people": [{ "job": "Accounts", "email": "@x.y" }, { "name": "Bo", "email": "bo@x" }],
    }))
    .await;
    assert_eq!(
        errors(&refused),
        json!({
            "name": "Use 200 characters or fewer.",
            "kind": "Choose Organisation, Person or Government agency.",
            "tin": NOT_A_TIN,
            "address": "This has a character that cannot be kept. Type it again.",
            "email": "Enter an email address, such as ana@example.com.",
            "phone": "Use 50 characters or fewer.",
            "people.0.name": "Enter this contact person’s name.",
            "people.0.email": "Enter an email address, such as ana@example.com.",
            "people.1.email": "Enter an email address, such as ana@example.com.",
        })
    );
    let refused = send(
        &app,
        &office,
        jose,
        "/contacts",
        &json!({ "name": " ", "kind": "robot" }),
    )
    .await;
    assert_eq!(
        errors(&refused),
        json!({ "name": "Enter the name.", "kind": "Choose Organisation, Person or Government agency." })
    );
    let crowd = vec![json!({ "name": "Someone" }); 21];
    let crowded = json!({ "name": "Crowd", "kind": "agency", "people": crowd });
    let refused = send(&app, &office, jose, "/contacts", &crowded).await;
    assert_eq!(
        errors(&refused),
        json!({ "people": "A Contact can have up to 20 contact persons." })
    );
    let twenty = json!({ "name": "Crowd", "kind": "agency", "people": crowd[..20] });
    send(&app, &office, jose, "/contacts", &twenty)
        .await
        .assert_redirect();
    assert_eq!(
        found(&app, &office, jose, "").await,
        ["Crowd", "Santos Hardware"]
    );
    Ok(())
}

/// An owner and their shop can share a TIN, so it is a warning (D-163).
#[laravel::test]
async fn one_already_there_is_a_warning_and_can_be_saved_anyway(
    app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let jose = &office.jose;
    // Company B holds the same Contact, and a deleted one of A's is no
    // reason to warn.
    let warned = async |name: &str, tin: &str| {
        let sent = json!({ "name": name, "kind": "organisation", "tin": tin });
        let response = send(&app, &office, jose, "/contacts", &sent).await;
        errors(&response)["already_there"].clone()
    };
    assert_eq!(
        warned("santos  HARDWARE", "").await,
        json!("There is already a Contact “Santos Hardware”.")
    );
    // Without its branch it is the head office's all the same.
    assert_eq!(
        warned("Santos", "123-456-789").await,
        json!("The Contact “Santos Hardware” already has this TIN.")
    );
    assert_eq!(
        warned("Santos Hardware", "123456789000").await,
        json!("There is already a Contact “Santos Hardware” with this name and TIN.")
    );
    for sent in [
        json!({ "name": "Santos Branch", "kind": "organisation", "tin": "123-456-789-001" }),
        json!({ "name": "Old Supplier", "kind": "organisation" }),
        json!({ "name": "Santos Hardware", "kind": "organisation", "tin": "123456789", "anyway": true }),
    ] {
        send(&app, &office, jose, "/contacts", &sent)
            .await
            .assert_redirect();
    }
    assert_eq!(
        warned("Santos Branch", "123-456-789-00000").await,
        json!("There is already a Contact “Santos Branch”, and “Santos Hardware” has this TIN.")
    );
    // The other way round too: the one there has no branch.
    let short = json!({ "name": "Reyes Store", "kind": "organisation", "tin": "987-654-321" });
    send(&app, &office, jose, "/contacts", &short)
        .await
        .assert_redirect();
    assert_eq!(
        warned("Reyes", "987-654-321-000").await,
        json!("The Contact “Reyes Store” already has this TIN.")
    );
    assert_eq!(
        found(&app, &office, jose, "").await,
        [
            "Old Supplier",
            "Reyes Store",
            "Santos Branch",
            "Santos Hardware",
            "Santos Hardware"
        ]
    );
    Ok(())
}

#[laravel::test]
async fn a_change_logs_only_what_changed(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, jose) = (office.pair.a.company, &office.jose);
    let id = office.pair.a.contacts[0];
    let uri = format!("/contacts/{id}");
    let shown = prop(&get(&app, &office, jose, &uri).await, "contact");
    let mut sent = json!({
        "revision": shown["revision"], "name": shown["name"], "kind": shown["kind"], "supplier": true,
        "tin": shown["tin"], "people": shown["people"],
    });
    // Nothing changed: nothing written.
    send(&app, &office, jose, &uri, &sent)
        .await
        .assert_redirect();
    assert_eq!(logged(a, "contact.changed").await?, []);

    sent["phone"] = json!("(02) 8555 0100");
    sent["tin"] = json!("123-456-789-002");
    sent["people"] = json!([{ "name": "Mel Tan" }, { "name": "Liza Tan", "job": "Accounts" }]);
    send(&app, &office, jose, &uri, &sent)
        .await
        .assert_redirect();
    let liza = json!({ "name": "Liza Tan", "job": "Accounts", "email": null, "phone": null });
    let mel = json!({ "name": "Mel Tan", "job": null, "email": null, "phone": null });
    let change = json!({
        "old": { "phone": null, "tin": "12345678900000", "people": [liza] },
        "new": { "phone": "(02) 8555 0100", "tin": "12345678900002", "people": [mel, liza] },
    });
    assert_eq!(
        logged(a, "contact.changed").await?,
        [(id, jose.id, change.clone())]
    );
    let page = get(&app, &office, jose, &uri).await;
    let contact = prop(&page, "contact");
    assert_eq!(contact["revision"], json!(2));
    assert_eq!(contact["people"], json!([mel, liza]));
    assert_eq!(
        prop(&page, "activity")["entries"][0]["changes"],
        json!([
            { "label": "TIN", "from": "123-456-789-00000", "to": "123-456-789-00002" },
            { "label": "Phone", "from": null, "to": "(02) 8555 0100" },
            { "label": "Contact persons", "from": "Liza Tan, Accounts", "to": "Mel Tan; Liza Tan, Accounts" },
        ])
    );

    // From the page as it was before: refused, and nothing is lost.
    sent["phone"] = json!("changed again");
    let stale = send(&app, &office, jose, &uri, &sent).await;
    assert_eq!(errors(&stale), json!({ "revision": STALE }));
    let nothing = json!({ "name": "Santos", "kind": "agency" });
    let stale = send(&app, &office, jose, &uri, &nothing).await;
    assert_eq!(errors(&stale), json!({ "revision": STALE }));
    assert_eq!(logged(a, "contact.changed").await?.len(), 1);

    // Its own name is no surprise; another's is.
    fixtures::contact(a, "Bayani Trading", None, jose.id).await?;
    sent["revision"] = json!(2);
    sent["name"] = json!("BAYANI trading");
    let warned = send(&app, &office, jose, &uri, &sent).await;
    assert_eq!(
        errors(&warned),
        json!({ "already_there": "There is already a Contact “Bayani Trading”." })
    );
    sent["name"] = json!("SANTOS HARDWARE");
    send(&app, &office, jose, &uri, &sent)
        .await
        .assert_redirect();
    // What was there before the change does not warn again.
    sent["revision"] = json!(3);
    fixtures::contact(a, "Santos Hardware", None, jose.id).await?;
    sent["phone"] = json!("");
    send(&app, &office, jose, &uri, &sent)
        .await
        .assert_redirect();
    assert_eq!(logged(a, "contact.changed").await?.len(), 3);
    Ok(())
}

/// D-163: whoever can file a Document somewhere, and admins.
#[laravel::test]
async fn only_those_who_can_file_change_contacts(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, vera) = (office.pair.a.company, &office.vera);
    let id = office.pair.a.contacts[0];
    let sent = json!({ "revision": 1, "name": "Taken over", "kind": "agency" });
    for uri in ["/contacts".to_owned(), format!("/contacts/{id}")] {
        let response = send(&app, &office, vera, &uri, &sent).await;
        assert_eq!(response.status().as_u16(), 403, "{uri}");
        assert!(response.text().contains(NOT_YOURS), "{}", response.text());
    }
    assert_eq!(refused("folder:contribute").await?.len(), 2);
    assert_eq!(
        refused("folder:contribute").await?[0],
        (Some(vera.id), Some(a))
    );
    // Only an admin deletes, restores and sees what is deleted.
    let gone = office.pair.a.contacts[1];
    let session = in_a(&office);
    for (method, uri) in [
        ("DELETE", format!("/contacts/{id}")),
        ("POST", format!("/contacts/{gone}/restore")),
        ("GET", "/contacts/deleted".to_owned()),
        ("GET", "/contacts/import".to_owned()),
    ] {
        let request = match method {
            "DELETE" => app.delete(&uri),
            "POST" => app.post(&uri),
            _ => app.get(&uri),
        };
        let response = request
            .acting_as(&office.jose)
            .with_session(session.clone())
            .await;
        assert_eq!(response.status().as_u16(), 403, "{method} {uri}");
    }
    assert_eq!(refused("ability:admin").await?.len(), 4);
    let page = get(&app, &office, vera, &format!("/contacts/{id}")).await;
    assert_eq!(prop(&page, "contact")["name"], json!("Santos Hardware"));
    assert_eq!(prop(&page, "can_change"), json!(false));

    // Contribute on one Folder is enough.
    fixtures::grant_person(a, office.general, vera.id, "contribute").await?;
    send(
        &app,
        &office,
        vera,
        "/contacts",
        &json!({ "name": "Hers", "kind": "agency" }),
    )
    .await
    .assert_redirect();
    Ok(())
}

/// RA 10173: a TIN of a person is sensitive. Nothing gives it, or lets it be
/// found by trying numbers, to someone who may only look.
#[laravel::test]
async fn a_persons_tin_is_for_those_who_may_change_contacts(
    app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let (jose, vera) = (&office.jose, &office.vera);
    send(&app, &office, jose, "/contacts", &ana())
        .await
        .assert_redirect();
    let id = named(&office, "Ana Reyes").await?;
    let uri = format!("/contacts/{id}");

    let page = get(&app, &office, vera, &uri).await;
    let contact = prop(&page, "contact");
    assert_eq!(contact["tin"], Value::Null);
    assert_eq!(contact["tin_recorded"], json!(true));
    // No history either: it holds the old and new TINs.
    assert_eq!(prop(&page, "activity"), Value::Null);
    page.assert_dont_see("01234567800000");
    page.assert_dont_see("\"activity\"");
    let listed = get(&app, &office, vera, "/contacts").await;
    listed.assert_dont_see("01234567800000");
    let panel = prop(&listed, "panel");
    assert_eq!(panel["contacts"][0]["tin_recorded"], json!(true));
    // An organisation's is no secret.
    assert_eq!(panel["contacts"][1]["tin"], json!("12345678900000"));

    for tin in ["012-345-678-000", "012345678", "012"] {
        let q = format!("q={tin}");
        assert_eq!(found(&app, &office, vera, &q).await, [""; 0], "{tin}");
        assert_eq!(found(&app, &office, jose, &q).await, ["Ana Reyes"], "{tin}");
    }
    assert_eq!(
        found(&app, &office, vera, "q=123-456-789").await,
        ["Santos Hardware"]
    );
    let page = get(&app, &office, jose, &uri).await;
    assert_eq!(prop(&page, "contact")["tin"], json!("01234567800000"));
    Ok(())
}

#[laravel::test]
async fn the_list_finds_filters_and_pages(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, jose) = (office.pair.a.company, &office.jose);
    let sent = json!({ "name": "BIR Quezon City", "kind": "agency", "client": true });
    send(&app, &office, jose, "/contacts", &sent)
        .await
        .assert_redirect();
    let mut ben = ana();
    ben["supplier"] = json!(true);
    send(&app, &office, jose, "/contacts", &ben)
        .await
        .assert_redirect();
    for (query, expected) in [
        ("", vec!["Ana Reyes", "BIR Quezon City", "Santos Hardware"]),
        ("q=quezon", vec!["BIR Quezon City"]),
        // By who to ask for there, and by a whole TIN however it is written.
        ("q=liza", vec!["Santos Hardware"]),
        ("q=123456789000", vec!["Santos Hardware"]),
        ("q=123-456-789-00000", vec!["Santos Hardware"]),
        ("q=123-456-789-001", vec![]),
        // Too short to be a TIN, and no wildcards.
        ("q=12", vec![]),
        ("q=%25", vec![]),
        ("kind=agency", vec!["BIR Quezon City"]),
        ("role=client", vec!["Ana Reyes", "BIR Quezon City"]),
        ("role=supplier", vec!["Ana Reyes", "Santos Hardware"]),
        ("role=client&kind=person", vec!["Ana Reyes"]),
        // What does not fit is passed over.
        (
            "kind=robot&role=x&page=x",
            vec!["Ana Reyes", "BIR Quezon City", "Santos Hardware"],
        ),
        (
            "page=9",
            vec!["Ana Reyes", "BIR Quezon City", "Santos Hardware"],
        ),
        (
            "q=%00",
            vec!["Ana Reyes", "BIR Quezon City", "Santos Hardware"],
        ),
    ] {
        assert_eq!(found(&app, &office, jose, query).await, expected, "{query}");
    }

    // One kept without its branch is the head office's.
    fixtures::contact(a, "Short", Some("987654321"), jose.id).await?;
    for (query, expected) in [
        ("q=987-654-321-000", vec!["Short"]),
        ("q=987-654-321", vec!["Short"]),
        ("q=987-654-321-001", vec![]),
    ] {
        assert_eq!(found(&app, &office, jose, query).await, expected, "{query}");
    }

    for number in 1..=50 {
        fixtures::contact(a, &format!("Shop {number:02}"), None, jose.id).await?;
    }
    let page = get(&app, &office, jose, "/contacts?page=2").await;
    let panel = prop(&page, "panel");
    for (field, value) in [("total", 54), ("page", 2), ("per_page", 50)] {
        assert_eq!(panel[field], json!(value), "{field}");
    }
    assert_eq!(
        found(&app, &office, jose, "page=2").await,
        ["Shop 48", "Shop 49", "Shop 50", "Short"]
    );
    let none = prop(
        &get(&app, &office, jose, "/contacts?q=nobody").await,
        "panel",
    );
    assert_eq!((&none["total"], &none["any"]), (&json!(0), &json!(true)));
    Ok(())
}

#[laravel::test]
async fn an_admin_deletes_and_restores(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, &office.pair.both);
    let [id, gone] = [office.pair.a.contacts[0], office.pair.a.contacts[1]];
    let uri = format!("/contacts/{id}");
    let delete = async || {
        app.delete(&uri)
            .acting_as(maria)
            .with_session(in_a(&office))
            .await
    };
    delete().await.assert_redirect_to("/contacts");
    let session = in_a(&office);
    assert_eq!(found(&app, &office, maria, "").await, [""; 0]);
    let panel = prop(&get(&app, &office, maria, "/contacts").await, "panel");
    assert_eq!(panel["any"], json!(false));
    // It is nowhere else now.
    get(&app, &office, maria, &uri).await.assert_not_found();
    let sent = json!({ "revision": 1, "name": "Back", "kind": "agency" });
    send(&app, &office, maria, &uri, &sent)
        .await
        .assert_not_found();
    delete().await.assert_not_found();

    let listed = prop(
        &get(&app, &office, maria, "/contacts/deleted").await,
        "contacts",
    );
    let names: Vec<&Value> = listed
        .as_array()
        .into_iter()
        .flatten()
        .map(|contact| &contact["name"])
        .collect();
    assert_eq!(names, ["Santos Hardware", "Old Supplier"]);
    assert_eq!(listed[0]["by"], json!("Maria Santos"));

    let restore = async |id: Ulid| {
        app.post(format!("/contacts/{id}/restore"))
            .acting_as(maria)
            .with_session(session.clone())
            .await
    };
    restore(id).await.assert_redirect_to("/contacts/deleted");
    restore(id).await.assert_not_found();
    restore(gone).await.assert_redirect();
    assert_eq!(
        found(&app, &office, maria, "").await,
        ["Old Supplier", "Santos Hardware"]
    );
    let name = json!({ "name": "Santos Hardware" });
    assert_eq!(
        logged(a, "contact.deleted").await?,
        [(id, maria.id, name.clone())]
    );
    assert_eq!(
        logged(a, "contact.restored").await?[0],
        (id, maria.id, name)
    );
    Ok(())
}

/// The Activity page (W5.4) names the Contact, with its page while it has
/// one, and can be narrowed to it.
#[laravel::test]
async fn the_activity_page_names_the_contact(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let maria = &office.pair.both;
    send(&app, &office, maria, "/contacts", &ana())
        .await
        .assert_redirect();
    let ana = named(&office, "Ana Reyes").await?;
    let gone = office.pair.a.contacts[0];
    app.delete(format!("/contacts/{gone}"))
        .acting_as(maria)
        .with_session(in_a(&office))
        .await
        .assert_redirect();
    let about = async |query: String| {
        let page = get(&app, &office, maria, &format!("/activity?{query}")).await;
        let entries = prop(&page, "entries");
        let about = entries
            .as_array()
            .expect("entries")
            .iter()
            .map(|entry| (entry["did"].clone(), entry["about"].clone()))
            .collect::<Vec<_>>();
        (about, prop(&page, "about"))
    };
    let added = (
        json!("added it"),
        json!({ "id": ana, "name": "Ana Reyes", "href": format!("/contacts/{ana}") }),
    );
    let deleted = (
        json!("deleted it"),
        json!({ "id": gone, "name": "Santos Hardware", "href": null }),
    );
    assert_eq!(
        about("kind=contacts".to_owned()).await.0,
        [deleted.clone(), added.clone()]
    );
    assert_eq!(
        about(format!("about={ana}")).await,
        (vec![added], json!({ "name": "Ana Reyes" }))
    );
    Ok(())
}

/// The history shows more on demand, newest first.
#[laravel::test]
async fn a_long_history_comes_in_parts(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (jose, id) = (&office.jose, office.pair.a.contacts[0]);
    let uri = format!("/contacts/{id}");
    for revision in 1..=21 {
        let sent = json!({
            "revision": revision, "name": "Santos Hardware", "kind": "organisation", "phone": revision.to_string(),
        });
        send(&app, &office, jose, &uri, &sent)
            .await
            .assert_redirect();
    }
    let activity = prop(&get(&app, &office, jose, &uri).await, "activity");
    let entries = activity["entries"].as_array().expect("entries");
    assert_eq!((entries.len(), &activity["more"]), (20, &json!(40)));
    assert_eq!(
        entries[0]["changes"],
        json!([{ "label": "Phone", "from": "20", "to": "21" }])
    );
    let all = get(&app, &office, jose, &format!("{uri}?entries=40")).await;
    let activity = prop(&all, "activity");
    assert_eq!(activity["more"], Value::Null);
    assert_eq!(activity["entries"].as_array().map(Vec::len), Some(21));
    Ok(())
}

/// The database holds the rules too, checked as the app role.
#[laravel::test]
async fn the_database_refuses_what_the_code_never_asks(_app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, b, by) = (office.pair.a.company, office.pair.b.company, office.jose.id);
    let (ours, theirs) = (office.pair.a.contacts[0], office.pair.b.contacts[0]);
    let run = async |sql: String| {
        app::tenancy::within(a, async |tx| {
            tx.query(db::AssertSqlSafe(sql)).unprepared().await
        })
        .await
        .err()
        .map(|error| format!("{error:#}"))
        .unwrap_or_default()
    };
    let new = laravel::str::ulid();
    let insert = |company: Ulid, columns: &str, values: &str| {
        format!(
            "INSERT INTO contacts (company_id, id, created_by, {columns}) VALUES ('{company}', '{new}', {by}, {values})"
        )
    };
    let person = |company: Ulid, contact: Ulid, place: i32| {
        format!(
            "INSERT INTO contact_people (company_id, id, contact_id, place, name)
             VALUES ('{company}', '{new}', '{contact}', {place}, 'Ben')"
        )
    };
    for (sql, reason) in [
        (
            insert(b, "name, kind", "'x', 'person'"),
            "row-level security",
        ),
        (
            insert(a, "name, kind", "' x', 'person'"),
            "contacts_name_is_tidy",
        ),
        (
            insert(a, "name, kind", "'x', 'robot'"),
            "contacts_kind_is_known",
        ),
        (
            insert(a, "name, kind, tin", "'x', 'person', '123456789000'"),
            "contacts_tin_is_digits",
        ),
        (
            insert(a, "name, kind, deleted_at", "'x', 'person', now()"),
            "contacts_deleted_by_someone",
        ),
        (person(b, theirs, 2), "row-level security"),
        (person(a, theirs, 1), "contact_people_of_a_contact"),
        (person(a, ours, 1), "contact_people_one_a_place"),
        (person(a, ours, 21), "contact_people_at_most_twenty"),
        ("DELETE FROM contacts".to_owned(), "permission denied"),
        (
            "UPDATE contacts SET created_by = 1".to_owned(),
            "permission denied",
        ),
        (
            "UPDATE contact_people SET name = 'x'".to_owned(),
            "permission denied",
        ),
    ] {
        let error = run(sql.clone()).await;
        assert!(error.contains(reason), "{sql}: {error}");
    }
    // Company B's are not there at all.
    let seen: Option<i64> = app::tenancy::within(a, async |tx| {
        db::query!(
            tx,
            "SELECT (SELECT count(*) FROM contacts) + (SELECT count(*) FROM contact_people)"
        )
        .scalar()
        .await
    })
    .await?;
    assert_eq!(seen, Some(4));
    Ok(())
}
