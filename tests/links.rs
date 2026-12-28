//! Links (W6.3, D-019, D-069, D-120, D-179): one Document belongs to many
//! Contacts and Projects and is kept once; who sees, adds and removes a
//! Link; what a deleted Contact or Project leaves; and the company's own
//! list of types.

mod support;

use app::abilities;
use app::links::{
    self, ALREADY, CHOOSE, CHOOSE_TYPE, FOR_WHAT, NAME_TAKEN, TOO_MANY, TOO_MANY_TYPES,
};
use app::models::User;
use app::tenancy;
use app::testing::{fixtures, reentered};
use laravel::db;
use laravel::str::{self, Ulid};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::folders::{Office, in_a, logged, office, refused};
use support::trash::{filed, lease, trash_document, whole};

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

/// Link `document` to a Contact or Project as `user`.
async fn link(
    app: &Application,
    office: &Office,
    user: &User,
    document: Ulid,
    (to, id, link_type): (&str, Ulid, Ulid),
) -> TestResponse {
    let body = json!({ "to": to, "id": id, "link_type": link_type });
    send(
        app,
        office,
        user,
        &format!("/documents/{document}/links"),
        &body,
    )
    .await
}

async fn unlink(
    app: &Application,
    office: &Office,
    user: &User,
    document: Ulid,
    link: Ulid,
) -> TestResponse {
    app.delete(format!("/documents/{document}/links/{link}"))
        .acting_as(user)
        .with_session(in_a(office))
        .await
}

fn prop(page: &TestResponse, name: &str) -> Value {
    page.assert_ok();
    page.assert_inertia()
        .prop(name)
        .cloned()
        .unwrap_or(Value::Null)
}

/// The Links on the page of `document`: type, kind, name and whether what it
/// points to is deleted.
async fn shown(app: &Application, office: &Office, user: &User, document: Ulid) -> Value {
    let page = get(app, office, user, &format!("/documents/{document}")).await;
    prop(&page, "links")
        .as_array()
        .expect("a list")
        .iter()
        .map(|one| {
            json!([
                one["link_type"],
                one["to"],
                one["name"],
                !one["deleted_at"].is_null()
            ])
        })
        .collect()
}

/// The Link sentences in the Activity panel of `document`, newest first.
async fn told(app: &Application, office: &Office, user: &User, document: Ulid) -> Vec<String> {
    let page = get(app, office, user, &format!("/documents/{document}")).await;
    prop(&page, "activity")["entries"]
        .as_array()
        .expect("entries")
        .iter()
        .filter(|entry| {
            entry["action"]
                .as_str()
                .is_some_and(|action| action.ends_with("linked"))
        })
        .map(|entry| entry["did"].as_str().unwrap_or_default().to_owned())
        .collect()
}

/// The company's Link type with this name.
async fn type_named(company: Ulid, name: &str) -> laravel::Result<Ulid> {
    let id: Option<Ulid> =
        db::query!("SELECT id FROM link_types WHERE company_id = {company} AND name = {name}")
            .scalar()
            .await?;
    Ok(id.expect("the Link type"))
}

/// A company's Links, as (id, document, Contact or Project), oldest first.
async fn kept(company: Ulid) -> laravel::Result<Vec<(Ulid, Ulid, Ulid)>> {
    let rows = db::query!(
        "SELECT id, document_id, coalesce(contact_id, project_id) AS record
         FROM document_links WHERE company_id = {company} ORDER BY id"
    )
    .select()
    .await?;
    rows.iter()
        .map(|row| {
            Ok((
                row.try_get("id")?,
                row.try_get("document_id")?,
                row.try_get("record")?,
            ))
        })
        .collect()
}

async fn count(company: Ulid) -> laravel::Result<i64> {
    let found: Option<i64> =
        db::query!("SELECT count(*) FROM documents WHERE company_id = {company}")
            .scalar()
            .await?;
    Ok(found.unwrap_or_default())
}

