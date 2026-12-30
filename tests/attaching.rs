//! W6.4 (D-113, D-120, D-180): the pages of a Contact and a Project show the
//! Documents linked to them that their reader can open, and count no others.
//! A file attached there is filed directly once it is checked, with its Link,
//! if its uploader still may; until then nobody else knows of it.

mod support;

use app::attaching::CHOOSE_FOLDER;
use app::document_types::NOT_OFFERED;
use app::links::CHOOSE_TYPE;
use app::models::User;
use app::sensitivity::NOT_A_CHOICE;
use app::tenancy;
use app::testing::fixtures;
use laravel::db;
use laravel::str::{self, Ulid};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::antivirus::test_virus;
use support::folders::{Office, in_a, logged, office};
use support::storage::{app_with_storage, pdf, put_part, storage_running};
use support::trash::{filed, trash_document};

async fn get(app: &Application, office: &Office, user: &User, uri: &str) -> TestResponse {
    let page = app
        .get(uri)
        .acting_as(user)
        .with_session(in_a(office))
        .await;
    page.assert_ok();
    page
}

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
    get(app, office, user, uri)
        .await
        .assert_inertia()
        .prop(name)
        .cloned()
        .unwrap_or(Value::Null)
}

async fn link_type(company: Ulid, name: &str) -> laravel::Result<Ulid> {
    let id: Option<Ulid> =
        db::query!("SELECT id FROM link_types WHERE company_id = {company} AND name = {name}")
            .scalar()
            .await?;
    Ok(id.expect("the Link type"))
}

/// Link `document` to a Contact (or, with `project`, a Project).
async fn link(
    company: Ulid,
    document: Ulid,
    record: Ulid,
    project: bool,
    name: &str,
) -> laravel::Result<()> {
    let (id, of) = (str::ulid(), link_type(company, name).await?);
    let (contact, project) = if project {
        (None, Some(record))
    } else {
        (Some(record), None)
    };
    db::query!(
        "INSERT INTO document_links (company_id, id, document_id, type_id, contact_id, project_id, created_by)
         SELECT {company}, {id}, {document}, {of}, {contact}, {project}, created_by
         FROM documents WHERE id = {document}"
    )
    .insert()
    .await?;
    Ok(())
}

async fn dated(document: Ulid, day: &str) -> laravel::Result<()> {
    db::query!("UPDATE documents SET document_date = {day}::text::date WHERE id = {document}")
        .update()
        .await?;
    Ok(())
}

/// The titles in a list of Documents, in order.
fn titles(list: &Value) -> Vec<&str> {
    list["documents"]
        .as_array()
        .expect("Documents")
        .iter()
        .map(|one| one["title"].as_str().expect("a title"))
        .collect()
}

/// A company with a Contact and a Project, and four Documents linked to both:
/// two in Contracts, one in Payroll (closed to Pia) and one in Personnel
/// (Confidential, Jose's alone).
struct Client {
    office: Office,
    contact: Ulid,
    project: Ulid,
}

impl Client {
    fn pages(&self) -> [String; 2] {
        [
            format!("/contacts/{}", self.contact),
            format!("/projects/{}", self.project),
        ]
    }
}

async fn client() -> laravel::Result<Client> {
    let office = office().await?;
    let a = office.pair.a.company;
    let jose = office.jose.id;
    let contact = fixtures::contact(a, "Ang Realty", None, jose).await?;
    let project = fixtures::project(a, "Makati fit-out", None, None, jose).await?;
    for (folder, title, day) in [
        (office.contracts, "Lease 2025", "2025-03-01"),
        (office.contracts, "Lease 2026", "2026-03-01"),
        (office.payroll, "Payroll advice", "2026-01-15"),
        (office.personnel, "Contract of J. Reyes", "2026-02-01"),
    ] {
        let document = filed(a, folder, title, jose).await?;
        dated(document, day).await?;
        link(a, document, contact, false, "About").await?;
        link(a, document, project, true, "About").await?;
    }
    Ok(Client {
        office,
        contact,
        project,
    })
}

#[laravel::test]
async fn a_page_lists_and_counts_only_what_its_reader_can_open(
    app: Application,
) -> laravel::Result<()> {
    let client = client().await?;
    let office = &client.office;
    let (jose, pia, vera, maria) = (&office.jose, &office.pia, &office.vera, &office.pair.both);
    let cases: [(&User, &[&str]); 4] = [
        (
            jose,
            &[
                "Lease 2026",
                "Contract of J. Reyes",
                "Payroll advice",
                "Lease 2025",
            ],
        ),
        (pia, &["Lease 2026", "Lease 2025"]),
        // A Viewer has no Folder but General.
        (vera, &[]),
        // An admin opens every Folder but the Confidential one.
        (maria, &["Lease 2026", "Payroll advice", "Lease 2025"]),
    ];
    for path in client.pages() {
        for (person, expected) in cases {
            let page = get(&app, office, person, &path).await;
            let list = page
                .assert_inertia()
                .prop("documents")
                .cloned()
                .expect("Documents");
            assert_eq!(titles(&list), expected, "{path} {}", person.name);
            assert_eq!(list["total"], json!(expected.len()), "{path}");
            let counted: i64 = list["types"]
                .as_array()
                .expect("types")
                .iter()
                .map(|one| one["documents"].as_i64().expect("a number"))
                .sum();
            assert_eq!(json!(counted), list["total"], "{path}");
            for hidden in [
                "Payroll advice",
                "Contract of J. Reyes",
                "Payroll",
                "Personnel",
            ] {
                if !titles(&list).contains(&hidden) && hidden.contains(' ') {
                    page.assert_dont_see(hidden);
                }
            }
        }
    }
    Ok(())
}

