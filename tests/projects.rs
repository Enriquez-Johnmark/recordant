//! W6.2 (D-164): Projects. Who sees and changes them, their code, Contact,
//! status and days, the word a company has for them, and what the log keeps.

mod support;

use app::models::User;
use app::projects::{NO_CONTACT, NOT_YOURS, STALE};
use app::testing::fixtures;
use laravel::db;
use laravel::str::Ulid;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::folders::{Office, in_a, logged, office};
use support::security::rows;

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
        .header("Accept", "application/json")
        .json(body)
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
    let page = get(app, office, user, &format!("/projects?{query}")).await;
    names(&prop(&page, "panel")["projects"])
}

fn names(list: &Value) -> Vec<String> {
    list.as_array()
        .expect("a list")
        .iter()
        .filter_map(|item| item["name"].as_str().map(ToOwned::to_owned))
        .collect()
}

/// The Project of company A named `name`.
async fn named(office: &Office, name: &str) -> laravel::Result<Ulid> {
    let a = office.pair.a.company;
    let id: Option<Ulid> =
        db::query!("SELECT id FROM projects WHERE company_id = {a} AND name = {name}")
            .scalar()
            .await?;
    Ok(id.expect("the Project"))
}

async fn delete(app: &Application, office: &Office, user: &User, uri: &str) -> TestResponse {
    app.delete(uri)
        .acting_as(user)
        .with_session(in_a(office))
        .await
}

fn audit(office: &Office) -> Value {
    json!({
        "name": "  Annual   audit ",
        "code": " 2026-014 ",
        "contact": office.pair.a.contacts[0],
        "status": "on_hold",
        "starts_on": "2026-01-05",
        "ends_on": "2026-04-30",
    })
}

#[laravel::test]
async fn a_project_is_added_tidy_and_logged(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, jose) = (office.pair.a.company, &office.jose);
    send(&app, &office, jose, "/projects", &audit(&office))
        .await
        .assert_redirect();
    let id = named(&office, "Annual audit").await?;
    let page = get(&app, &office, jose, &format!("/projects/{id}")).await;
    let project = prop(&page, "project");
    for (field, value) in [
        ("code", json!("2026-014")),
        ("contact_id", json!(office.pair.a.contacts[0])),
        ("contact", json!("Santos Hardware")),
        ("contact_deleted", json!(false)),
        ("status", json!("on_hold")),
        ("starts_on", json!("2026-01-05")),
        ("ends_on", json!("2026-04-30")),
        ("revision", json!(1)),
        (
            "added_by",
            json!({ "kind": "member", "name": "Jose Reyes" }),
        ),
    ] {
        assert_eq!(project[field], value, "{field}");
    }
    let entries = logged(a, "project.added").await?;
    let [(subject, actor, payload)] = entries.as_slice() else {
        panic!("not one entry: {entries:?}");
    };
    assert_eq!((*subject, *actor), (id, jose.id));
    assert_eq!(payload["contact"], json!("Santos Hardware"));
    assert_eq!(
        prop(&page, "activity")["entries"][0]["did"],
        json!("added it")
    );

    // A name is enough; then it is active.
    send(
        &app,
        &office,
        jose,
        "/projects",
        &json!({ "name": "Inventory" }),
    )
    .await
    .assert_redirect();
    let id = named(&office, "Inventory").await?;
    let page = get(&app, &office, jose, &format!("/projects/{id}")).await;
    let project = prop(&page, "project");
    assert_eq!(project["status"], json!("active"));
    for field in ["code", "contact_id", "contact", "starts_on", "ends_on"] {
        assert_eq!(project[field], Value::Null, "{field}");
    }
    Ok(())
}

#[laravel::test]
async fn what_does_not_fit_is_said_field_by_field(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let jose = &office.jose;
    let refused = send(
        &app,
        &office,
        jose,
        "/projects",
        &json!({
            "name": " ", "code": "x".repeat(41), "contact": "Santos", "status": "won",
            "starts_on": "5 January", "ends_on": "0206-01-01",
        }),
    )
    .await;
    assert_eq!(
        errors(&refused),
        json!({
            "name": "Enter the name.",
            "code": "Use 40 characters or fewer.",
            "contact": NO_CONTACT,
            "status": "Choose Active, On hold or Closed.",
            "starts_on": "Enter the start date as YYYY-MM-DD, from 1900 to 2100.",
            "ends_on": "Enter the end date as YYYY-MM-DD, from 1900 to 2100.",
        })
    );
    // One that ends the day it starts is fine; the day before is not.
    let days = |end: &str| json!({ "name": "Count", "starts_on": "2026-03-02", "ends_on": end });
    let refused = send(&app, &office, jose, "/projects", &days("2026-03-01")).await;
    assert_eq!(
        errors(&refused),
        json!({ "ends_on": "The end date is before the start date." })
    );
    send(&app, &office, jose, "/projects", &days("2026-03-02"))
        .await
        .assert_redirect();
    Ok(())
}

