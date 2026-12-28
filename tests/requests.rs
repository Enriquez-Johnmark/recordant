//! Document requests (W10.3, D-231): who asks and who is asked, what fills
//! one, who is told of what, and that nobody learns of a Document they
//! cannot open.

mod support;

use app::abilities;
use app::activity::Reader;
use app::links::To;
use app::models::User;
use app::testing::fixtures;
use app::{contacts, details, personal_data, projects, requests};
use laravel::db;
use laravel::str::{self, Ulid};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::civil::{Date, date};
use laravel::time::{Timestamp, ToSpan};
use serde_json::{Value, json};
use support::folders::{Office, in_a, logged, office, refused};
use support::storage::{app_with_storage, pdf, put_part, storage_running};
use support::trash::trash_document;

const TODAY: Date = date(2027, 3, 1);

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

async fn cancel(app: &Application, office: &Office, user: &User, id: Ulid) -> TestResponse {
    app.delete(format!("/requests/{id}"))
        .acting_as(user)
        .with_session(in_a(office))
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

/// What `user` is told: "kind title about document?", newest first.
async fn told(app: &Application, office: &Office, user: &User) -> Vec<String> {
    let items = prop(app, office, user, "/notifications", "items").await;
    items
        .as_array()
        .expect("items")
        .iter()
        .map(|one| {
            let said = ["kind", "title", "about"].map(|key| one[key].as_str().unwrap_or("-"));
            let leads = if one["document"].is_null() {
                "no"
            } else {
                "yes"
            };
            format!("{} {leads}", said.join(" | "))
        })
        .collect()
}

async fn state(id: Ulid) -> laravel::Result<(String, Option<String>, Option<Ulid>)> {
    let rows =
        db::query!("SELECT state, needed, document_id FROM document_requests WHERE id = {id}")
            .select_as::<(String, Option<String>, Option<Ulid>)>()
            .await?;
    Ok(rows.into_iter().next().expect("the request"))
}

async fn only() -> laravel::Result<Ulid> {
    let id: Option<Ulid> = db::query!(
        "SELECT id FROM document_requests WHERE state = 'open' ORDER BY id DESC LIMIT 1"
    )
    .scalar()
    .await?;
    Ok(id.expect("a request"))
}

/// An Office without the requests its look-alikes come with, a Contact and
/// the type Permit.
async fn a_client() -> laravel::Result<(Office, Ulid, Ulid)> {
    let office = office().await?;
    let a = office.pair.a.company;
    db::query!("DELETE FROM document_requests WHERE company_id = {a}")
        .delete()
        .await?;
    let contact = fixtures::contact(a, "Ang Realty", None, office.jose.id).await?;
    let permit = fixtures::preset_type(a, "permit_licence").await?;
    Ok((office, contact, permit))
}

#[laravel::test]
async fn someone_who_can_file_is_asked_and_told(app: Application) -> laravel::Result<()> {
    let (office, contact, permit) = a_client().await?;
    let (jose, pia, vera, maria) = (&office.jose, &office.pia, &office.vera, &office.pair.both);
    let a = office.pair.a.company;
    let uri = format!("/contacts/{contact}/requests");

    // Only people who can file are offered, and only they can be asked.
    let offered = prop(
        &app,
        &office,
        jose,
        &format!("/contacts/{contact}"),
        "requests",
    )
    .await;
    let names: Vec<_> = offered["people"]
        .as_array()
        .expect("people")
        .iter()
        .map(|one| one["name"].as_str().expect("a name").to_owned())
        .collect();
    assert_eq!(names, ["Jose Reyes", "Maria Santos", "Pia Lim"]);
    let body = |person: i64| json!({ "document_type": permit, "needed": " The 2027 one,  stamped ", "person": person, "due_on": "2099-01-31" });
    send(&app, &office, jose, &uri, body(vera.id))
        .await
        .assert_invalid(&["person"]);
    let outsider = fixtures::user("Ella Outside", "ella@elsewhere.test").await?;
    send(&app, &office, jose, &uri, body(outsider.id))
        .await
        .assert_invalid(&["person"]);
    // And what does not fit.
    let theirs = office.pair.b.document_types[0];
    for (field, change) in [
        ("document_type", json!({ "document_type": theirs })),
        ("document_type", json!({ "document_type": "" })),
        ("needed", json!({ "needed": "é".repeat(201) })),
        ("due_on", json!({ "due_on": "2020-01-01" })),
        ("due_on", json!({ "due_on": "tomorrow" })),
    ] {
        let mut wrong = body(pia.id);
        for (key, value) in change.as_object().expect("one") {
            wrong[key] = value.clone();
        }
        send(&app, &office, jose, &uri, wrong)
            .await
            .assert_invalid(&[field]);
    }
    // Someone who only views asks nobody, and that is kept.
    let no = send(&app, &office, vera, &uri, body(pia.id)).await;
    no.assert_forbidden();
    no.assert_see(contacts::NOT_YOURS);
    assert_eq!(
        refused("folder:contribute").await?,
        [(Some(vera.id), Some(a))]
    );
    let project = fixtures::project(a, "Unit 3B", None, None, jose.id).await?;
    let of_it = format!("/projects/{project}/requests");
    let no = send(&app, &office, vera, &of_it, body(pia.id)).await;
    no.assert_forbidden();
    no.assert_see(projects::NOT_YOURS);
    assert!(logged(a, "contact.document_requested").await?.is_empty());

    send(&app, &office, jose, &uri, body(pia.id))
        .await
        .assert_redirect_to(format!("/contacts/{contact}"));
    let id = only().await?;
    assert_eq!(
        told(&app, &office, pia).await,
        ["requested | The 2027 one, stamped | Ang Realty no"]
    );
    assert!(told(&app, &office, jose).await.is_empty());
    assert!(told(&app, &office, maria).await.is_empty());
    // The log says who, what type and by when, and not what was typed.
    assert_eq!(
        logged(a, "contact.document_requested").await?,
        [(
            contact,
            jose.id,
            json!({ "request_id": id, "type": "Permit / Licence", "user_id": pia.id, "due_on": "2099-01-31" })
        )]
    );

    // Everyone who may change the Contact sees it there, and no Viewer.
    for (person, can_cancel) in [(jose, true), (pia, true), (maria, true)] {
        let page = prop(
            &app,
            &office,
            person,
            &format!("/contacts/{contact}"),
            "requests",
        )
        .await;
        let one = &page["open"][0];
        assert_eq!(one["needed"], json!("The 2027 one, stamped"));
        assert_eq!(one["of"]["name"], json!("Pia Lim"));
        assert_eq!(one["by"]["name"], json!(jose.name));
        assert_eq!(one["overdue"], json!(false));
        assert_eq!(one["can_cancel"], json!(can_cancel), "{}", person.name);
    }
    let hers = app
        .get(format!("/contacts/{contact}"))
        .acting_as(vera)
        .with_session(in_a(&office))
        .await;
    assert_eq!(hers.assert_inertia().prop("requests"), None);
    hers.assert_dont_see("stamped");

    // The Requests page has it for its two people alone.
    let page = async |person: &User, list: &str| {
        let list = prop(&app, &office, person, "/requests", list).await;
        list.as_array().expect("a list").len()
    };
    assert_eq!((page(pia, "to_do").await, page(pia, "asked").await), (1, 0));
    assert_eq!(
        (page(jose, "to_do").await, page(jose, "asked").await),
        (0, 1)
    );
    assert_eq!(
        (page(maria, "to_do").await, page(maria, "asked").await),
        (0, 0)
    );
    // Someone who asks themselves has it in both, and is told nothing.
    send(
        &app,
        &office,
        maria,
        &uri,
        json!({ "document_type": permit, "person": maria.id }),
    )
    .await
    .assert_redirect();
    assert_eq!(
        (page(maria, "to_do").await, page(maria, "asked").await),
        (1, 1)
    );
    assert!(told(&app, &office, maria).await.is_empty());
    Ok(())
}

/// The list looks at roles and grants itself (Q5): it must name whoever the
/// Folder check lets file somewhere, and nobody else.
#[laravel::test]
async fn who_can_be_asked_is_whoever_can_file(app: Application) -> laravel::Result<()> {
    let (office, contact, _) = a_client().await?;
    let a = office.pair.a.company;
    let own = fixtures::folder(a, Some(office.contracts), "Permits", true).await?;
    let mut ids = Vec::new();
    for (name, role, folder, level) in [
        ("Ana Diaz", "Viewer", None, "view"),
        ("Bea Uy", "Viewer", Some(own), "view"),
        ("Carl Yap", "Viewer", Some(own), "contribute"),
        ("Dina Tan", "Viewer", Some(office.personnel), "manage"),
        ("Fe Go", "Staff", None, "view"),
    ] {
        let email = format!(
            "{}@delacruz.test",
            name.split(' ').next().unwrap_or("x").to_lowercase()
        );
        let person = fixtures::user(name, &email).await?;
        fixtures::member(a, person.id, role).await?;
        if let Some(folder) = folder {
            fixtures::grant_person(a, folder, person.id, level).await?;
        }
        ids.push(person.id);
    }
    // Someone who left, whose role could.
    let gil = fixtures::user("Gil Co", "gil@delacruz.test").await?;
    fixtures::member(a, gil.id, "Staff").await?;
    db::query!(
        "UPDATE memberships SET deactivated_at = now(), deactivated_by = {office.jose.id}
         WHERE company_id = {a} AND user_id = {gil.id}"
    )
    .update()
    .await?;

    let offered = prop(
        &app,
        &office,
        &office.jose,
        &format!("/contacts/{contact}"),
        "requests",
    )
    .await;
    let mut listed: Vec<i64> = offered["people"]
        .as_array()
        .expect("people")
        .iter()
        .map(|one| one["id"].as_i64().expect("an id"))
        .collect();
    listed.sort_unstable();
    let by_the_check: Vec<i64> = app::tenancy::within(a, async |tx| {
        let rows = tx
            .query(
                "SELECT m.user_id FROM memberships m
                 WHERE m.deactivated_at IS NULL
                   AND EXISTS (SELECT 1 FROM folder_access(m.user_id) f WHERE f.level_rank >= 2)
                 ORDER BY m.user_id",
            )
            .select()
            .await?;
        rows.iter().map(|row| row.try_get("user_id")).collect()
    })
    .await?;
    assert_eq!(listed, by_the_check);
    let of_these: Vec<bool> = ids.iter().map(|id| listed.contains(id)).collect();
    assert_eq!(of_these, [false, false, true, true, true]);
    Ok(())
}

#[laravel::test]
async fn its_two_people_and_admins_cancel_one(app: Application) -> laravel::Result<()> {
    let (office, contact, permit) = a_client().await?;
    let (jose, pia, vera, maria) = (&office.jose, &office.pia, &office.vera, &office.pair.both);
    let a = office.pair.a.company;
    let luz = fixtures::user("Luz Tan", "luz@delacruz.test").await?;
    fixtures::member(a, luz.id, "Staff").await?;
    let ask = async || {
        fixtures::request(
            a,
            (To::Contact, contact),
            (permit, Some("Stamped")),
            (pia.id, jose.id),
            None,
        )
        .await
    };
    let id = ask().await?;
    // Luz sees it on the Contact's page; Vera may not know of it.
    cancel(&app, &office, &luz, id).await.assert_forbidden();
    cancel(&app, &office, vera, id).await.assert_not_found();
    assert_eq!(state(id).await?.0, "open");
    for person in [jose, pia, maria] {
        let id = ask().await?;
        cancel(&app, &office, person, id).await.assert_redirect();
        // What was asked in words is gone.
        assert_eq!(state(id).await?, ("cancelled".to_owned(), None, None));
        cancel(&app, &office, person, id).await.assert_not_found();
    }
    let entries = logged(a, "contact.request_cancelled").await?;
    let by: Vec<i64> = entries.iter().map(|(_, by, _)| *by).collect();
    assert_eq!(by, [jose.id, pia.id, maria.id]);

    // Whoever asked still sees that, for 90 days.
    let asked = async || prop(&app, &office, jose, "/requests", "asked").await;
    let list = asked().await;
    let states: Vec<_> = list
        .as_array()
        .expect("a list")
        .iter()
        .map(|one| one["state"].as_str().expect("a state"))
        .collect();
    assert_eq!(states, ["open", "cancelled", "cancelled", "cancelled"]);
    for days in [89, 91] {
        let id = str::ulid();
        db::query!(
            "INSERT INTO document_requests (company_id, id, contact_id, document_type_id, asked_of, asked_by, asked_at,
                                            state, ended_at, ended_by)
             VALUES ({a}, {id}, {contact}, {permit}, {pia.id}, {jose.id}, now() - interval '100 days',
                     'cancelled', now() - make_interval(days => {days}), {pia.id})"
        )
        .insert()
        .await?;
    }
    assert_eq!(asked().await.as_array().expect("a list").len(), 5);
    Ok(())
}