#[laravel::test]
async fn a_row_says_what_it_is_and_where_it_stands(app: Application) -> laravel::Result<()> {
    let client = client().await?;
    let office = &client.office;
    let a = office.pair.a.company;
    let maria = office.pair.both.id;
    let document: Option<Ulid> =
        db::query!("SELECT id FROM documents WHERE company_id = {a} AND title = 'Lease 2025'")
            .scalar()
            .await?;
    let document = document.expect("the lease");
    let version: Option<Ulid> =
        db::query!("SELECT id FROM versions WHERE document_id = {document}")
            .scalar()
            .await?;
    fixtures::state(a, version.expect("v1"), "official").await?;
    fixtures::version(a, document, maria).await?;
    // The same Contact twice, in two ways: one row, both said.
    link(a, document, client.contact, false, "Contract of").await?;
    let contract = fixtures::preset_type(a, "contract").await?;
    db::query!(
        "UPDATE documents SET document_type_id = {contract}, reference = 'L-25', expiry_date = '2025-12-31'
         WHERE id = {document}"
    )
    .update()
    .await?;
    let [path, _] = client.pages();
    fixtures::grant_person(a, office.contracts, office.vera.id, "view").await?;

    let list = prop(&app, office, &office.pia, &path, "documents").await;
    assert_eq!(list["total"], json!(2));
    let row = &list["documents"][1];
    for (name, value) in [
        ("id", json!(document)),
        ("title", json!("Lease 2025")),
        ("type_name", json!("Contract / Agreement")),
        ("link_types", json!("About, Contract of")),
        ("folder", json!("Contracts")),
        ("reference", json!("L-25")),
        ("document_date", json!("2025-03-01")),
        ("day", json!("2025-03-01")),
        ("expired", json!(true)),
        ("official", json!(true)),
        ("waiting_draft", json!(2)),
    ] {
        assert_eq!(row[name], value, "{name}");
    }
    // Nothing tells someone with View of the Draft (D-158).
    let veras = prop(&app, office, &office.vera, &path, "documents").await;
    assert_eq!(veras["documents"][1]["waiting_draft"], Value::Null);
    assert_eq!(veras["documents"][1]["title"], json!("Lease 2025"));

    // Narrowed to one type; the types stay, each with its number.
    let contracts = prop(
        &app,
        office,
        &office.pia,
        &format!("{path}?type={contract}"),
        "documents",
    )
    .await;
    assert_eq!(titles(&contracts), ["Lease 2025"]);
    assert_eq!(contracts["total"], json!(1));
    assert_eq!(contracts["document_type"], json!(contract));
    assert_eq!(contracts["types"], list["types"]);
    // A type none of them has, or nonsense, is passed over.
    let permit = fixtures::preset_type(a, "permit_licence").await?;
    for asked in [permit.to_string(), "nonsense".to_owned()] {
        let all = prop(
            &app,
            office,
            &office.pia,
            &format!("{path}?type={asked}"),
            "documents",
        )
        .await;
        assert_eq!(all, list, "{asked}");
    }

    // Without a date of its own, the day it was filed, in Manila.
    db::query!(
        "UPDATE documents SET document_date = NULL, filed_at = '2026-06-30 18:00+00' WHERE id = {document}"
    )
    .update()
    .await?;
    let now = prop(&app, office, &office.pia, &path, "documents").await;
    assert_eq!(titles(&now), ["Lease 2025", "Lease 2026"]);
    assert_eq!(now["documents"][0]["day"], json!("2026-07-01"));
    assert_eq!(now["documents"][0]["document_date"], Value::Null);

    // One in Trash is not there.
    trash_document(a, document, maria).await?;
    let left = prop(&app, office, &office.pia, &path, "documents").await;
    assert_eq!(titles(&left), ["Lease 2026"]);
    assert_eq!(left["total"], json!(1));
    assert_eq!(left["types"].as_array().map(Vec::len), Some(1));
    Ok(())
}

#[laravel::test]
async fn fifty_to_a_page_and_past_the_end_is_the_last(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let jose = office.jose.id;
    let contact = fixtures::contact(a, "Ang Realty", None, jose).await?;
    for n in 0..51 {
        let document = fixtures::document(a, &format!("Bill {n:02}"), jose).await?;
        fixtures::file(a, document, office.contracts).await?;
        link(a, document, contact, false, "About").await?;
    }
    let path = format!("/contacts/{contact}");
    let page = async |n: &str| {
        prop(
            &app,
            &office,
            &office.pia,
            &format!("{path}?documents={n}"),
            "documents",
        )
        .await
    };
    let first = page("1").await;
    assert_eq!(titles(&first).len(), 50);
    assert_eq!(
        [&first["total"], &first["page"], &first["per_page"]],
        [51, 1, 50]
    );
    let last = page("2").await;
    assert_eq!(titles(&last), ["Bill 50"]);
    assert_eq!(page("9").await, last);
    assert_eq!(page("0").await, first);

    // Narrowed to a type, the total is of that type alone.
    let contract = fixtures::preset_type(a, "contract").await?;
    db::query!(
        "UPDATE documents SET document_type_id = {contract}
         WHERE company_id = {a} AND title IN ('Bill 01', 'Bill 02', 'Bill 03')"
    )
    .update()
    .await?;
    let three = page(&format!("1&type={contract}")).await;
    assert_eq!(three["total"], json!(3));
    // A page that is exactly full is the last.
    db::query!("UPDATE documents SET trashed_at = now(), trashed_by = {jose} WHERE company_id = {a} AND title = 'Bill 50'")
        .update()
        .await?;
    let full = page("2").await;
    assert_eq!([&full["total"], &full["page"]], [50, 1]);
    assert_eq!(titles(&full).len(), 50);
    Ok(())
}

