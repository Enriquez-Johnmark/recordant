//! Checklists (W10.3, D-231): the Document types a Contact or a Project
//! should have, kept by admins, and what is missing, worked out for whoever
//! reads it from the Documents they can open.

mod support;

use app::links::To;
use app::models::User;
use app::testing::fixtures;
use laravel::db;
use laravel::str::{self, Ulid};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::folders::{Office, in_a, logged, office, refused};
use support::trash::{filed, trash_document};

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

async fn prop(app: &Application, office: &Office, user: &User, uri: &str, name: &str) -> Value {
    let page = app
        .get(uri)
        .acting_as(user)
        .with_session(in_a(office))
        .await;
    page.assert_ok();
    page.assert_inertia()
        .prop(name)
        .cloned()
        .unwrap_or(Value::Null)
}

/// How each type of the page's checklist stands for `user`: "type standing".
async fn standing(app: &Application, office: &Office, user: &User, uri: &str) -> Vec<String> {
    let list = prop(app, office, user, uri, "checklist").await;
    list["types"]
        .as_array()
        .expect("types")
        .iter()
        .map(|one| {
            ["name", "standing"]
                .map(|key| one[key].as_str().expect(key))
                .join(" ")
        })
        .collect()
}

/// A Document of `document_type` in `folder`, linked to a Project; the first
/// Version is a Draft.
async fn linked(
    office: &Office,
    folder: Ulid,
    document_type: Ulid,
    project: Ulid,
) -> laravel::Result<(Ulid, Ulid)> {
    let (a, by) = (office.pair.a.company, office.jose.id);
    let document = filed(a, folder, "A Document", by).await?;
    db::query!("UPDATE documents SET document_type_id = {document_type} WHERE id = {document}")
        .update()
        .await?;
    let id = str::ulid();
    db::query!(
        "INSERT INTO document_links (company_id, id, document_id, type_id, project_id, created_by)
         SELECT {a}, {id}, {document}, id, {project}, {by} FROM link_types WHERE company_id = {a} AND name = 'About'"
    )
    .insert()
    .await?;
    let version: Option<Ulid> = db::query!(
        "SELECT id FROM versions WHERE document_id = {document} ORDER BY number LIMIT 1"
    )
    .scalar()
    .await?;
    let version = match version {
        Some(version) => version,
        None => fixtures::version(a, document, by).await?,
    };
    Ok((document, version))
}

/// The roadmap's second criterion.
#[laravel::test]
async fn it_shows_which_required_types_are_missing_for_a_project(
    app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let (jose, pia, vera, maria) = (&office.jose, &office.pia, &office.vera, &office.pair.both);
    let a = office.pair.a.company;
    let project = fixtures::project(a, "Makati fit-out", None, None, jose.id).await?;
    let uri = format!("/projects/{project}");
    assert_eq!(
        prop(&app, &office, jose, &uri, "checklist").await["chosen"],
        Value::Null
    );
    let mut types = Vec::new();
    for name in ["A plan", "B permit", "C contract", "D receipt"] {
        types.push(fixtures::custom_type(a, name, "Number").await?.0);
    }
    let list = fixtures::checklist(a, "Fit-out", To::Project, &types, maria.id).await?;
    send(
        &app,
        &office,
        jose,
        &format!("{uri}/checklist"),
        json!({ "checklist": list }),
    )
    .await
    .assert_redirect_to(&uri);

    let missing = [
        "A plan missing",
        "B permit missing",
        "C contract missing",
        "D receipt missing",
    ];
    for person in [jose, pia, vera, maria] {
        assert_eq!(standing(&app, &office, person, &uri).await, missing);
    }

    // There with an Official Version, and not as a Draft alone.
    let (plan, version) = linked(&office, office.contracts, types[0], project).await?;
    assert_eq!(standing(&app, &office, jose, &uri).await, missing);
    fixtures::state(a, version, "official").await?;
    // One in a Folder that Pia cannot open, which nothing says to her.
    let (_, hidden) = linked(&office, office.payroll, types[1], project).await?;
    fixtures::state(a, hidden, "official").await?;
    // Past its day, and then with another beside it that is not.
    let (old, version) = linked(&office, office.contracts, types[2], project).await?;
    fixtures::state(a, version, "official").await?;
    db::query!("UPDATE documents SET expiry_date = '2020-01-01' WHERE id = {old}")
        .update()
        .await?;
    // One of another Project does not count.
    let other = fixtures::project(a, "Cebu fit-out", None, None, jose.id).await?;
    let (_, version) = linked(&office, office.contracts, types[3], other).await?;
    fixtures::state(a, version, "official").await?;

    let all = [
        "A plan there",
        "B permit there",
        "C contract expired",
        "D receipt missing",
    ];
    let hers = [
        "A plan there",
        "B permit missing",
        "C contract expired",
        "D receipt missing",
    ];
    assert_eq!(standing(&app, &office, jose, &uri).await, all);
    assert_eq!(standing(&app, &office, maria, &uri).await, all);
    assert_eq!(standing(&app, &office, pia, &uri).await, hers);
    assert_eq!(standing(&app, &office, vera, &uri).await, missing);

    let (_, version) = linked(&office, office.contracts, types[2], project).await?;
    fixtures::state(a, version, "official").await?;
    assert_eq!(
        standing(&app, &office, jose, &uri).await[2],
        "C contract there"
    );
    let contracts = types[2];
    let today = laravel::time::Timestamp::now().in_tz("Asia/Manila")?.date();
    db::query!("UPDATE documents SET expiry_date = {today} WHERE company_id = {a} AND document_type_id = {contracts}")
        .update()
        .await?;
    assert_eq!(
        standing(&app, &office, jose, &uri).await[2],
        "C contract there",
        "one expires the day after"
    );

    // In Trash it is missing again, and with its Official Version withdrawn.
    trash_document(a, plan, maria.id).await?;
    assert_eq!(
        standing(&app, &office, jose, &uri).await[0],
        "A plan missing"
    );
    fixtures::state(a, hidden, "withdrawn").await?;
    assert_eq!(
        standing(&app, &office, jose, &uri).await[1],
        "B permit missing"
    );
    Ok(())
}