/// Overdue is an open one whose day has passed, on both pages.
#[laravel::test]
async fn one_is_overdue_from_the_day_after(app: Application) -> laravel::Result<()> {
    let (office, contact, permit) = a_client().await?;
    let (jose, pia, a) = (&office.jose, &office.pia, office.pair.a.company);
    let today = details::today()?;
    let mut ids = Vec::new();
    for days in [-1, 0, 1] {
        let due = today.checked_add(days.days())?.to_string();
        let to = (To::Contact, contact);
        ids.push(fixtures::request(a, to, (permit, None), (pia.id, jose.id), Some(&due)).await?);
    }
    let overdue = async |user: &User, uri: &str, name: &str| {
        let page = prop(&app, &office, user, uri, name).await;
        let list = page.get("open").unwrap_or(&page).as_array().cloned();
        let mut found: Vec<_> = list
            .expect("a list")
            .iter()
            .filter(|one| one["overdue"] == json!(true))
            .map(|one| one["id"].clone())
            .collect();
        found.sort_by_key(ToString::to_string);
        found
    };
    let page = format!("/contacts/{contact}");
    assert_eq!(overdue(jose, &page, "requests").await, [json!(ids[0])]);
    assert_eq!(overdue(pia, "/requests", "to_do").await, [json!(ids[0])]);
    assert_eq!(overdue(jose, "/requests", "asked").await, [json!(ids[0])]);
    cancel(&app, &office, jose, ids[0]).await.assert_redirect();
    assert!(overdue(jose, "/requests", "asked").await.is_empty());
    Ok(())
}