/// What the form sends: the file and where it goes.
fn file(document_type: Ulid, folder: Ulid, link_type: Ulid, size: usize) -> Value {
    json!({
        "filename": "Permit 2026.pdf", "mime_type": "application/pdf", "size": size,
        "document_type": document_type, "folder": folder, "link_type": link_type,
    })
}

/// Start attaching `bytes` on the page at `path` and send the whole file,
/// short of saying so.
async fn sent(
    app: &Application,
    office: &Office,
    user: &User,
    path: &str,
    (document_type, folder, link_type): (Ulid, Ulid, Ulid),
    bytes: &[u8],
) -> laravel::Result<String> {
    let body = file(document_type, folder, link_type, bytes.len());
    let started = send(app, office, user, &format!("{path}/files"), body).await;
    started.assert_ok();
    let id = started.json()["id"].as_str().expect("id").to_owned();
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
    Ok(id)
}

/// Finish the upload. Jobs run at once in tests, so it is checked by then.
async fn finish(app: &Application, office: &Office, user: &User, id: &str) {
    send(
        app,
        office,
        user,
        &format!("/uploads/{id}/complete"),
        json!({}),
    )
    .await
    .assert_ok();
}

/// The Document an upload became: its state, title, Folder and type.
async fn became(id: &str) -> laravel::Result<Option<Value>> {
    db::query!(
        "SELECT json_build_object('id', d.id, 'status', d.status, 'title', d.title, 'folder', d.folder_id,
                'type', d.document_type_id, 'sensitivity', d.sensitivity, 'filed_by', d.filed_by,
                'state', (SELECT s.state FROM version_states s WHERE s.document_id = d.id),
                'links', (SELECT count(*) FROM document_links l WHERE l.document_id = d.id))
         FROM uploads u JOIN documents d ON d.id = u.document_id WHERE u.id = {id}"
    )
    .scalar()
    .await
}

#[laravel::test(app = app_with_storage)]
async fn an_attached_file_is_filed_directly_with_its_link(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let client = client().await?;
    let office = &client.office;
    let a = office.pair.a.company;
    let pia = &office.pia;
    let about = link_type(a, "Permit or licence of").await?;
    // Filed as Official, and as a Draft, as its type says.
    let official = fixtures::preset_type(a, "permit_licence").await?;
    let draft = fixtures::preset_type(a, "contract").await?;
    db::query!("UPDATE document_types SET default_file_as = 'draft' WHERE id = {draft}")
        .update()
        .await?;
    for (n, (path, document_type, state, label)) in client
        .pages()
        .into_iter()
        .zip([
            (official, "official", "internal"),
            (draft, "draft", "confidential"),
        ])
        .map(|(path, (document_type, state, label))| (path, document_type, state, label))
        .enumerate()
    {
        let place = (document_type, office.contracts, about);
        let id = sent(&app, office, pia, &path, place, &pdf(4096 + n)).await?;
        finish(&app, office, pia, &id).await;

        let document = became(&id).await?.expect("a Document");
        for (name, value) in [
            ("status", json!("filed")),
            ("title", json!("Permit 2026.pdf")),
            ("folder", json!(office.contracts)),
            ("type", json!(document_type)),
            ("sensitivity", json!(label)),
            ("filed_by", json!(pia.id)),
            ("state", json!(state)),
            ("links", json!(1)),
        ] {
            assert_eq!(document[name], value, "{path} {name}");
        }
        let list = prop(&app, office, pia, &path, "documents").await;
        assert_eq!(list["total"], json!(3), "{path}");
        let row = list["documents"]
            .as_array()
            .expect("rows")
            .iter()
            .find(|row| row["id"] == document["id"])
            .expect("the new one");
        assert_eq!(row["link_types"], json!("Permit or licence of"));
        assert_eq!(
            prop(&app, office, pia, &path, "arriving").await,
            json!([]),
            "{path}"
        );
        // Each step is in the log, by the person.
        let subject: Ulid = document["id"]
            .as_str()
            .and_then(|id| id.parse().ok())
            .expect("an id");
        for action in ["document.uploaded", "document.filed", "document.linked"] {
            let entries = logged(a, action).await?;
            let its: Vec<_> = entries.iter().filter(|(of, ..)| *of == subject).collect();
            assert_eq!(its.len(), 1, "{action}");
            assert_eq!(its[0].1, pia.id, "{action}");
        }
        let entries = logged(a, "document.filed").await?;
        let (.., payload) = entries.iter().find(|(of, ..)| *of == subject).expect("one");
        assert_eq!(payload["file_as"], json!(state));
        assert_eq!(payload["folder_id"], json!(office.contracts));
    }
    // It never waited in the Inbox.
    get(&app, office, pia, "/inbox")
        .await
        .assert_dont_see("Permit 2026");
    Ok(())
}