#[laravel::test]
async fn one_document_belongs_to_three_contacts_and_a_project_and_is_kept_once(
    app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let jose = &office.jose;
    let (lease, ..) = lease(&office);
    let contract = type_named(a, "Contract of").await?;
    let about = type_named(a, "About").await?;
    let mut contacts = Vec::new();
    for name in ["Ang Realty", "Bautista Law", "Cruz Surveyors"] {
        contacts.push(fixtures::contact(a, name, None, jose.id).await?);
    }
    let project = fixtures::project(a, "Unit 3B", Some("P-3B"), None, jose.id).await?;
    let (documents, before) = (count(a).await?, whole(lease).await?);

    for contact in &contacts {
        link(&app, &office, jose, lease, ("contact", *contact, contract))
            .await
            .assert_redirect_to(format!("/documents/{lease}"));
    }
    link(&app, &office, jose, lease, ("project", project, about))
        .await
        .assert_redirect_to(format!("/documents/{lease}"));

    // By type and then by name.
    assert_eq!(
        shown(&app, &office, jose, lease).await,
        json!([
            ["About", "project", "Unit 3B", false],
            ["Contract of", "contact", "Ang Realty", false],
            ["Contract of", "contact", "Bautista Law", false],
            ["Contract of", "contact", "Cruz Surveyors", false],
        ])
    );
    // No copy, and the Document itself is as it was.
    assert_eq!(count(a).await?, documents);
    assert_eq!(whole(lease).await?, before);

    // Each is an entry on the Document alone, by key and never by name.
    let entries = logged(a, "document.linked").await?;
    assert_eq!(entries.len(), 4);
    assert!(
        entries
            .iter()
            .all(|(subject, actor, _)| (*subject, *actor) == (lease, jose.id))
    );
    assert_eq!(
        entries[3].2,
        json!({ "link_type": "About", "to": "project", "other_id": project })
    );
    let said = told(&app, &office, jose, lease).await;
    assert_eq!(said[0], "added the Link “About” to Unit 3B");
    assert_eq!(said[1], "added the Link “Contract of” to Cruz Surveyors");

    // The same said again, and the same Contact with another type.
    link(
        &app,
        &office,
        jose,
        lease,
        ("contact", contacts[0], contract),
    )
    .await
    .assert_invalid_messages(&[("id", ALREADY)]);
    link(&app, &office, jose, lease, ("contact", contacts[0], about))
        .await
        .assert_redirect();
    assert_eq!(kept(a).await?.len(), 5);
    Ok(())
}