/// Another company's Contact and a deleted one read the same as one that
/// does not exist.
#[laravel::test]
async fn only_a_contact_of_the_company_can_be_chosen(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    for contact in [
        office.pair.b.contacts[0],
        office.pair.a.contacts[1],
        laravel::str::ulid(),
    ] {
        let sent = json!({ "name": "Audit", "contact": contact });
        let refused = send(&app, &office, &office.jose, "/projects", &sent).await;
        assert_eq!(
            errors(&refused),
            json!({ "contact": NO_CONTACT }),
            "{contact}"
        );
    }
    Ok(())
}

#[laravel::test]
async fn no_two_projects_share_a_code(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let jose = &office.jose;
    fixtures::project(
        office.pair.b.company,
        "Theirs",
        Some("B-1"),
        None,
        office.pair.both.id,
    )
    .await?;
    let with = |name: &str, code: &str| json!({ "name": name, "code": code, "anyway": true });
    let taken = json!({ "code": "“Office renovation” already has this code." });
    let refused = send(&app, &office, jose, "/projects", &with("New", "2026-001")).await;
    assert_eq!(errors(&refused), taken);
    // Another company's code is free here.
    send(&app, &office, jose, "/projects", &with("New", "b-1"))
        .await
        .assert_redirect();
    let new = named(&office, "New").await?;
    let uri = format!("/projects/{new}");
    let change = |code: &str, revision: i32| json!({ "name": "New", "code": code, "status": "active", "revision": revision });
    let refused = send(&app, &office, jose, &uri, &change("B-2", 1)).await;
    refused.assert_redirect();
    send(&app, &office, jose, "/projects", &with("Other", "Case b-2"))
        .await
        .assert_redirect();
    let refused = send(&app, &office, jose, &uri, &change("CASE B-2", 2)).await;
    assert_eq!(
        errors(&refused),
        json!({ "code": "“Other” already has this code." })
    );
    // Its own code in other capitals is no clash.
    send(&app, &office, jose, &uri, &change("b-2", 2))
        .await
        .assert_redirect();
    Ok(())
}

#[laravel::test]
async fn one_already_there_is_a_warning_and_can_be_saved_anyway(
    app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let jose = &office.jose;
    let santos = office.pair.a.contacts[0];
    let mut same = json!({ "name": "office RENOVATION", "contact": santos });
    let refused = send(&app, &office, jose, "/projects", &same).await;
    assert_eq!(
        errors(&refused),
        json!({ "already_there": "“Office renovation” is already there for Santos Hardware." })
    );
    // The same name for nobody is another one, and then it is there too.
    let nobody = json!({ "name": "office RENOVATION" });
    send(&app, &office, jose, "/projects", &nobody)
        .await
        .assert_redirect();
    let refused = send(&app, &office, jose, "/projects", &nobody).await;
    assert_eq!(
        errors(&refused),
        json!({ "already_there": "“office RENOVATION” is already there." })
    );
    // Moving it to the Contact warns; saving something else does not.
    let other = named(&office, "office RENOVATION").await?;
    let uri = format!("/projects/{other}");
    let mut change = json!({ "name": "office RENOVATION", "status": "active", "contact": santos, "revision": 1 });
    let refused = send(&app, &office, jose, &uri, &change).await;
    assert!(errors(&refused)["already_there"].is_string());
    change["anyway"] = json!(true);
    send(&app, &office, jose, &uri, &change)
        .await
        .assert_redirect();
    let on_hold = json!({ "name": "office RENOVATION", "status": "on_hold", "contact": santos, "revision": 2 });
    send(&app, &office, jose, &uri, &on_hold)
        .await
        .assert_redirect();
    same["anyway"] = json!(true);
    send(&app, &office, jose, "/projects", &same)
        .await
        .assert_redirect();
    Ok(())
}