/// A type that needs approval is filed as a Draft, though it says Official
/// (W10.1, D-233). The worker files it, with its own login.
/// Whether AI is to look for the Facts of `document` (W14.14).
async fn looked_for(document: &Value) -> laravel::Result<Option<i64>> {
    let document = document["id"].as_str().expect("id");
    db::query!(
        "SELECT r.asked_by FROM ai_readings r
         JOIN versions v ON v.company_id = r.company_id AND v.id = r.version_id
         WHERE v.document_id = {document} AND r.feature = 'facts'"
    )
    .scalar()
    .await
}

/// A type with a list of usual Facts has AI look for them in a file that is
/// filed as Official at once, in the name of whoever sent it, and not in a
/// Draft, nor for a company that has AI off (W14.14, D-263).
#[laravel::test(app = app_with_storage)]
async fn an_attached_file_that_is_official_has_its_facts_looked_for(
    app: Application,
) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let client = client().await?;
    let office = &client.office;
    let (a, pia) = (office.pair.a.company, &office.pia);
    let about = link_type(a, "Permit or licence of").await?;
    let [path, _] = client.pages();
    let official = fixtures::preset_type(a, "permit_licence").await?;
    let draft = fixtures::preset_type(a, "contract").await?;
    db::query!("UPDATE document_types SET default_file_as = 'draft' WHERE id = {draft}")
        .update()
        .await?;
    for of in [official, draft] {
        let id = str::ulid();
        db::query!(
            "INSERT INTO document_type_facts (company_id, id, type_id, name, kind, created_at)
             VALUES ({a}, {id}, {of}, 'Fee', 'amount', now())"
        )
        .insert()
        .await?;
    }
    for (n, (ai, of, asked_by)) in [
        (false, official, None),
        (true, official, Some(pia.id)),
        (true, draft, None),
    ]
    .into_iter()
    .enumerate()
    {
        if ai {
            support::ai::on(a).await?;
        }
        let place = (of, office.contracts, about);
        let id = sent(&app, office, pia, &path, place, &pdf(5000 + n)).await?;
        finish(&app, office, pia, &id).await;
        let document = became(&id).await?.expect("a Document");
        assert_eq!(document["status"], "filed");
        assert_eq!(looked_for(&document).await?, asked_by, "file {n}");
    }
    Ok(())
}

#[laravel::test(app = app_with_storage)]
async fn an_attached_file_that_needs_approval_is_a_draft(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let client = client().await?;
    let office = &client.office;
    let (a, pia) = (office.pair.a.company, &office.pia);
    let about = link_type(a, "Permit or licence of").await?;
    let permit = fixtures::preset_type(a, "permit_licence").await?;
    let approver = format!("person:{}", office.jose.id);
    app::approvals::set_steps(a, office.pair.both.id, permit, &[approver]).await?;
    let [path, _] = client.pages();
    let place = (permit, office.contracts, about);
    let id = sent(&app, office, pia, &path, place, &pdf(4096)).await?;
    finish(&app, office, pia, &id).await;
    let document = became(&id).await?.expect("a Document");
    assert_eq!(document["status"], json!("filed"));
    assert_eq!(document["state"], json!("draft"));
    let filed = logged(a, "document.filed").await?;
    assert_eq!(filed.last().expect("it").2["file_as"], json!("draft"));
    Ok(())
}