/// Vera views Contracts, Pia contributes, and Payroll is closed to both.
#[laravel::test]
async fn whoever_opens_it_sees_its_links_and_a_contributor_changes_them(
    app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let (jose, pia, vera) = (&office.jose, &office.pia, &office.vera);
    let (lease, ..) = lease(&office);
    let about = type_named(a, "About").await?;
    let contact = fixtures::contact(a, "Ang Realty", None, jose.id).await?;
    let salaries = filed(a, office.payroll, "Salaries", jose.id).await?;
    fixtures::grant_person(a, office.contracts, vera.id, "view").await?;

    link(&app, &office, pia, lease, ("contact", contact, about))
        .await
        .assert_redirect();
    let page = get(&app, &office, vera, &format!("/documents/{lease}")).await;
    assert_eq!(prop(&page, "links")[0]["name"], json!("Ang Realty"));
    // Only someone who can add one is given the types.
    page.assert_inertia().missing("link_types");
    let page = get(&app, &office, pia, &format!("/documents/{lease}")).await;
    assert_eq!(prop(&page, "link_types").as_array().map(Vec::len), Some(7));

    let (made, ..) = kept(a).await?[0];
    let project = fixtures::project(a, "Unit 3B", None, None, jose.id).await?;
    let before = refused("folder:contribute").await?.len();
    link(&app, &office, vera, lease, ("project", project, about))
        .await
        .assert_forbidden();
    unlink(&app, &office, vera, lease, made)
        .await
        .assert_forbidden();
    assert_eq!(refused("folder:contribute").await?.len(), before + 2);

    // A Document they cannot open answers as one that does not exist.
    link(&app, &office, jose, salaries, ("contact", contact, about))
        .await
        .assert_redirect();
    let hidden = kept(a).await?[1].0;
    for document in [salaries, str::ulid()] {
        link(&app, &office, pia, document, ("project", project, about))
            .await
            .assert_not_found();
        unlink(&app, &office, pia, document, hidden)
            .await
            .assert_not_found();
    }
    // Nor can its Link be removed by way of one they can open.
    unlink(&app, &office, pia, lease, hidden)
        .await
        .assert_not_found();
    assert_eq!(kept(a).await?.len(), 2);

    // Nothing on the Contact says how many Documents have it, nor which.
    let page = get(&app, &office, pia, &format!("/contacts/{contact}")).await;
    page.assert_ok();
    page.assert_dont_see("Salaries");
    page.assert_dont_see(&salaries.to_string());
    page.assert_dont_see("document.linked");

    unlink(&app, &office, pia, lease, made)
        .await
        .assert_redirect_to(format!("/documents/{lease}"));
    assert_eq!(shown(&app, &office, pia, lease).await, json!([]));
    assert_eq!(kept(a).await?.len(), 1);
    assert_eq!(
        told(&app, &office, pia, lease).await[0],
        "removed the Link “About” to Ang Realty"
    );
    let entries = logged(a, "document.unlinked").await?;
    assert_eq!(
        entries,
        [(
            lease,
            pia.id,
            json!({ "link_type": "About", "to": "contact", "other_id": contact })
        )]
    );
    // One to a Project goes the same way.
    link(&app, &office, jose, lease, ("project", project, about))
        .await
        .assert_redirect();
    let of_lease = kept(a).await?.into_iter().find(|one| one.0 != hidden);
    let of_lease = of_lease.expect("the new Link").0;
    unlink(&app, &office, jose, lease, of_lease)
        .await
        .assert_redirect_to(format!("/documents/{lease}"));
    assert_eq!(kept(a).await?.len(), 1);
    let entries = logged(a, "document.unlinked").await?;
    assert!(
        entries.contains(&(
            lease,
            jose.id,
            json!({ "link_type": "About", "to": "project", "other_id": project })
        )),
        "{entries:?}"
    );
    Ok(())
}

/// D-069: the Documents stay, and each Link says what became of its end.
#[laravel::test]
async fn deleting_a_contact_or_project_leaves_the_document_and_marks_the_link(
    app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let (maria, jose) = (&office.pair.both, &office.jose);
    let (lease, ..) = lease(&office);
    let about = type_named(a, "About").await?;
    let contact = fixtures::contact(a, "Ang Realty", None, jose.id).await?;
    let project = fixtures::project(a, "Unit 3B", None, None, jose.id).await?;
    for (to, id) in [("contact", contact), ("project", project)] {
        link(&app, &office, jose, lease, (to, id, about))
            .await
            .assert_redirect();
    }
    let before = whole(lease).await?;
    let sides = [("contacts", contact), ("projects", project)];

    for (list, id) in sides {
        app.delete(format!("/{list}/{id}"))
            .acting_as(maria)
            .with_session(in_a(&office))
            .await
            .assert_redirect();
    }
    assert_eq!(
        shown(&app, &office, jose, lease).await,
        json!([
            ["About", "contact", "Ang Realty", true],
            ["About", "project", "Unit 3B", true],
        ])
    );
    assert_eq!(whole(lease).await?, before);
    assert_eq!(kept(a).await?.len(), 2);

    // A deleted one is not chosen again.
    let contract = type_named(a, "Contract of").await?;
    for (to, id) in [("contact", contact), ("project", project)] {
        link(&app, &office, jose, lease, (to, id, contract))
            .await
            .assert_invalid_messages(&[("id", CHOOSE)]);
    }
    // Restored, its Link reads as before.
    send(
        &app,
        &office,
        maria,
        &format!("/projects/{project}/restore"),
        &json!({}),
    )
    .await
    .assert_redirect();
    assert_eq!(
        shown(&app, &office, jose, lease).await,
        json!([
            ["About", "contact", "Ang Realty", true],
            ["About", "project", "Unit 3B", false],
        ])
    );
    // The Link of a deleted one can be removed.
    let (made, ..) = kept(a).await?[0];
    unlink(&app, &office, jose, lease, made)
        .await
        .assert_redirect();
    assert_eq!(kept(a).await?.len(), 1);
    Ok(())
}