#[laravel::test]
async fn whoever_may_change_a_record_gives_it_a_list(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (jose, vera, maria) = (&office.jose, &office.vera, &office.pair.both);
    let a = office.pair.a.company;
    let contact = fixtures::contact(a, "Ang Realty", None, jose.id).await?;
    let permit = fixtures::preset_type(a, "permit_licence").await?;
    let first = fixtures::checklist(a, "Supplier", To::Contact, &[permit], maria.id).await?;
    let second = fixtures::checklist(a, "Client", To::Contact, &[permit], maria.id).await?;
    let uri = format!("/contacts/{contact}");
    let give = async |user: &User, list: Value| {
        send(
            &app,
            &office,
            user,
            &format!("{uri}/checklist"),
            json!({ "checklist": list }),
        )
        .await
    };
    give(vera, json!(first)).await.assert_forbidden();
    assert_eq!(refused("folder:contribute").await?.len(), 1);
    // One for Projects, one of the other company, and what is none.
    for wrong in [
        json!(office.pair.a.checklist),
        json!(office.pair.b.checklist),
        json!("nothing"),
    ] {
        give(jose, wrong).await.assert_invalid(&["checklist"]);
    }
    give(jose, json!(first)).await.assert_redirect();
    give(jose, json!(first)).await.assert_redirect();
    give(jose, json!(second)).await.assert_redirect();
    let page = prop(&app, &office, jose, &uri, "checklist").await;
    assert_eq!(page["name"], json!("Client"));
    let offered: Vec<_> = page["offered"]
        .as_array()
        .expect("lists")
        .iter()
        .map(|one| one["name"].clone())
        .collect();
    assert_eq!(offered, [json!("Client"), json!("Supplier")]);
    let hers = prop(&app, &office, vera, &uri, "checklist").await;
    assert_eq!(hers["offered"], json!([]));
    assert_eq!(hers["name"], json!("Client"));
    give(jose, Value::Null).await.assert_redirect();
    assert_eq!(
        prop(&app, &office, jose, &uri, "checklist").await["chosen"],
        Value::Null
    );

    let entries = logged(a, "contact.checklist_changed").await?;
    let said: Vec<_> = entries
        .iter()
        .map(|(.., said)| json!([said["old"]["checklist"], said["new"]["checklist"]]))
        .collect();
    assert_eq!(
        said,
        [
            json!([null, "Supplier"]),
            json!(["Supplier", "Client"]),
            json!(["Client", null])
        ]
    );

    // A duplicate's list counts for the Contact it was merged into, which
    // keeps its own before that one.
    let double = fixtures::contact(a, "Ang Realty Inc", None, jose.id).await?;
    send(
        &app,
        &office,
        jose,
        &format!("/contacts/{double}/checklist"),
        json!({ "checklist": first }),
    )
    .await
    .assert_redirect();
    db::query!("UPDATE contacts SET deleted_at = now(), deleted_by = {maria.id}, merged_into = {contact} WHERE id = {double}")
        .update()
        .await?;
    assert_eq!(
        prop(&app, &office, jose, &uri, "checklist").await["name"],
        json!("Supplier")
    );
    give(jose, json!(second)).await.assert_redirect();
    assert_eq!(
        prop(&app, &office, jose, &uri, "checklist").await["name"],
        json!("Client")
    );
    Ok(())
}