#[laravel::test]
async fn only_what_fits_can_be_attached(app: Application) -> laravel::Result<()> {
    let client = client().await?;
    let office = &client.office;
    let (a, b) = (office.pair.a.company, office.pair.b.company);
    let pia = &office.pia;
    let permit = fixtures::preset_type(a, "permit_licence").await?;
    let about = link_type(a, "About").await?;
    let retired = fixtures::preset_type(a, "bank_statement").await?;
    db::query!("UPDATE document_types SET retired_at = now() WHERE id = {retired}")
        .update()
        .await?;
    let projects_only = str::ulid();
    db::query!(
        "INSERT INTO link_types (company_id, id, name, for_contacts, for_projects)
         VALUES ({a}, {projects_only}, 'Drawing of', false, true)"
    )
    .insert()
    .await?;
    let theirs = (
        fixtures::preset_type(b, "permit_licence").await?,
        link_type(b, "About").await?,
    );
    let [path, project] = client.pages();
    let there = format!("{path}/files");
    let contracts = office.contracts;
    for (body, field, message) in [
        (
            file(retired, contracts, about, 10),
            "document_type",
            NOT_OFFERED,
        ),
        (
            file(theirs.0, contracts, about, 10),
            "document_type",
            NOT_OFFERED,
        ),
        // One she only knows nothing of, one closed to her, B's, and none.
        (
            file(permit, office.personnel, about, 10),
            "folder",
            CHOOSE_FOLDER,
        ),
        (
            file(permit, office.payroll, about, 10),
            "folder",
            CHOOSE_FOLDER,
        ),
        (
            file(permit, office.pair.b.folders[1], about, 10),
            "folder",
            CHOOSE_FOLDER,
        ),
        (
            file(permit, str::ulid(), about, 10),
            "folder",
            CHOOSE_FOLDER,
        ),
        (
            file(permit, contracts, theirs.1, 10),
            "link_type",
            CHOOSE_TYPE,
        ),
        (
            file(permit, contracts, projects_only, 10),
            "link_type",
            CHOOSE_TYPE,
        ),
    ] {
        let answer = send(&app, office, pia, &there, body.clone()).await;
        answer.assert_invalid(&[field]);
        assert_eq!(
            answer.json()["errors"][field],
            json!([message]),
            "{body} {field}"
        );
    }
    // View is not enough, and the form is not offered for it.
    fixtures::grant_person(a, contracts, office.vera.id, "view").await?;
    let answer = send(
        &app,
        office,
        &office.vera,
        &there,
        file(permit, contracts, about, 10),
    )
    .await;
    answer.assert_invalid(&["folder"]);
    assert_eq!(
        prop(&app, office, &office.vera, &path, "attach").await,
        Value::Null
    );
    let offered = prop(&app, office, pia, &path, "attach").await;
    let names = |list: &Value, name: &str| -> Vec<String> {
        list.as_array()
            .expect("a list")
            .iter()
            .map(|one| one[name].as_str().expect("text").to_owned())
            .collect()
    };
    assert_eq!(names(&offered["folders"], "path"), ["Contracts", "General"]);
    assert!(!names(&offered["link_types"], "name").contains(&"Drawing of".to_owned()));
    assert!(!names(&offered["document_types"], "name").contains(&"Bank Statement".to_owned()));
    let for_project = prop(&app, office, pia, &project, "attach").await;
    assert!(names(&for_project["link_types"], "name").contains(&"Drawing of".to_owned()));

    // A deleted Contact is not there to attach to.
    db::query!(
        "UPDATE contacts SET deleted_at = now(), deleted_by = {pia.id} WHERE id = {client.contact}"
    )
    .update()
    .await?;
    send(
        &app,
        office,
        pia,
        &there,
        file(permit, contracts, about, 10),
    )
    .await
    .assert_not_found();
    let kept: Option<i64> = db::query!("SELECT count(*) FROM upload_attachments")
        .scalar()
        .await?;
    assert_eq!(kept, Some(0));
    Ok(())
}

/// The web process without its storage keys: starting anything there fails.
fn app_without_storage() -> Application {
    app::testing::configure()
        .with_envs([
            ("QUARANTINE_ACCESS_KEY_ID", ""),
            ("QUARANTINE_SECRET_ACCESS_KEY", ""),
        ])
        .create()
}

/// Asked before the upload starts in storage, which would keep it for
/// nothing.
#[laravel::test(app = app_without_storage)]
async fn what_does_not_fit_never_reaches_storage(app: Application) -> laravel::Result<()> {
    let client = client().await?;
    let office = &client.office;
    let a = office.pair.a.company;
    let permit = fixtures::preset_type(a, "permit_licence").await?;
    let about = link_type(a, "About").await?;
    for path in client.pages() {
        let there = format!("{path}/files");
        let body = file(permit, office.payroll, about, 10);
        send(&app, office, &office.pia, &there, body)
            .await
            .assert_invalid(&["folder"]);
        let body = file(permit, office.contracts, about, 10);
        send(&app, office, &office.pia, &there, body)
            .await
            .assert_internal_server_error();
    }
    Ok(())
}

/// Each is checked for viruses before it is filed (W3.3): one with a virus is
/// not, and only its uploader reads of it there.
#[laravel::test(app = app_with_storage)]
async fn an_attached_file_with_a_virus_is_never_filed(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let client = client().await?;
    let office = &client.office;
    let a = office.pair.a.company;
    let about = link_type(a, "Permit or licence of").await?;
    let permit = fixtures::preset_type(a, "permit_licence").await?;
    for path in client.pages() {
        let before = prop(&app, office, &office.pia, &path, "documents").await;
        let place = (permit, office.contracts, about);
        let file = [pdf(100), test_virus()].concat();
        let id = sent(&app, office, &office.pia, &path, place, &file).await?;
        finish(&app, office, &office.pia, &id).await;
        assert!(became(&id).await?.is_none(), "{path}");
        let after = prop(&app, office, &office.pia, &path, "documents").await;
        assert_eq!(before, after, "{path}");
        let arriving = prop(&app, office, &office.pia, &path, "arriving").await;
        assert_eq!(arriving[0]["status"], json!("rejected"), "{path}");
        let others = prop(&app, office, &office.jose, &path, "arriving").await;
        assert_eq!(others, json!([]), "{path}");
    }
    Ok(())
}