#[laravel::test]
async fn a_change_logs_only_what_changed(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, jose) = (office.pair.a.company, &office.jose);
    let id = office.pair.a.projects[0];
    let uri = format!("/projects/{id}");
    let mut form = json!({
        "revision": 1, "name": "Office renovation", "code": "2026-001",
        "contact": office.pair.a.contacts[0], "status": "active",
    });
    // The same again writes nothing.
    send(&app, &office, jose, &uri, &form)
        .await
        .assert_redirect();
    assert!(logged(a, "project.changed").await?.is_empty());

    form["contact"] = Value::Null;
    form["status"] = json!("closed");
    form["ends_on"] = json!("2026-12-22");
    send(&app, &office, jose, &uri, &form)
        .await
        .assert_redirect();
    let entries = logged(a, "project.changed").await?;
    let [(subject, _, payload)] = entries.as_slice() else {
        panic!("not one entry: {entries:?}");
    };
    assert_eq!(*subject, id);
    assert_eq!(
        payload["old"],
        json!({ "contact": "Santos Hardware", "contact_id": office.pair.a.contacts[0], "ends_on": null, "status": "active" })
    );
    assert_eq!(
        payload["new"],
        json!({ "contact": null, "contact_id": null, "ends_on": "2026-12-22", "status": "closed" })
    );
    let page = get(&app, &office, jose, &uri).await;
    assert_eq!(
        prop(&page, "activity")["entries"][0]["changes"],
        json!([
            { "label": "Contact", "from": "Santos Hardware", "to": null },
            { "label": "Status", "from": "Active", "to": "Closed" },
            { "label": "End date", "from": null, "to": "Dec 22, 2026" },
        ])
    );
    // A page from before that save is refused, and closed can be reopened.
    form["status"] = json!("active");
    let refused = send(&app, &office, jose, &uri, &form).await;
    assert_eq!(errors(&refused), json!({ "revision": STALE }));
    form["revision"] = json!(2);
    send(&app, &office, jose, &uri, &form)
        .await
        .assert_redirect();
    // The status is not forgotten by a form that leaves it out.
    let blank = json!({ "revision": 3, "name": "Office renovation" });
    let refused = send(&app, &office, jose, &uri, &blank).await;
    assert_eq!(
        errors(&refused),
        json!({ "status": "Choose Active, On hold or Closed." })
    );
    Ok(())
}

/// Everyone sees them; those who can file somewhere change them (D-164).
#[laravel::test]
async fn only_those_who_can_file_change_projects(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (vera, a) = (&office.vera, office.pair.a.company);
    let id = office.pair.a.projects[0];
    let uri = format!("/projects/{id}");
    assert_eq!(found(&app, &office, vera, "").await, ["Office renovation"]);
    let page = get(&app, &office, vera, &uri).await;
    assert_eq!(prop(&page, "can_change"), json!(false));
    assert_eq!(prop(&page, "activity"), Value::Null);
    let change = json!({ "revision": 1, "name": "Taken over", "status": "active" });
    for uri in ["/projects", &uri] {
        let refused = send(&app, &office, vera, uri, &change).await;
        assert_eq!(refused.status().as_u16(), 403, "{uri}");
        assert!(refused.text().contains(NOT_YOURS), "{}", refused.text());
    }
    let refusals = rows().await?;
    assert_eq!(refusals.len(), 2, "each refusal is in the Security log");
    // Staff who can file are no admins.
    let word = json!({ "one": "Matter", "many": "Matters" });
    for refused in [
        delete(&app, &office, &office.jose, &uri).await,
        get(&app, &office, &office.jose, "/projects/deleted").await,
        send(
            &app,
            &office,
            &office.jose,
            &format!("/projects/{}/restore", office.pair.a.projects[1]),
            &json!({}),
        )
        .await,
        send(&app, &office, &office.jose, "/projects/word", &word).await,
    ] {
        assert_eq!(refused.status().as_u16(), 403);
    }
    let written: Option<i64> = db::query!(
        "SELECT count(*) FROM activity_log WHERE company_id = {a} AND action LIKE 'project%'"
    )
    .scalar()
    .await?;
    assert_eq!(written, Some(0));
    assert_eq!(
        found(&app, &office, vera, "status=all").await,
        ["Office renovation"]
    );
    Ok(())
}