/// Send a file for `request` on the page of `contact`, as `user`.
async fn attach(
    app: &Application,
    office: &Office,
    user: &User,
    contact: Ulid,
    body: Value,
    bytes: &[u8],
) -> laravel::Result<TestResponse> {
    let started = send(
        app,
        office,
        user,
        &format!("/contacts/{contact}/files"),
        body,
    )
    .await;
    let Some(id) = started.json()["id"].as_str().map(str::to_owned) else {
        return Ok(started);
    };
    let signed = send(
        app,
        office,
        user,
        &format!("/uploads/{id}/parts"),
        json!({ "parts": [1] }),
    )
    .await;
    let url = signed.json()["parts"][0]["url"]
        .as_str()
        .expect("url")
        .to_owned();
    put_part(&url, bytes.to_vec()).await?;
    Ok(send(
        app,
        office,
        user,
        &format!("/uploads/{id}/complete"),
        json!({}),
    )
    .await)
}

async fn permit_of(a: Ulid) -> laravel::Result<Ulid> {
    let id: Option<Ulid> = db::query!(
        "SELECT id FROM link_types WHERE company_id = {a} AND name = 'Permit or licence of'"
    )
    .scalar()
    .await?;
    Ok(id.expect("the Link type"))
}

/// The roadmap's first criterion.
#[laravel::test(app = app_with_storage)]
async fn an_upload_against_a_request_fills_it_and_tells_whoever_asked(
    app: Application,
) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let (office, contact, permit) = a_client().await?;
    let (jose, pia) = (&office.jose, &office.pia);
    let a = office.pair.a.company;
    let of = permit_of(a).await?;
    let to = (To::Contact, contact);
    let mut open = Vec::new();
    for _ in 0..3 {
        let what = (permit, Some("The 2027 one"));
        open.push(fixtures::request(a, to, what, (pia.id, jose.id), None).await?);
    }
    let body = |request: Ulid, document_type: Ulid| {
        json!({
            "filename": "Permit 2027.pdf", "mime_type": "application/pdf", "size": 4096,
            "document_type": document_type, "folder": office.contracts, "link_type": of, "request": request,
        })
    };

    // A file of another type, for another Contact, or for one that ended.
    let contract = fixtures::preset_type(a, "contract").await?;
    let other = fixtures::contact(a, "Bagong Realty", None, jose.id).await?;
    let ended = fixtures::request(a, to, (permit, None), (pia.id, jose.id), None).await?;
    cancel(&app, &office, jose, ended).await.assert_redirect();
    for (record, body) in [
        (contact, body(open[0], contract)),
        (other, body(open[0], permit)),
        (contact, body(ended, permit)),
        (contact, body(office.pair.b.request, permit)),
        (contact, body(str::ulid(), permit)),
    ] {
        attach(&app, &office, pia, record, body, &pdf(4096))
            .await?
            .assert_invalid(&["document_type"]);
    }

    attach(
        &app,
        &office,
        pia,
        contact,
        body(open[0], permit),
        &pdf(4096),
    )
    .await?
    .assert_ok();
    let (filled, needed, document) = state(open[0]).await?;
    assert_eq!((filled.as_str(), needed), ("filled", None));
    let document = document.expect("the Document");
    assert_eq!(state(open[1]).await?.0, "open", "only the one it was for");
    assert_eq!(
        told(&app, &office, jose).await,
        ["request_filled | Permit / Licence | Ang Realty yes"]
    );
    assert!(
        told(&app, &office, pia).await.is_empty(),
        "it is no news to who sent it"
    );
    assert_eq!(
        logged(a, "document.request_filled").await?,
        [(document, pia.id, json!({ "request_id": open[0] }))]
    );
    let asked = prop(&app, &office, jose, "/requests", "asked").await;
    let one = asked
        .as_array()
        .expect("a list")
        .iter()
        .find(|one| one["id"] == json!(open[0]))
        .expect("it")
        .clone();
    assert_eq!(one["state"], json!("filled"));
    assert_eq!(
        one["document"],
        json!({ "id": document, "title": "Permit 2027.pdf" })
    );
    assert_eq!(one["ended_by"]["name"], json!("Pia Lim"));

    // Cancelled while the file is on its way: it is filed all the same.
    let started = send(
        &app,
        &office,
        pia,
        &format!("/contacts/{contact}/files"),
        body(open[1], permit),
    )
    .await;
    let id = started.json()["id"].as_str().expect("id").to_owned();
    let signed = send(
        &app,
        &office,
        pia,
        &format!("/uploads/{id}/parts"),
        json!({ "parts": [1] }),
    )
    .await;
    let url = signed.json()["parts"][0]["url"]
        .as_str()
        .expect("url")
        .to_owned();
    put_part(&url, pdf(4096)).await?;
    cancel(&app, &office, jose, open[1]).await.assert_redirect();
    send(
        &app,
        &office,
        pia,
        &format!("/uploads/{id}/complete"),
        json!({}),
    )
    .await
    .assert_ok();
    assert_eq!(state(open[1]).await?, ("cancelled".to_owned(), None, None));
    assert_eq!(logged(a, "document.request_filled").await?.len(), 1);
    Ok(())
}