#[laravel::test(app = app_with_storage)]
async fn what_no_longer_fits_when_it_is_checked_waits_in_the_inbox(
    app: Application,
) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let client = client().await?;
    let office = &client.office;
    let a = office.pair.a.company;
    let vera = &office.vera;
    let [path, _] = client.pages();
    let about = link_type(a, "About").await?;
    for (n, change) in [
        "view",
        "left",
        "type retired",
        "type deleted",
        "folder deleted",
        "link type retired",
        "contact deleted",
        "nothing",
    ]
    .into_iter()
    .enumerate()
    {
        let folder = fixtures::folder(a, None, &format!("Permits {n}"), false).await?;
        let grant = fixtures::grant_person(a, folder, vera.id, "contribute").await?;
        let (document_type, _) = fixtures::custom_type(a, &format!("Permit {n}"), "Number").await?;
        let id = sent(
            &app,
            office,
            vera,
            &path,
            (document_type, folder, about),
            &pdf(5000 + n),
        )
        .await?;
        match change {
            "view" => {
                db::query!("UPDATE folder_grants SET level = 'view' WHERE id = {grant}")
                    .update()
                    .await?;
            }
            "left" => {
                db::query!("DELETE FROM folder_grants WHERE id = {grant}")
                    .delete()
                    .await?;
            }
            "type retired" => {
                db::query!(
                    "UPDATE document_types SET retired_at = now() WHERE id = {document_type}"
                )
                .update()
                .await?;
            }
            "type deleted" => {
                db::query!("DELETE FROM document_types WHERE id = {document_type}")
                    .delete()
                    .await?;
            }
            "folder deleted" => {
                db::query!("DELETE FROM folder_grants WHERE folder_id = {folder}")
                    .delete()
                    .await?;
                db::query!("DELETE FROM folders WHERE id = {folder}")
                    .delete()
                    .await?;
            }
            "link type retired" => {
                db::query!("UPDATE link_types SET retired_at = now() WHERE id = {about}")
                    .update()
                    .await?;
            }
            "contact deleted" => {
                db::query!("UPDATE contacts SET deleted_at = now(), deleted_by = {vera.id} WHERE id = {client.contact}")
                    .update()
                    .await?;
            }
            _ => {}
        }
        finish(&app, office, vera, &id).await;
        db::query!("UPDATE link_types SET retired_at = NULL WHERE id = {about}")
            .update()
            .await?;
        db::query!(
            "UPDATE contacts SET deleted_at = NULL, deleted_by = NULL WHERE id = {client.contact}"
        )
        .update()
        .await?;

        let document = became(&id).await?.expect("a Document");
        let waits = change != "nothing";
        let (status, links) = if waits { ("inbox", 0) } else { ("filed", 1) };
        assert_eq!(document["status"], json!(status), "{change}");
        assert_eq!(document["links"], json!(links), "{change}");
        // She is told where it is, on the page she sent it from.
        let arriving = prop(&app, office, vera, &path, "arriving").await;
        let told: Vec<_> = arriving
            .as_array()
            .expect("a list")
            .iter()
            .filter(|one| one["id"] == json!(id))
            .map(|one| one["status"].clone())
            .collect();
        assert_eq!(
            told,
            if waits { vec![json!("inbox")] } else { vec![] },
            "{change}"
        );
        let inbox = get(&app, office, vera, "/inbox").await;
        if waits {
            inbox.assert_see(&id);
        } else {
            inbox.assert_dont_see(&id);
        }
        // Not to anyone else.
        assert_eq!(
            prop(&app, office, &office.jose, &path, "arriving").await,
            json!([])
        );
    }
    Ok(())
}

/// The scan worker files it, with its own login, which may read no name: a
/// merge meanwhile (D-225) sends its Link to the one that was kept.
#[laravel::test(app = app_with_storage)]
async fn a_file_on_its_way_to_a_duplicate_goes_to_the_one_kept(
    app: Application,
) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let client = client().await?;
    let office = &client.office;
    let (a, jose) = (office.pair.a.company, &office.jose);
    let (about, contract) = (
        link_type(a, "About").await?,
        link_type(a, "Contract of").await?,
    );
    let (kept, _) = fixtures::custom_type(a, "Permit", "Number").await?;
    let contact = fixtures::contact(a, "Ang Realty Inc", None, jose.id).await?;
    let project = fixtures::project(a, "Makati fit out", None, None, jose.id).await?;
    let mut on_their_way = Vec::new();
    for (path, link_type, size) in [
        (&client.pages()[0], contract, 6000),
        (&client.pages()[1], about, 6100),
    ] {
        let to = (kept, office.contracts, link_type);
        on_their_way.push(sent(&app, office, jose, path, to, &pdf(size)).await?);
    }
    for (to, one, duplicate) in [
        ("contacts", contact, client.contact),
        ("projects", project, client.project),
    ] {
        send(
            &app,
            office,
            &office.pair.both,
            &format!("/{to}/{one}/merge"),
            json!({ "duplicate": duplicate }),
        )
        .await
        .assert_redirect();
    }
    // On the page of the one that was kept while they are checked.
    let both = on_their_way.join(",");
    let set = async |to: &str| {
        db::query!("UPDATE uploads SET status = {to} WHERE company_id = {a} AND id::text = ANY (string_to_array({both}, ','))")
            .update()
            .await
    };
    assert_eq!(set("quarantined").await?, 2);
    for (path, id) in [
        format!("/contacts/{contact}"),
        format!("/projects/{project}"),
    ]
    .iter()
    .zip(&on_their_way)
    {
        let arriving = prop(&app, office, jose, path, "arriving").await;
        assert_eq!(arriving[0]["id"], json!(id), "{path}");
    }
    assert_eq!(set("uploading").await?, 2);
    for id in &on_their_way {
        finish(&app, office, jose, id).await;
        let became = became(id).await?.expect("a Document");
        assert_eq!(
            [&became["status"], &became["links"]],
            [&json!("filed"), &json!(1)]
        );
    }
    let linked: Option<i64> = db::query!(
        "SELECT count(*) FROM document_links WHERE contact_id = {contact} OR project_id = {project}"
    )
    .scalar()
    .await?;
    assert_eq!(linked, Some(2));
    Ok(())
}