#[laravel::test]
async fn the_list_finds_filters_and_pages(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, both, jose) = (office.pair.a.company, office.pair.both.id, &office.jose);
    let santos = office.pair.a.contacts[0];
    for (name, code, contact, status) in [
        ("Bookkeeping", Some("BK_7"), Some(santos), "on_hold"),
        ("Archive move", None, None, "closed"),
        ("Tax case", Some("CTA 9%"), None, "active"),
    ] {
        let id = fixtures::project(a, name, code, contact, both).await?;
        db::query!("UPDATE projects SET status = {status} WHERE company_id = {a} AND id = {id}")
            .update()
            .await?;
    }
    for (query, expected) in [
        ("", vec!["Bookkeeping", "Office renovation", "Tax case"]),
        (
            "status=nonsense",
            vec!["Bookkeeping", "Office renovation", "Tax case"],
        ),
        ("status=active", vec!["Office renovation", "Tax case"]),
        ("status=on_hold", vec!["Bookkeeping"]),
        ("status=closed", vec!["Archive move"]),
        // The closed ones come last.
        (
            "status=all",
            vec![
                "Bookkeeping",
                "Office renovation",
                "Tax case",
                "Archive move",
            ],
        ),
        ("q=RENO", vec!["Office renovation"]),
        ("q=bk_", vec!["Bookkeeping"]),
        // % and _ are only characters.
        ("q=%25", vec!["Tax case"]),
        ("q=santos", vec!["Bookkeeping", "Office renovation"]),
        ("q=archive", vec![]),
        ("q=archive&status=all", vec!["Archive move"]),
    ] {
        assert_eq!(found(&app, &office, jose, query).await, expected, "{query}");
    }
    let of = async |contact: Ulid| {
        let page = get(&app, &office, jose, &format!("/projects?contact={contact}")).await;
        let panel = prop(&page, "panel");
        (names(&panel["projects"]), panel["contact"].clone())
    };
    assert_eq!(
        of(santos).await,
        (
            vec!["Bookkeeping".to_owned(), "Office renovation".to_owned()],
            json!("Santos Hardware")
        )
    );
    // Another company's Contact is as good as none.
    let (all, contact) = of(office.pair.b.contacts[0]).await;
    assert_eq!((all.len(), contact), (3, Value::Null));

    for number in 1..=49 {
        fixtures::project(a, &format!("Zone {number:02}"), None, None, both).await?;
    }
    let page = get(&app, &office, jose, "/projects?page=2").await;
    let panel = prop(&page, "panel");
    assert_eq!(names(&panel["projects"]), ["Zone 48", "Zone 49"]);
    assert_eq!((&panel["total"], &panel["page"]), (&json!(52), &json!(2)));
    let page = get(&app, &office, jose, "/projects?page=9").await;
    assert_eq!(prop(&page, "panel")["page"], json!(1));
    let page = get(&app, &office, jose, "/projects?q=nothing").await;
    let panel = prop(&page, "panel");
    assert_eq!((&panel["total"], &panel["any"]), (&json!(0), &json!(true)));
    Ok(())
}

/// The Contact's page lists its Projects, the closed ones last; one whose
/// Contact is deleted keeps it and says so.
#[laravel::test]
async fn a_project_and_its_contact_name_each_other(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, &office.pair.both);
    let santos = office.pair.a.contacts[0];
    for number in 1..=10 {
        fixtures::project(
            a,
            &format!("Visit {number:02}"),
            None,
            Some(santos),
            maria.id,
        )
        .await?;
    }
    let page = get(&app, &office, &office.vera, &format!("/contacts/{santos}")).await;
    let its = prop(&page, "projects");
    assert_eq!(its["total"], json!(11));
    let listed = names(&its["projects"]);
    assert_eq!(listed.len(), 10);
    assert_eq!(listed[0], "Office renovation");

    delete(&app, &office, maria, &format!("/contacts/{santos}"))
        .await
        .assert_redirect();
    let project = office.pair.a.projects[0];
    let uri = format!("/projects/{project}");
    let shown = prop(&get(&app, &office, maria, &uri).await, "project");
    assert_eq!(shown["contact"], json!("Santos Hardware"));
    assert_eq!(shown["contact_deleted"], json!(true));
    // It can be saved with that Contact, which no other can be given now.
    let mut form = json!({
        "revision": 1, "name": "Renovation", "code": "2026-001", "contact": santos, "status": "active",
    });
    send(&app, &office, maria, &uri, &form)
        .await
        .assert_redirect();
    form["contact"] = Value::Null;
    form["revision"] = json!(2);
    send(&app, &office, maria, &uri, &form)
        .await
        .assert_redirect();
    form["contact"] = json!(santos);
    form["revision"] = json!(3);
    let refused = send(&app, &office, maria, &uri, &form).await;
    assert_eq!(errors(&refused), json!({ "contact": NO_CONTACT }));
    Ok(())
}