/// An Inbox item that was sent for `request`, as after a scan whose place no
/// longer fitted.
async fn waiting_for(office: &Office, request: Ulid, by: i64) -> laravel::Result<Ulid> {
    let a = office.pair.a.company;
    let item = fixtures::document(a, "Scan", by).await?;
    fixtures::version(a, item, by).await?;
    let upload = fixtures::upload(a, by, "scan.pdf", "clean", Some(item)).await?;
    db::query!(
        "INSERT INTO upload_attachments (company_id, upload_id, request_id) VALUES ({a}, {upload}, {request})"
    )
    .insert()
    .await?;
    Ok(item)
}

#[laravel::test]
async fn one_is_filled_from_the_inbox_too(app: Application) -> laravel::Result<()> {
    let (office, contact, permit) = a_client().await?;
    let (jose, pia) = (&office.jose, &office.pia);
    let a = office.pair.a.company;
    let to = (To::Contact, contact);
    let ask = async || fixtures::request(a, to, (permit, None), (pia.id, jose.id), None).await;
    let file = async |item: Ulid, document_type: Ulid| {
        let body = json!({ "document_type": document_type, "file_as": "official", "title": "Permit", "folder": office.contracts });
        send(&app, &office, pia, &format!("/inbox/{item}/file"), body)
            .await
            .assert_redirect();
    };
    let first = ask().await?;
    let item = waiting_for(&office, first, pia.id).await?;
    // Someone who files it as something else did not bring what was asked.
    let contract = fixtures::preset_type(a, "contract").await?;
    file(item, contract).await;
    assert_eq!(state(first).await?.0, "open");
    let item = waiting_for(&office, first, pia.id).await?;
    file(item, permit).await;
    let (filled, _, document) = state(first).await?;
    assert_eq!((filled.as_str(), document), ("filled", Some(item)));
    // A second file for it is filed, and changes nothing.
    let late = waiting_for(&office, first, pia.id).await?;
    file(late, permit).await;
    assert_eq!(state(first).await?.2, Some(item));
    assert_eq!(logged(a, "document.request_filled").await?.len(), 1);
    Ok(())
}