/// A file being checked or refused may be for a Folder that is closed to
/// the Inbox's reviewer: Maria is an admin and cannot open Personnel.
#[laravel::test(app = app_with_storage)]
async fn only_its_uploader_knows_of_a_file_on_its_way(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let client = client().await?;
    let office = &client.office;
    let a = office.pair.a.company;
    let (jose, maria) = (&office.jose, &office.pair.both);
    let [path, other] = client.pages();
    let place = (
        fixtures::preset_type(a, "employee_document").await?,
        office.personnel,
        link_type(a, "About").await?,
    );
    let program = [b"MZ\x90\x00\x03\x00\x00\x00".as_slice(), &[0; 4096]].concat();
    let id = sent(&app, office, jose, &path, place, &program).await?;
    db::query!("UPDATE uploads SET status = 'quarantined' WHERE id = {id}")
        .update()
        .await?;
    let on_its_way = prop(&app, office, jose, &path, "arriving").await;
    assert_eq!(
        on_its_way,
        json!([{ "id": id, "filename": "Permit 2026.pdf", "status": "quarantined", "reject_reason": null, "slow": false }])
    );
    for (person, uri) in [
        (jose, "/inbox"),
        (maria, "/inbox"),
        (maria, path.as_str()),
        (maria, "/activity"),
        (jose, other.as_str()),
    ] {
        get(&app, office, person, uri)
            .await
            .assert_dont_see("Permit 2026");
    }

    db::query!("UPDATE uploads SET status = 'uploading' WHERE id = {id}")
        .update()
        .await?;
    finish(&app, office, jose, &id).await;
    assert_eq!(became(&id).await?, None);
    let refused = prop(&app, office, jose, &path, "arriving").await;
    assert_eq!(refused[0]["status"], json!("rejected"));
    assert!(refused[0]["reject_reason"].is_string());
    get(&app, office, jose, "/inbox")
        .await
        .assert_see("Permit 2026");
    for uri in ["/inbox", path.as_str(), "/activity"] {
        get(&app, office, maria, uri)
            .await
            .assert_dont_see("Permit 2026");
    }
    // Once she can file in Personnel, the log tells her.
    fixtures::grant_person(a, office.personnel, maria.id, "contribute").await?;
    get(&app, office, maria, "/activity")
        .await
        .assert_see("Permit 2026");
    // A day later the page has said it long enough.
    db::query!("UPDATE uploads SET updated_at = now() - interval '25 hours' WHERE id = {id}")
        .update()
        .await?;
    assert_eq!(prop(&app, office, jose, &path, "arriving").await, json!([]));
    Ok(())
}

async fn choose(
    app: &Application,
    office: &Office,
    user: &User,
    document_type: Ulid,
    folder: &str,
) -> TestResponse {
    send(
        app,
        office,
        user,
        &format!("/document-types/{document_type}/folder"),
        json!({ "folder": folder }),
    )
    .await
}

/// The Folder `document_type` starts with on a Contact's page.
async fn starts_with(
    app: &Application,
    office: &Office,
    user: &User,
    path: &str,
    document_type: Ulid,
) -> Value {
    let offered = prop(app, office, user, path, "attach").await;
    offered["document_types"]
        .as_array()
        .expect("types")
        .iter()
        .find(|one| one["id"] == json!(document_type))
        .expect("the type")["folder"]
        .clone()
}

#[laravel::test]
async fn an_admin_chooses_the_folder_a_type_starts_with(app: Application) -> laravel::Result<()> {
    let client = client().await?;
    let office = &client.office;
    let a = office.pair.a.company;
    let (maria, jose, pia) = (&office.pair.both, &office.jose, &office.pia);
    let [path, _] = client.pages();
    let permit = fixtures::preset_type(a, "permit_licence").await?;
    let folders = [office.contracts, office.payroll, office.personnel].map(|id| id.to_string());
    assert_eq!(
        starts_with(&app, office, pia, &path, permit).await,
        Value::Null
    );

    // Changed and cleared, each once in the log; the same again is nothing.
    for folder in [&folders[0], &folders[0], &folders[1], ""] {
        choose(&app, office, maria, permit, folder)
            .await
            .assert_redirect();
    }
    let changes: Vec<_> = logged(a, "document_type.default_folder_changed")
        .await?
        .into_iter()
        .map(|(subject, by, change)| {
            assert_eq!((subject, by), (permit, maria.id));
            assert_eq!(change["name"], json!("Permit / Licence"));
            [
                change["old_folder_id"].clone(),
                change["new_folder_id"].clone(),
            ]
        })
        .collect();
    assert_eq!(
        changes,
        [
            [Value::Null, json!(folders[0])],
            [json!(folders[0]), json!(folders[1])],
            [json!(folders[1]), Value::Null],
        ]
    );

    // Only someone who can file there is offered it; the file goes
    // elsewhere for the rest, and nothing names it.
    choose(&app, office, maria, permit, &folders[1])
        .await
        .assert_redirect();
    assert_eq!(
        starts_with(&app, office, jose, &path, permit).await,
        json!(folders[1])
    );
    assert_eq!(
        starts_with(&app, office, pia, &path, permit).await,
        Value::Null
    );
    get(&app, office, pia, &path)
        .await
        .assert_dont_see(&folders[1]);

    // Not a Folder of another company, nor nonsense, nor by someone else.
    let theirs = office.pair.b.folders[1].to_string();
    for wrong in [theirs.as_str(), "nonsense"] {
        let answer = choose(&app, office, maria, permit, wrong).await;
        answer.assert_invalid(&["folder"]);
        assert_eq!(answer.json()["errors"]["folder"], json!([NOT_A_CHOICE]));
    }
    choose(&app, office, jose, permit, &folders[0])
        .await
        .assert_forbidden();
    let b_type = fixtures::preset_type(office.pair.b.company, "permit_licence").await?;
    choose(&app, office, maria, b_type, &folders[0])
        .await
        .assert_not_found();
    Ok(())
}