#[laravel::test]
async fn a_contact_is_found_by_part_of_its_name(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, both) = (office.pair.a.company, office.pair.both.id);
    let tin = Some("99999999900000");
    fixtures::contact(a, "Hardware Santos", tin, both).await?;
    for number in 1..=10 {
        fixtures::contact(a, &format!("Zeta {number:02}"), None, both).await?;
    }
    let find = async |q: &str| -> Vec<Value> {
        let answer = get(
            &app,
            &office,
            &office.vera,
            &format!("/contacts/find?q={q}"),
        )
        .await;
        answer.assert_ok();
        serde_json::from_str(&answer.text()).expect("JSON")
    };
    let hardware = find("HARD").await;
    assert_eq!(
        names(&json!(hardware)),
        ["Hardware Santos", "Santos Hardware"]
    );
    // Nothing but what choosing needs.
    let fields: Vec<_> = hardware[0].as_object().expect("one").keys().collect();
    assert_eq!(fields, ["id", "name", "kind"]);
    assert_eq!(find("old").await, Vec::<Value>::new());
    assert_eq!(find("999999999").await, Vec::<Value>::new());
    assert_eq!(find("").await.len(), 10);
    Ok(())
}

#[laravel::test]
async fn an_admin_deletes_and_restores(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, &office.pair.both);
    let [renovation, audit] = [office.pair.a.projects[0], office.pair.a.projects[1]];
    let uri = format!("/projects/{renovation}");
    delete(&app, &office, maria, &uri).await.assert_redirect();
    assert!(found(&app, &office, maria, "status=all").await.is_empty());
    get(&app, &office, maria, &uri).await.assert_not_found();
    delete(&app, &office, maria, &uri).await.assert_not_found();
    let page = get(&app, &office, maria, "/projects/deleted").await;
    let deleted = prop(&page, "projects");
    assert_eq!(names(&deleted), ["Office renovation", "Old audit"]);
    assert_eq!(deleted[0]["by"], json!("Maria Santos"));
    assert_eq!(deleted[0]["contact"], json!("Santos Hardware"));

    let restore = async |project: Ulid, body: Value| {
        send(
            &app,
            &office,
            maria,
            &format!("/projects/{project}/restore"),
            &body,
        )
        .await
    };
    // Both had this code, and the first one back takes it.
    restore(audit, json!({ "code": "7" }))
        .await
        .assert_redirect();
    restore(audit, json!({})).await.assert_not_found();
    let taken = json!({ "code": "“Old audit” already has this code." });
    assert_eq!(errors(&restore(renovation, json!({})).await), taken);
    let long = json!({ "another_code": true, "code": "x".repeat(41) });
    assert_eq!(
        errors(&restore(renovation, long).await),
        json!({ "code": "Use 40 characters or fewer." })
    );
    restore(
        renovation,
        json!({ "another_code": true, "code": "2026-002" }),
    )
    .await
    .assert_redirect();
    let page = get(&app, &office, maria, &uri).await;
    assert_eq!(prop(&page, "project")["code"], json!("2026-002"));
    let newest = &prop(&page, "activity")["entries"][0];
    assert_eq!(newest["did"], json!("restored it"));
    assert_eq!(
        newest["changes"],
        json!([{ "label": "Code", "from": "2026-001", "to": "2026-002" }])
    );
    // Blank: it comes back without one.
    delete(&app, &office, maria, &uri).await.assert_redirect();
    restore(renovation, json!({ "another_code": true, "code": "" }))
        .await
        .assert_redirect();
    let page = get(&app, &office, maria, &uri).await;
    assert_eq!(prop(&page, "project")["code"], Value::Null);
    assert_eq!(logged(a, "project.deleted").await?.len(), 2);
    assert_eq!(logged(a, "project.restored").await?.len(), 3);
    Ok(())
}