#[laravel::test]
async fn admins_keep_the_lists(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (jose, maria) = (&office.jose, &office.pair.both);
    let a = office.pair.a.company;
    let permit = fixtures::preset_type(a, "permit_licence").await?;
    let contract = fixtures::preset_type(a, "contract").await?;
    let add = async |body: Value| send(&app, &office, maria, "/checklists", body).await;
    let good = json!({ "name": " New  supplier ", "is_for": "contact", "types": [permit, contract, permit] });
    send(&app, &office, jose, "/checklists", good.clone())
        .await
        .assert_forbidden();
    add(good).await.assert_redirect_to("/checklists");
    let id: Option<Ulid> = db::query!("SELECT id FROM checklists WHERE company_id = {a} AND name = 'New supplier' AND created_by = {maria.id}")
        .scalar()
        .await?;
    let id = id.expect("the checklist");

    // What is refused: each by its own field.
    let retired = fixtures::custom_type(a, "Telegram", "Number").await?.0;
    db::query!("UPDATE document_types SET retired_at = now() WHERE id = {retired}")
        .update()
        .await?;
    let theirs = office.pair.b.document_types[0];
    for (field, body) in [
        (
            "name",
            json!({ "name": "", "is_for": "contact", "types": [permit] }),
        ),
        (
            "name",
            json!({ "name": "é".repeat(101), "is_for": "contact", "types": [permit] }),
        ),
        (
            "name",
            json!({ "name": "NEW SUPPLIER", "is_for": "contact", "types": [permit] }),
        ),
        ("is_for", json!({ "name": "Else", "types": [permit] })),
        (
            "types",
            json!({ "name": "Else", "is_for": "contact", "types": [] }),
        ),
        (
            "types",
            json!({ "name": "Else", "is_for": "contact", "types": [permit, theirs] }),
        ),
        (
            "types",
            json!({ "name": "Else", "is_for": "contact", "types": [retired] }),
        ),
        (
            "types",
            json!({ "name": "Else", "is_for": "contact", "types": vec![permit; 51] }),
        ),
    ] {
        add(body).await.assert_invalid(&[field]);
    }
    // The same name is free for Projects.
    add(json!({ "name": "New supplier", "is_for": "project", "types": [permit] }))
        .await
        .assert_redirect();

    // Changed for all that have it; a type that was retired stays on it.
    db::query!("UPDATE document_types SET retired_at = now() WHERE id = {contract}")
        .update()
        .await?;
    let uri = format!("/checklists/{id}");
    let change = async |body: Value| send(&app, &office, maria, &uri, body).await;
    change(json!({ "name": "New supplier", "types": [contract, permit] }))
        .await
        .assert_redirect();
    assert!(
        logged(a, "checklist.changed").await?.is_empty(),
        "nothing changed"
    );
    change(json!({ "name": "Supplier", "types": [contract] }))
        .await
        .assert_redirect();
    let entries = logged(a, "checklist.changed").await?;
    assert_eq!(
        entries,
        [(
            id,
            maria.id,
            json!({
                "old": { "name": "New supplier", "types": "Contract / Agreement, Permit / Licence" },
                "new": { "name": "Supplier", "types": "Contract / Agreement" },
            })
        )]
    );
    change(json!({ "name": "Supplier", "types": [permit] }))
        .await
        .assert_redirect();
    change(json!({ "name": "Supplier", "types": [contract] }))
        .await
        .assert_invalid(&["types"]);

    // Deleted, whoever had it has none; and a type on a list is in use.
    let contact = fixtures::contact(a, "Ang Realty", None, jose.id).await?;
    send(
        &app,
        &office,
        jose,
        &format!("/contacts/{contact}/checklist"),
        json!({ "checklist": id }),
    )
    .await
    .assert_redirect();
    app.delete(&uri)
        .acting_as(jose)
        .with_session(in_a(&office))
        .await
        .assert_forbidden();
    app.delete(&uri)
        .acting_as(maria)
        .with_session(in_a(&office))
        .await
        .assert_redirect();
    app.delete(&uri)
        .acting_as(maria)
        .with_session(in_a(&office))
        .await
        .assert_not_found();
    let had: Option<i64> =
        db::query!("SELECT count(*) FROM record_checklists WHERE contact_id = {contact}")
            .scalar()
            .await?;
    assert_eq!(had, Some(0));
    assert_eq!(logged(a, "checklist.deleted").await?.len(), 1);
    Ok(())
}

#[laravel::test]
async fn a_company_has_a_hundred_lists_at_most(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let maria = &office.pair.both;
    let a = office.pair.a.company;
    let permit = fixtures::preset_type(a, "permit_licence").await?;
    // One comes with the look-alikes.
    for n in 1..99 {
        fixtures::checklist(a, &format!("List {n}"), To::Contact, &[permit], maria.id).await?;
    }
    for (name, fits) in [("The hundredth", true), ("One more", false)] {
        let sent = send(
            &app,
            &office,
            maria,
            "/checklists",
            json!({ "name": name, "is_for": "contact", "types": [permit] }),
        )
        .await;
        if fits {
            sent.assert_redirect();
        } else {
            sent.assert_invalid(&["name"]);
        }
    }
    Ok(())
}