/// The one in Trash keeps its Links; deleted for good, they go with it and
/// nobody else's do.
#[laravel::test]
async fn a_permanent_delete_takes_the_links_of_that_document_alone(
    app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let (maria, jose) = (&office.pair.both, &office.jose);
    let (lease, ..) = lease(&office);
    let annex = filed(a, office.contracts, "Annex A", jose.id).await?;
    let about = type_named(a, "About").await?;
    let contact = fixtures::contact(a, "Ang Realty", None, jose.id).await?;
    for document in [lease, annex] {
        link(&app, &office, jose, document, ("contact", contact, about))
            .await
            .assert_redirect();
    }
    trash_document(a, annex, maria.id).await?;
    assert_eq!(kept(a).await?.len(), 2);
    app::trash::delete_document(
        &reentered(),
        a,
        maria.id,
        abilities::of(a, maria.id).await?,
        annex,
        app::trash::Category::CleanUp,
        "Filed twice",
    )
    .await?;
    let left: Vec<Ulid> = kept(a).await?.into_iter().map(|one| one.1).collect();
    assert_eq!(left, [lease]);
    Ok(())
}

#[laravel::test]
async fn only_what_is_on_offer_can_be_chosen(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, b) = (office.pair.a.company, office.pair.b.company);
    let jose = &office.jose;
    let maria = &office.pair.both;
    let (lease, ..) = lease(&office);
    let about = type_named(a, "About").await?;
    let contact = fixtures::contact(a, "Ang Realty", None, jose.id).await?;
    let theirs = fixtures::contact(b, "Ang Realty", None, maria.id).await?;
    let their_project = fixtures::project(b, "Unit 3B", None, None, maria.id).await?;
    let their_type = type_named(b, "About").await?;
    for (name, contacts, projects) in [("Witness", true, false), ("Phase of", false, true)] {
        send(
            &app,
            &office,
            maria,
            "/link-types",
            &json!({ "name": name, "for_contacts": contacts, "for_projects": projects }),
        )
        .await
        .assert_redirect();
    }
    let (witness, phase) = (
        type_named(a, "Witness").await?,
        type_named(a, "Phase of").await?,
    );
    let project = fixtures::project(a, "Unit 3B", None, None, jose.id).await?;

    for (sent, field, message) in [
        // Another company's, none there is, and one of the other kind.
        (("contact", theirs, about), "id", CHOOSE),
        (("project", their_project, about), "id", CHOOSE),
        (("contact", str::ulid(), about), "id", CHOOSE),
        (("project", contact, about), "id", CHOOSE),
        (("contact", contact, their_type), "link_type", CHOOSE_TYPE),
        (("contact", contact, str::ulid()), "link_type", CHOOSE_TYPE),
        // A type that is for the other kind.
        (("contact", contact, phase), "link_type", CHOOSE_TYPE),
        (("project", project, witness), "link_type", CHOOSE_TYPE),
    ] {
        link(&app, &office, jose, lease, sent)
            .await
            .assert_invalid_messages(&[(field, message)]);
    }
    // What was typed and is no Contact is refused, not lost.
    let typed = json!({ "to": "contact", "id": "Ang Real", "link_type": about });
    send(
        &app,
        &office,
        jose,
        &format!("/documents/{lease}/links"),
        &typed,
    )
    .await
    .assert_invalid_messages(&[("id", CHOOSE)]);
    assert_eq!(kept(a).await?, []);
    link(&app, &office, jose, lease, ("contact", contact, witness))
        .await
        .assert_redirect();
    link(&app, &office, jose, lease, ("project", project, phase))
        .await
        .assert_redirect();

    // A retired type is not offered; its Links keep it.
    send(
        &app,
        &office,
        maria,
        &format!("/link-types/{witness}/retired"),
        &json!({ "retired": "yes" }),
    )
    .await
    .assert_redirect();
    let other = fixtures::contact(a, "Bautista Law", None, jose.id).await?;
    link(&app, &office, jose, lease, ("contact", other, witness))
        .await
        .assert_invalid_messages(&[("link_type", CHOOSE_TYPE)]);
    assert_eq!(
        shown(&app, &office, jose, lease).await,
        json!([
            ["Phase of", "project", "Unit 3B", false],
            ["Witness", "contact", "Ang Realty", false],
        ])
    );
    Ok(())
}