/// Jose alone manages Personnel; it is Confidential, and Maria knows its
/// name until it goes inside a Folder she cannot know of.
#[laravel::test]
async fn the_types_page_says_only_that_a_folder_is_hidden(app: Application) -> laravel::Result<()> {
    let client = client().await?;
    let office = &client.office;
    let a = office.pair.a.company;
    let maria = &office.pair.both;
    let permit = fixtures::preset_type(a, "permit_licence").await?;
    let hidden = fixtures::folder(a, Some(office.personnel), "Disputes", false).await?;
    choose(&app, office, maria, permit, &hidden.to_string())
        .await
        .assert_invalid(&["folder"]);
    db::query!(
        "INSERT INTO document_type_folders (company_id, type_id, folder_id) VALUES ({a}, {permit}, {hidden})"
    )
    .insert()
    .await?;
    let page = get(&app, office, maria, "/document-types").await;
    let mut expected = json!({});
    expected[permit.to_string()] = Value::Null;
    assert_eq!(
        page.assert_inertia().prop("default_folders").cloned(),
        Some(expected)
    );
    page.assert_dont_see("Disputes");
    page.assert_dont_see(&hidden.to_string());
    // Nor does the log name it to her when she changes it.
    choose(&app, office, maria, permit, "")
        .await
        .assert_redirect();
    get(&app, office, maria, "/activity")
        .await
        .assert_dont_see("Disputes");
    Ok(())
}

fn refused<T>(result: laravel::Result<T>, reason: &str) {
    let error = result.err().map(|error| error.to_string());
    assert!(
        error.as_ref().is_some_and(|error| error.contains(reason)),
        "expected {reason}, got {error:?}"
    );
}

/// The database keeps each in its company, and where a file was sent as it
/// was, whatever the code does.
#[laravel::test]
async fn the_database_keeps_where_a_file_goes(_app: Application) -> laravel::Result<()> {
    let client = client().await?;
    let office = &client.office;
    let (a, b) = (office.pair.a.company, office.pair.b.company);
    let upload = fixtures::upload(a, office.pia.id, "x.pdf", "quarantined", None).await?;
    let permit = fixtures::preset_type(a, "permit_licence").await?;
    let about = link_type(a, "About").await?;
    let theirs = (
        fixtures::preset_type(b, "permit_licence").await?,
        office.pair.b.folders[1],
        link_type(b, "About").await?,
        office.pair.b.contacts[0],
        office.pair.b.projects[0],
    );
    let (contact, project) = (client.contact, client.project);
    let add = async |company: Ulid,
                     (document_type, folder, link_type): (Ulid, Ulid, Ulid),
                     (contact, project): (Option<Ulid>, Option<Ulid>)| {
        tenancy::within(a, async |tx| {
            db::query!(
                tx,
                "INSERT INTO upload_attachments (company_id, upload_id, document_type_id, folder_id,
                                                 link_type_id, contact_id, project_id)
                 VALUES ({company}, {upload}, {document_type}, {folder}, {link_type}, {contact}, {project})"
            )
            .insert()
            .await
            .map(|_| ())
        })
        .await
    };
    let ours = (permit, office.contracts, about);
    let to = (Some(contact), None);
    refused(add(b, ours, to).await, "row-level security");
    for (place, record, reason) in [
        (
            (theirs.0, ours.1, ours.2),
            to,
            "upload_attachments_document_type",
        ),
        ((ours.0, theirs.1, ours.2), to, "upload_attachments_folder"),
        (
            (ours.0, ours.1, theirs.2),
            to,
            "upload_attachments_link_type",
        ),
        (ours, (Some(theirs.3), None), "upload_attachments_contact"),
        (ours, (None, Some(theirs.4)), "upload_attachments_project"),
        (ours, (None, None), "upload_attachments_join_one"),
        (
            ours,
            (Some(contact), Some(project)),
            "upload_attachments_join_one",
        ),
    ] {
        refused(add(a, place, record).await, reason);
    }
    add(a, ours, to).await?;
    let change = tenancy::within(a, async |tx| {
        db::query!(tx, "UPDATE upload_attachments SET folder_id = NULL")
            .update()
            .await
    })
    .await;
    refused(change, "permission denied");
    let choose = async |company: Ulid, document_type: Ulid, folder: Ulid| {
        tenancy::within(a, async |tx| {
            db::query!(
                tx,
                "INSERT INTO document_type_folders (company_id, type_id, folder_id)
                 VALUES ({company}, {document_type}, {folder})"
            )
            .insert()
            .await
            .map(|_| ())
        })
        .await
    };
    refused(
        choose(a, permit, theirs.1).await,
        "document_type_folders_folder",
    );
    refused(
        choose(a, theirs.0, office.contracts).await,
        "document_type_folders_type",
    );
    refused(choose(b, theirs.0, theirs.1).await, "row-level security");
    choose(a, permit, office.contracts).await?;
    Ok(())
}