/// Nobody learns through a request of a Document they cannot open.
#[laravel::test]
async fn whoever_cannot_open_it_is_told_only_that_it_was_filled(
    app: Application,
) -> laravel::Result<()> {
    let (office, contact, permit) = a_client().await?;
    let (jose, pia) = (&office.jose, &office.pia);
    let a = office.pair.a.company;
    let to = (To::Contact, contact);
    let asked = fixtures::request(a, to, (permit, None), (jose.id, pia.id), None).await?;
    let body = json!({ "document_type": permit, "file_as": "official", "title": "Secret permit", "folder": office.payroll });
    let item = waiting_for(&office, asked, jose.id).await?;
    send(&app, &office, jose, &format!("/inbox/{item}/file"), body)
        .await
        .assert_redirect();
    assert_eq!(state(asked).await?.0, "filled");
    assert_eq!(
        told(&app, &office, pia).await,
        ["request_filled | Permit / Licence | Ang Realty no"]
    );
    for uri in [
        "/requests",
        "/notifications",
        &format!("/contacts/{contact}"),
    ] {
        let page = app
            .get(uri)
            .acting_as(pia)
            .with_session(in_a(&office))
            .await;
        page.assert_dont_see("Secret permit");
        page.assert_dont_see(&item.to_string());
    }
    // And once she can open the Folder she is told which; in Trash it is
    // gone again.
    fixtures::grant_person(a, office.payroll, pia.id, "view").await?;
    let title =
        async || prop(&app, &office, pia, "/requests", "asked").await[0]["document"].clone();
    assert_eq!(title().await["title"], json!("Secret permit"));
    trash_document(a, item, jose.id).await?;
    assert_eq!(title().await, Value::Null);

    // The Contact's own log says nothing of requests to someone who sees no
    // such Document: that one is not open any more would tell her.
    send(
        &app,
        &office,
        pia,
        &format!("/contacts/{contact}/requests"),
        json!({ "document_type": permit, "person": jose.id }),
    )
    .await
    .assert_redirect();
    let history = prop(
        &app,
        &office,
        pia,
        &format!("/contacts/{contact}"),
        "activity",
    )
    .await;
    assert!(!history.to_string().contains("asked"), "{history}");
    Ok(())
}