#[laravel::test]
async fn a_document_has_fifty_links_and_no_more(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let jose = &office.jose;
    let (lease, ..) = lease(&office);
    let about = type_named(a, "About").await?;
    let mut contacts = Vec::new();
    for n in 0..51 {
        contacts.push(fixtures::contact(a, &format!("Supplier {n}"), None, jose.id).await?);
    }
    for contact in &contacts[..49] {
        let id = str::ulid();
        db::query!(
            "INSERT INTO document_links (company_id, id, document_id, type_id, contact_id, created_by)
             VALUES ({a}, {id}, {lease}, {about}, {contact}, {jose.id})"
        )
        .insert()
        .await?;
    }
    link(&app, &office, jose, lease, ("contact", contacts[49], about))
        .await
        .assert_redirect();
    link(&app, &office, jose, lease, ("contact", contacts[50], about))
        .await
        .assert_invalid_messages(&[("id", TOO_MANY)]);
    assert_eq!(kept(a).await?.len(), 50);
    Ok(())
}

/// An Inbox item of Jose's, ready to file in Contracts as a contract.
async fn ready(office: &Office, title: &str) -> laravel::Result<(Ulid, Value)> {
    let a = office.pair.a.company;
    let jose = office.jose.id;
    let document = fixtures::document(a, title, jose).await?;
    fixtures::version(a, document, jose).await?;
    fixtures::upload(a, jose, "lease.pdf", "clean", Some(document)).await?;
    let form = json!({
        "document_type": fixtures::preset_type(a, "contract").await?,
        "file_as": "official",
        "title": title,
        "folder": office.contracts,
    });
    Ok((document, form))
}