/// The word is the company's own, everywhere, and nobody else's (D-164).
#[laravel::test]
async fn a_company_has_its_own_word_for_projects(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, maria, vera) = (office.pair.a.company, &office.pair.both, &office.vera);
    let shown = async |company: Ulid, user: &User| {
        let page = app
            .get("/projects")
            .acting_as(user)
            .with_session(json!({ "company_id": company.to_string() }))
            .await;
        prop(&page, "auth")["company"]["projects"].clone()
    };
    let standard = json!({ "one": "Project", "many": "Projects" });
    assert_eq!(shown(a, vera).await, standard);

    let long = "x".repeat(31);
    let refused = send(
        &app,
        &office,
        maria,
        "/projects/word",
        &json!({ "one": " ", "many": long }),
    )
    .await;
    assert_eq!(
        errors(&refused),
        json!({ "one": "Enter the word, such as Matter.", "many": "Use 30 characters or fewer." })
    );
    let matters = json!({ "one": " matter ", "many": "matters" });
    for _ in 0..2 {
        send(&app, &office, maria, "/projects/word", &matters)
            .await
            .assert_redirect();
    }
    assert_eq!(
        shown(a, vera).await,
        json!({ "one": "Matter", "many": "Matters" })
    );
    assert_eq!(shown(office.pair.b.company, maria).await, standard);

    // One entry for the two saves, and the Activity page uses the word.
    let page = get(&app, &office, maria, "/activity?kind=projects").await;
    let entries = prop(&page, "entries");
    assert_eq!(entries.as_array().map(Vec::len), Some(1));
    assert_eq!(
        entries[0]["did"],
        json!("changed what Projects are called from Projects to Matters")
    );
    let kinds = prop(&page, "kinds");
    assert!(
        kinds
            .as_array()
            .expect("kinds")
            .contains(&json!({ "value": "projects", "label": "Matters" })),
        "{kinds}"
    );
    Ok(())
}

/// The Activity page names the Project, with its page while it has one, and
/// can be narrowed to it.
#[laravel::test]
async fn the_activity_page_names_the_project(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let maria = &office.pair.both;
    send(&app, &office, maria, "/projects", &audit(&office))
        .await
        .assert_redirect();
    let audit = named(&office, "Annual audit").await?;
    let gone = office.pair.a.projects[0];
    delete(&app, &office, maria, &format!("/projects/{gone}"))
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
        json!({ "id": audit, "name": "Annual audit", "href": format!("/projects/{audit}") }),
    );
    let deleted = (
        json!("deleted it"),
        json!({ "id": gone, "name": "Office renovation", "href": null }),
    );
    assert_eq!(
        about("kind=projects".to_owned()).await.0,
        [deleted, added.clone()]
    );
    assert_eq!(
        about(format!("about={audit}")).await,
        (vec![added], json!({ "name": "Annual audit" }))
    );
    Ok(())
}

#[laravel::test]
async fn the_database_refuses_what_the_code_never_asks(_app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, b) = (&office.pair.a, &office.pair.b);
    let set = |change: &str| {
        format!(
            "UPDATE projects SET {change} WHERE id = '{}'",
            a.projects[0]
        )
    };
    for (sql, reason) in [
        (set("name = ' x'"), "projects_name_is_tidy"),
        (set("code = ''"), "projects_code_is_tidy"),
        (set("status = 'won'"), "projects_status_is_known"),
        (set("starts_on = '0206-01-01'"), "projects_days_are_real"),
        (
            set("starts_on = '2026-02-02', ends_on = '2026-02-01'"),
            "projects_end_after_they_start",
        ),
        (set("deleted_at = now()"), "projects_deleted_by_someone"),
        (
            set(&format!("contact_id = '{}'", b.contacts[0])),
            "projects_main_contact",
        ),
        (
            format!(
                "UPDATE projects SET deleted_at = NULL, deleted_by = NULL, code = '2026-001' WHERE id = '{}'",
                a.projects[1]
            ),
            "projects_one_code",
        ),
        (set("created_by = 1"), "permission denied"),
        (
            format!("DELETE FROM projects WHERE id = '{}'", a.projects[0]),
            "permission denied",
        ),
        (
            format!(
                "UPDATE companies SET project_word = 'Case' WHERE id = '{}'",
                a.company
            ),
            "companies_project_word_has_both",
        ),
        (
            format!(
                "UPDATE companies SET name = 'Mine' WHERE id = '{}'",
                a.company
            ),
            "permission denied",
        ),
    ] {
        let refused = app::tenancy::within(a.company, async |tx| {
            tx.query(db::AssertSqlSafe(sql.clone()))
                .unprepared()
                .await
                .map(drop)
        })
        .await;
        let error = format!("{:#}", refused.expect_err(&sql));
        assert!(error.contains(reason), "{sql}: {error}");
    }
    // Another company's row is not there to change.
    let word = app::tenancy::within(a.company, async |tx| {
        db::query!(
            tx,
            "UPDATE companies SET project_word = 'Case', project_words = 'Cases' WHERE id = {b.company}"
        )
        .update()
        .await
    })
    .await?;
    assert_eq!(word, 0);
    Ok(())
}