async fn morning(office: &Office, days: i32) -> laravel::Result<usize> {
    let day = TODAY.checked_add(days.days())?;
    requests::remind(office.pair.a.company, day).await
}

#[laravel::test]
async fn whoever_is_asked_is_reminded_three_days_before_and_on_the_day(
    app: Application,
) -> laravel::Result<()> {
    let (office, contact, permit) = a_client().await?;
    let (jose, pia) = (&office.jose, &office.pia);
    let a = office.pair.a.company;
    let to = (To::Contact, contact);
    let due = Some("2027-03-11");
    let id = fixtures::request(a, to, (permit, None), (pia.id, jose.id), due).await?;
    fixtures::request(a, to, (permit, None), (pia.id, jose.id), None).await?;
    let gone = fixtures::request(a, to, (permit, None), (pia.id, jose.id), due).await?;
    cancel(&app, &office, jose, gone).await.assert_redirect();

    let mut counts = Vec::new();
    for days in [6, 7, 8, 9, 10, 11, 12] {
        counts.push(morning(&office, days).await?);
    }
    assert_eq!(counts, [0, 1, 0, 0, 1, 0, 0]);
    assert_eq!(
        told(&app, &office, pia).await,
        ["request_due | Permit / Licence | Ang Realty no"],
        "the later one takes the place of the first"
    );
    assert!(told(&app, &office, jose).await.is_empty());

    // One that was missed is made up for, for a week.
    for (due, late, expected) in [("2027-04-01", 7, 1), ("2027-04-01", 8, 0)] {
        db::query!("UPDATE document_requests SET due_on = {due}::text::date, reminded_days = NULL WHERE id = {id}")
            .update()
            .await?;
        assert_eq!(morning(&office, 31 + late).await?, expected, "{late}");
    }
    // Filled or cancelled, there is nothing to be told of any more.
    cancel(&app, &office, pia, id).await.assert_redirect();
    assert!(told(&app, &office, pia).await.is_empty());
    Ok(())
}