#[laravel::test]
async fn links_are_chosen_while_filing_and_all_or_nothing(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let jose = &office.jose;
    let about = type_named(a, "About").await?;
    let contract = type_named(a, "Contract of").await?;
    let contact = fixtures::contact(a, "Ang Realty", None, jose.id).await?;
    let project = fixtures::project(a, "Unit 3B", None, None, jose.id).await?;
    let inbox = get(&app, &office, jose, "/inbox").await;
    assert_eq!(prop(&inbox, "link_types").as_array().map(Vec::len), Some(7));

    let (document, mut form) = ready(&office, "Lease of 3B").await?;
    let uri = format!("/inbox/{document}/file");
    let good = json!({ "to": "contact", "id": contact, "link_type": contract });
    form["links"] = json!([
        good,
        { "to": "project", "id": "Unit 3", "link_type": about },
        { "to": "project", "id": project, "link_type": "" },
    ]);
    send(&app, &office, jose, &uri, &form)
        .await
        .assert_invalid_messages(&[("links.1.id", CHOOSE), ("links.2.link_type", CHOOSE_TYPE)]);
    // The one that fits did not stay, and neither did the filing.
    assert_eq!(kept(a).await?, []);
    app.assert_database_has("documents", json!({ "id": document, "status": "inbox" }))
        .await;
    assert_eq!(logged(a, "document.linked").await?, []);

    form["links"] = json!(vec![good.clone(); 11]);
    send(&app, &office, jose, &uri, &form)
        .await
        .assert_invalid(&["links"]);

    form["links"] = json!([good.clone(), good.clone()]);
    send(&app, &office, jose, &uri, &form)
        .await
        .assert_invalid_messages(&[("links.1.id", ALREADY)]);
    assert_eq!(kept(a).await?, []);

    form["links"] = json!([good, { "to": "project", "id": project, "link_type": about }]);
    send(&app, &office, jose, &uri, &form)
        .await
        .assert_redirect();
    assert_eq!(
        shown(&app, &office, jose, document).await,
        json!([
            ["About", "project", "Unit 3B", false],
            ["Contract of", "contact", "Ang Realty", false],
        ])
    );
    let entries = logged(a, "document.linked").await?;
    assert_eq!(entries.len(), 2);
    assert!(entries.iter().all(|(subject, ..)| *subject == document));

    // None at all is a filing too.
    let (plain, form) = ready(&office, "Lease of 3C").await?;
    send(&app, &office, jose, &format!("/inbox/{plain}/file"), &form)
        .await
        .assert_redirect();
    assert_eq!(shown(&app, &office, jose, plain).await, json!([]));
    Ok(())
}

/// The types page's rows: name, for Contacts, for Projects, retired.
async fn listed(app: &Application, office: &Office) -> Vec<Value> {
    let page = get(app, office, &office.pair.both, "/link-types").await;
    prop(&page, "link_types")
        .as_array()
        .expect("a list")
        .iter()
        .map(|one| {
            json!([
                one["name"],
                one["for_contacts"],
                one["for_projects"],
                one["retired"]
            ])
        })
        .collect()
}

#[laravel::test]
async fn admins_keep_the_list_of_types(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let (maria, jose) = (&office.pair.both, &office.jose);
    let presets = [
        "About",
        "Bill or invoice for",
        "Contract of",
        "Letter to or from",
        "Permit or licence of",
        "Receipt for",
        "Report on",
    ];
    assert_eq!(
        listed(&app, &office).await,
        presets.map(|name| json!([name, true, true, false]))
    );

    let new = async |name: &str, contacts: bool, projects: bool| {
        let body = json!({ "name": name, "for_contacts": contacts, "for_projects": projects });
        send(&app, &office, maria, "/link-types", &body).await
    };
    new("  Guarantee   of ", true, false)
        .await
        .assert_redirect_to("/link-types");
    new("guarantee OF", true, true)
        .await
        .assert_invalid_messages(&[("name", NAME_TAKEN)]);
    new("Annex of", false, false)
        .await
        .assert_invalid_messages(&[("used_for", FOR_WHAT)]);
    new(" ", true, true).await.assert_invalid(&["name"]);
    new(&"x".repeat(61), true, true)
        .await
        .assert_invalid(&["name"]);
    let guarantee = type_named(a, "Guarantee of").await?;

    let change = async |uri: &str, body: Value| {
        send(
            &app,
            &office,
            maria,
            &format!("/link-types/{guarantee}{uri}"),
            &body,
        )
        .await
    };
    change("", json!({ "name": "ABOUT" }))
        .await
        .assert_invalid_messages(&[("name", NAME_TAKEN)]);
    // Its own name in other capitals is no clash, and the same name nothing.
    change("", json!({ "name": "Guarantee Of" }))
        .await
        .assert_redirect_to("/link-types");
    change("", json!({ "name": "Guarantee Of" }))
        .await
        .assert_redirect();
    for retired in ["yes", "yes"] {
        change("/retired", json!({ "retired": retired }))
            .await
            .assert_redirect();
    }
    assert_eq!(
        listed(&app, &office).await[7],
        json!(["Guarantee Of", true, false, true])
    );
    // A retired one keeps its name.
    new("Guarantee of", true, true)
        .await
        .assert_invalid_messages(&[("name", NAME_TAKEN)]);
    change("/retired", json!({ "retired": "no" }))
        .await
        .assert_redirect();
    assert!(
        listed(&app, &office)
            .await
            .contains(&json!(["Guarantee Of", true, false, false]))
    );

    let mut entries = Vec::new();
    for action in ["added", "renamed", "retired", "restored"] {
        for (subject, actor, payload) in logged(a, &format!("link_type.{action}")).await? {
            assert_eq!((subject, actor), (guarantee, maria.id));
            entries.push(json!([action, payload]));
        }
    }
    assert_eq!(
        entries,
        [
            json!(["added", { "name": "Guarantee of" }]),
            json!(["renamed", { "old": "Guarantee of", "new": "Guarantee Of" }]),
            json!(["retired", { "name": "Guarantee Of" }]),
            json!(["restored", { "name": "Guarantee Of" }]),
        ]
    );

    // Nobody else sees or changes them.
    get(&app, &office, jose, "/link-types")
        .await
        .assert_forbidden();
    for uri in ["/link-types".to_owned(), format!("/link-types/{guarantee}")] {
        send(&app, &office, jose, &uri, &json!({ "name": "Mine" }))
            .await
            .assert_forbidden();
    }
    // Company B has its own seven, whatever A does.
    let theirs: Option<i64> = db::query!(
        "SELECT count(*) FROM link_types WHERE company_id = {office.pair.b.company} AND retired_at IS NULL"
    )
    .scalar()
    .await?;
    assert_eq!(theirs, Some(7));
    Ok(())
}

#[laravel::test]
async fn a_company_has_fifty_types_and_no_more(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    db::query!(
        "INSERT INTO link_types (company_id, id, name)
         SELECT {a}, new_ulid(), 'Kind ' || n FROM generate_series(1, 42) n"
    )
    .insert()
    .await?;
    let new = async |name: &str| {
        let body = json!({ "name": name, "for_contacts": true, "for_projects": true });
        send(&app, &office, &office.pair.both, "/link-types", &body).await
    };
    new("The fiftieth").await.assert_redirect();
    new("One more")
        .await
        .assert_invalid_messages(&[("name", TOO_MANY_TYPES)]);
    assert_eq!(listed(&app, &office).await.len(), 50);
    Ok(())
}

#[laravel::test]
async fn projects_are_found_by_name_or_code(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, b) = (office.pair.a.company, office.pair.b.company);
    let vera = &office.vera;
    for (name, code) in [
        ("Mall fit-out", Some("Q-77")),
        ("Fit-out of 3B", None),
        ("Archive", Some("FIT-1")),
    ] {
        fixtures::project(a, name, code, None, vera.id).await?;
    }
    fixtures::project(b, "Fit-out elsewhere", None, None, office.pair.both.id).await?;
    let gone = fixtures::project(a, "Fit-out dropped", None, None, vera.id).await?;
    db::query!("UPDATE projects SET deleted_at = now(), deleted_by = {vera.id} WHERE id = {gone}")
        .update()
        .await?;

    let find = async |text: &str| {
        let answer = get(&app, &office, vera, &format!("/projects/find?q={text}")).await;
        answer.assert_ok();
        let found: Value = serde_json::from_str(&answer.text()).expect("JSON");
        found
            .as_array()
            .expect("a list")
            .iter()
            .map(|one| one["name"].as_str().unwrap_or_default().to_owned())
            .collect::<Vec<_>>()
    };
    // Those that start with it first, then by name.
    assert_eq!(
        find("fit").await,
        ["Archive", "Fit-out of 3B", "Mall fit-out"]
    );
    assert_eq!(find("q-7").await, ["Mall fit-out"]);
    for n in 0..12 {
        fixtures::project(a, &format!("Block {n:02}"), None, None, vera.id).await?;
    }
    assert_eq!(find("block").await.len(), 10);
    Ok(())
}