/// Asked today for something of today or the day after tomorrow, one knows.
#[laravel::test]
async fn nobody_is_reminded_of_what_they_were_asked_just_now(
    app: Application,
) -> laravel::Result<()> {
    let (office, contact, permit) = a_client().await?;
    let (jose, pia) = (&office.jose, &office.pia);
    let a = office.pair.a.company;
    let today = Timestamp::now().in_tz("Asia/Manila")?.date();
    for (days, expected) in [(0, [0, 0]), (2, [0, 1]), (3, [0, 1]), (4, [1, 1])] {
        let day = today.checked_add(days.days())?;
        send(
            &app,
            &office,
            jose,
            &format!("/contacts/{contact}/requests"),
            json!({ "document_type": permit, "person": pia.id, "due_on": day }),
        )
        .await
        .assert_redirect();
        // The next morning they are, of one four days off, and on the day.
        let first = today.checked_add(i32::from(days == 4).days())?;
        assert_eq!(
            [
                requests::remind(a, first).await?,
                requests::remind(a, day).await?
            ],
            expected,
            "{days} days"
        );
        db::query!("DELETE FROM document_requests WHERE company_id = {a}")
            .delete()
            .await?;
    }
    Ok(())
}

#[laravel::test]
async fn a_contact_has_a_hundred_open_at_most(app: Application) -> laravel::Result<()> {
    let (office, contact, permit) = a_client().await?;
    let a = office.pair.a.company;
    let (jose, pia) = (office.jose.id, office.pia.id);
    let to = (To::Contact, contact);
    for _ in 0..99 {
        fixtures::request(a, to, (permit, None), (pia, jose), None).await?;
    }
    let uri = format!("/contacts/{contact}/requests");
    let body = json!({ "document_type": permit, "person": pia });
    send(&app, &office, &office.jose, &uri, body.clone())
        .await
        .assert_redirect();
    send(&app, &office, &office.jose, &uri, body)
        .await
        .assert_invalid(&["document_type"]);
    Ok(())
}