/// Run one statement as the app's role in `company`.
async fn as_app(company: Ulid, sql: &str) -> laravel::Result<()> {
    let sql: &'static str = sql.to_owned().leak();
    tenancy::within(company, async |tx| {
        tx.query(sql).unprepared().await.map(|_| ())
    })
    .await
}

/// The database keeps the shape of a Link whatever the code does.
#[laravel::test]
async fn the_database_refuses_a_link_that_is_none(_app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, b) = (office.pair.a.company, office.pair.b.company);
    let jose = office.jose.id;
    let (lease, ..) = lease(&office);
    let about = type_named(a, "About").await?;
    let contact = fixtures::contact(a, "Ang Realty", None, jose).await?;
    let project = fixtures::project(a, "Unit 3B", None, None, jose).await?;
    let theirs = fixtures::contact(b, "Ang Realty", None, jose).await?;
    let insert = |company: Ulid, contact: Option<Ulid>, project: Option<Ulid>| {
        let id = str::ulid();
        let quoted = |id: Option<Ulid>| id.map_or("NULL".to_owned(), |id| format!("'{id}'"));
        format!(
            "INSERT INTO document_links (company_id, id, document_id, type_id, contact_id, project_id, created_by)
             VALUES ('{company}', '{id}', '{lease}', '{about}', {}, {}, {jose})",
            quoted(contact),
            quoted(project)
        )
    };
    let good = insert(a, Some(contact), None);
    as_app(a, &good).await?;
    for (sql, reason) in [
        (insert(a, None, None), "document_links_join_one"),
        (
            insert(a, Some(contact), Some(project)),
            "document_links_join_one",
        ),
        (
            insert(a, Some(contact), None),
            "document_links_one_to_a_contact",
        ),
        (insert(a, Some(theirs), None), "document_links_contact"),
        // As company A, writing a row of company B's.
        (insert(b, Some(theirs), None), "row-level security"),
        (
            format!("UPDATE document_links SET contact_id = '{contact}'"),
            "permission denied",
        ),
        (
            format!("UPDATE link_types SET for_contacts = false WHERE id = '{about}'"),
            "permission denied",
        ),
        (
            format!("DELETE FROM link_types WHERE id = '{about}'"),
            "permission denied",
        ),
    ] {
        let error = as_app(a, &sql).await.expect_err(&sql);
        assert!(format!("{error:#}").contains(reason), "{reason}: {error:#}");
    }
    // Company B neither sees nor removes it.
    as_app(b, "DELETE FROM document_links").await?;
    assert_eq!(kept(a).await?.len(), 1);
    Ok(())
}

/// Whoever changes the types takes the company's turn before looking at them,
/// so that two cannot take one name. The turn is taken by a change that comes
/// to nothing too; that others really wait is shown by
/// `scripts/large/at-once.cjs`: a test is one transaction.
#[laravel::test]
async fn changes_to_the_types_take_turns(_app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let turn_taken = async || -> laravel::Result<Option<bool>> {
        db::query!(
            "SELECT EXISTS (
                 SELECT FROM pg_locks
                 WHERE locktype = 'advisory' AND pid = pg_backend_pid() AND objsubid = 1
                   AND (classid::bigint << 32) + objid::bigint
                       = hashtextextended('the Link types of ' || {a}::text, 0))"
        )
        .scalar()
        .await
    };
    assert_eq!(turn_taken().await?, Some(false));
    let same = links::rename_type(
        a,
        office.jose.id,
        type_named(a, "About").await?,
        Some("About"),
    );
    same.await?;
    assert_eq!(turn_taken().await?, Some(true));
    Ok(())
}