/// One for a duplicate is one for the Contact it was merged into, and none
/// is asked for a deleted one.
#[laravel::test]
async fn a_request_goes_with_its_contact(app: Application) -> laravel::Result<()> {
    let (office, contact, permit) = a_client().await?;
    let (jose, pia, maria) = (&office.jose, &office.pia, &office.pair.both);
    let a = office.pair.a.company;
    let double = fixtures::contact(a, "Ang Realty Inc", None, jose.id).await?;
    let to = (To::Contact, double);
    let id = fixtures::request(a, to, (permit, None), (pia.id, jose.id), None).await?;
    send(
        &app,
        &office,
        maria,
        &format!("/contacts/{contact}/merge"),
        json!({ "duplicate": double }),
    )
    .await
    .assert_redirect();
    let page = prop(
        &app,
        &office,
        pia,
        &format!("/contacts/{contact}"),
        "requests",
    )
    .await;
    assert_eq!(page["open"][0]["id"], json!(id));
    let mine = prop(&app, &office, pia, "/requests", "to_do").await;
    assert_eq!(mine[0]["name"], json!("Ang Realty"));
    assert_eq!(mine[0]["record"], json!(contact));

    db::query!(
        "UPDATE contacts SET deleted_at = now(), deleted_by = {maria.id} WHERE id = {contact}"
    )
    .update()
    .await?;
    assert_eq!(
        prop(&app, &office, pia, "/requests", "to_do").await,
        json!([])
    );
    send(
        &app,
        &office,
        jose,
        &format!("/contacts/{contact}/requests"),
        json!({ "document_type": permit, "person": pia.id }),
    )
    .await
    .assert_not_found();
    Ok(())
}

/// What was typed may name someone: the report finds it.
#[laravel::test]
async fn a_name_in_a_request_is_found(_app: Application) -> laravel::Result<()> {
    let (office, contact, permit) = a_client().await?;
    let a = office.pair.a.company;
    let (jose, pia, maria) = (office.jose.id, office.pia.id, &office.pair.both);
    let to = (To::Contact, contact);
    let what = (permit, Some("The one of Ramon Dizon"));
    let id = fixtures::request(a, to, what, (pia, jose), None).await?;
    fixtures::request(a, to, (permit, Some("Another")), (pia, jose), None).await?;
    let abilities = abilities::of(a, maria.id).await?;
    let reader = Reader {
        user: maria.id,
        abilities,
    };
    let found = personal_data::find(a, reader, &["Dizon, Ramon".to_owned()]).await?;
    let ids: Vec<Ulid> = found.requests.iter().map(|one| one.id).collect();
    assert_eq!(ids, [id]);
    assert_eq!(found.requests[0].name, "Ang Realty");
    Ok(())
}
