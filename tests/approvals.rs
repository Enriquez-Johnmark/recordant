//! Approval chains (W10.1, D-233): a Version of a type with steps becomes
//! Official once each step approved it, or with a reason and a flag; being
//! named in a step opens nothing; and the database holds to it too.

mod support;

use app::models::User;
use app::testing::fixtures;
use app::{approvals, tenancy, versions};
use laravel::db;
use laravel::str::{self, Ulid};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::folders::{Office, in_a, logged, office, refused};
use support::trash::trash_version;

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

/// A Lease in Contracts, where Jose and Pia contribute and Maria manages: its
/// Official Version, its Draft, and its type, which is approved by Pia and
/// then by an admin.
struct Lease {
    office: Office,
    document: Ulid,
    official: Ulid,
    draft: Ulid,
    document_type: Ulid,
}

async fn lease() -> laravel::Result<Lease> {
    let office = office().await?;
    let side = &office.pair.a;
    let document = *side.documents.last().expect("the lease");
    let [.., official, draft] = side.versions[..] else {
        panic!("two Versions")
    };
    let document_type = type_of(document).await?;
    let steps = [
        format!("person:{}", office.pia.id),
        role(side.company, "Admin").await?,
    ];
    approvals::set_steps(side.company, office.pair.both.id, document_type, &steps).await?;
    Ok(Lease {
        office,
        document,
        official,
        draft,
        document_type,
    })
}

async fn type_of(document: Ulid) -> laravel::Result<Ulid> {
    let id: Option<Ulid> =
        db::query!("SELECT document_type_id FROM documents WHERE id = {document}")
            .scalar()
            .await?;
    Ok(id.expect("a type"))
}

async fn role(company: Ulid, name: &str) -> laravel::Result<String> {
    let id: Option<Ulid> =
        db::query!("SELECT id FROM roles WHERE company_id = {company} AND name = {name}")
            .scalar()
            .await?;
    Ok(format!("role:{}", id.expect("the role")))
}

impl Lease {
    fn at(&self, what: &str) -> String {
        format!("/versions/{}/{what}", self.draft)
    }

    /// The Draft as `user`'s Document page shows it.
    async fn shown(&self, app: &Application, user: &User) -> Value {
        self.version(app, user, self.draft).await
    }

    async fn version(&self, app: &Application, user: &User, version: Ulid) -> Value {
        let uri = format!("/documents/{}", self.document);
        let versions = prop(app, &self.office, user, &uri, "versions").await;
        versions["all"]
            .as_array()
            .expect("every Version")
            .iter()
            .find(|one| one["id"] == json!(version))
            .cloned()
            .expect("the Version")
    }

    /// What `user` may do to the Draft about its approval.
    async fn may(&self, app: &Application, user: &User) -> Vec<&'static str> {
        let can = self.shown(app, user).await["can"].clone();
        ["mark", "mark_unapproved", "ask", "cancel", "approve"]
            .into_iter()
            .filter(|key| can[key] == true)
            .collect()
    }

    async fn state(&self) -> laravel::Result<(String, bool)> {
        let version = self.draft;
        let rows =
            db::query!("SELECT state, unapproved FROM version_states WHERE version_id = {version}")
                .select_as::<(String, bool)>()
                .await?;
        Ok(rows.into_iter().next().expect("its state"))
    }
}

/// What `user` is told of approvals, newest first: "kind v2".
async fn told(app: &Application, office: &Office, user: &User) -> Vec<String> {
    let items = prop(app, office, user, "/notifications", "items").await;
    items
        .as_array()
        .expect("items")
        .iter()
        .filter(|one| {
            one["kind"]
                .as_str()
                .is_some_and(|kind| kind.contains("appro"))
        })
        .map(|one| format!("{} v{}", one["kind"].as_str().expect("kind"), one["number"]))
        .collect()
}

/// The titles waiting for `user` on the Requests page, with their step.
async fn waiting(app: &Application, office: &Office, user: &User) -> Vec<String> {
    let rows = prop(app, office, user, "/requests", "to_approve").await;
    rows.as_array()
        .expect("rows")
        .iter()
        .map(|one| {
            let title = one["title"].as_str().expect("title");
            format!(
                "{title} v{} {}/{}",
                one["number"], one["step"], one["steps"]
            )
        })
        .collect()
}

#[laravel::test]
async fn it_is_official_only_once_both_steps_approved_it(app: Application) -> laravel::Result<()> {
    let lease = lease().await?;
    let office = &lease.office;
    let (maria, jose, pia) = (&office.pair.both, &office.jose, &office.pia);
    let a = office.pair.a.company;
    let mark = async || send(&app, office, maria, &lease.at("official"), json!({})).await;

    mark().await.assert_invalid(&["reason"]);
    assert_eq!(
        lease.may(&app, maria).await,
        ["mark", "mark_unapproved", "ask"]
    );
    assert_eq!(lease.may(&app, jose).await, ["ask"]);

    let asked = send(&app, office, jose, &lease.at("approval"), json!({})).await;
    asked.assert_redirect_to(format!("/documents/{}", lease.document));
    assert_eq!(told(&app, office, pia).await, ["approval_asked v2"]);
    assert!(
        told(&app, office, maria).await.is_empty(),
        "not her turn yet"
    );
    assert_eq!(waiting(&app, office, pia).await, ["Lease contract v2 1/2"]);
    assert!(waiting(&app, office, maria).await.is_empty());
    assert_eq!(lease.may(&app, jose).await, ["cancel"]);
    assert_eq!(lease.may(&app, pia).await, ["approve"]);
    assert_eq!(
        lease.may(&app, maria).await,
        ["mark", "mark_unapproved", "cancel"]
    );
    send(&app, office, jose, &lease.at("approval"), json!({}))
        .await
        .assert_invalid(&["version"]);

    // Neither out of turn nor by whoever asked.
    let approve =
        async |user| send(&app, office, user, &lease.at("approval/approve"), json!({})).await;
    approve(maria).await.assert_forbidden();
    approve(jose).await.assert_forbidden();
    approve(pia).await.assert_redirect();
    approve(pia).await.assert_forbidden();
    mark().await.assert_invalid(&["reason"]);
    let shown = lease.shown(&app, jose).await["approval"].clone();
    assert_eq!(shown["state"], json!("open"));
    assert_eq!(shown["stuck"], json!(false));
    assert_eq!(shown["steps"][0]["name"], json!("Pia Lim"));
    assert_eq!(shown["steps"][0]["by"]["name"], json!("Pia Lim"));
    assert_eq!(shown["steps"][1]["name"], json!("Admin"));
    assert_eq!(shown["steps"][1]["by"], Value::Null);
    assert_eq!(told(&app, office, maria).await, ["approval_asked v2"]);
    assert!(told(&app, office, pia).await.is_empty(), "her turn is over");
    assert!(
        told(&app, office, jose).await.is_empty(),
        "not the last step"
    );
    assert_eq!(
        waiting(&app, office, maria).await,
        ["Lease contract v2 2/2"]
    );

    approve(maria).await.assert_redirect();
    assert_eq!(told(&app, office, jose).await, ["approved v2"]);
    assert_eq!(
        lease.state().await?,
        ("draft".to_owned(), false),
        "not by itself"
    );
    approve(maria).await.assert_invalid(&["version"]);
    send(&app, office, jose, &lease.at("approval"), json!({}))
        .await
        .assert_invalid(&["version"]);
    assert_eq!(lease.may(&app, maria).await, ["mark"]);
    mark().await.assert_redirect();
    assert_eq!(lease.state().await?, ("official".to_owned(), false));

    let two = json!({ "number": 2 });
    assert_eq!(
        logged(a, "version.approval_asked").await?,
        [(lease.draft, jose.id, two)]
    );
    assert_eq!(
        logged(a, "version.approved").await?,
        [
            (
                lease.draft,
                pia.id,
                json!({ "number": 2, "step": 1, "steps": 2 })
            ),
            (
                lease.draft,
                maria.id,
                json!({ "number": 2, "step": 2, "steps": 2 })
            ),
        ]
    );
    let marked = logged(a, "version.marked_official").await?;
    assert_eq!(marked.last().expect("it").2.get("unapproved"), None);
    assert!(logged(a, "version.approval_cancelled").await?.is_empty());

    // Approved is approved: the same Version comes back without asking.
    versions::withdraw(a, maria.id, lease.draft, "A typo", None).await?;
    mark().await.assert_redirect();
    Ok(())
}

#[laravel::test]
async fn a_manager_can_go_without_approval_with_a_reason(app: Application) -> laravel::Result<()> {
    let lease = lease().await?;
    let office = &lease.office;
    let (maria, jose, vera) = (&office.pair.both, &office.jose, &office.vera);
    let a = office.pair.a.company;
    fixtures::grant_person(a, office.contracts, vera.id, "view").await?;
    approvals::ask(a, jose.id, lease.draft).await?;
    let mark = async |user, reason: &str| {
        let body = json!({ "reason": reason });
        send(&app, office, user, &lease.at("official"), body).await
    };

    mark(maria, "   ").await.assert_invalid(&["reason"]);
    mark(jose, "Bidding closes today").await.assert_forbidden();
    assert_eq!(lease.state().await?.0, "draft");
    mark(maria, "Bidding closes today").await.assert_redirect();
    assert_eq!(lease.state().await?, ("official".to_owned(), true));

    let marked = logged(a, "version.marked_official").await?;
    assert_eq!(
        marked.last().expect("it").2,
        json!({ "number": 2, "old": "draft", "new": "official", "note": null,
                "unapproved": true, "reason": "Bidding closes today" })
    );
    assert_eq!(
        logged(a, "version.approval_cancelled").await?,
        [(lease.draft, maria.id, json!({ "number": 2 }))]
    );
    assert_eq!(lease.shown(&app, jose).await["unapproved"], json!(true));
    let uri = format!("/documents/{}", lease.document);
    let hers = prop(&app, office, vera, &uri, "versions").await;
    assert_eq!(hers["official"]["unapproved"], json!(true));
    assert!(waiting(&app, office, &office.pia).await.is_empty());

    // Superseded, it says nothing of it any more; the other is as it was
    // before the steps, and takes a reason too.
    send(
        &app,
        office,
        maria,
        &format!("/versions/{}/official", lease.official),
        json!({}),
    )
    .await
    .assert_invalid(&["reason"]);
    versions::mark_unapproved(a, maria.id, lease.official, None, "Wrong one").await?;
    assert_eq!(lease.shown(&app, jose).await["unapproved"], json!(false));

    // A reason nothing asks for is not kept, and flags nothing.
    approvals::set_steps(a, maria.id, lease.document_type, &[]).await?;
    mark(maria, "Bidding closes today").await.assert_redirect();
    let marked = logged(a, "version.marked_official").await?;
    assert_eq!(marked.last().expect("it").2.get("reason"), None);
    assert_eq!(lease.state().await?, ("official".to_owned(), false));
    Ok(())
}

#[laravel::test]
async fn rejecting_takes_a_reason_and_asking_again_starts_over(
    app: Application,
) -> laravel::Result<()> {
    let lease = lease().await?;
    let office = &lease.office;
    let (maria, jose, pia) = (&office.pair.both, &office.jose, &office.pia);
    let a = office.pair.a.company;
    approvals::ask(a, jose.id, lease.draft).await?;
    approvals::answer(a, pia.id, lease.draft, approvals::Answer::Approve).await?;
    let reject = async |user, reason: &str| {
        let body = json!({ "reason": reason });
        send(&app, office, user, &lease.at("approval/reject"), body).await
    };

    reject(maria, " ").await.assert_invalid(&["reason"]);
    reject(jose, "No").await.assert_forbidden();
    reject(maria, "Page 3 is missing").await.assert_redirect();
    let shown = lease.shown(&app, jose).await["approval"].clone();
    assert_eq!(shown["state"], json!("rejected"));
    assert_eq!(shown["reason"], json!("Page 3 is missing"));
    assert_eq!(shown["ended_by"]["name"], json!("Maria Santos"));
    assert_eq!(told(&app, office, jose).await, ["approval_rejected v2"]);
    assert_eq!(
        logged(a, "version.approval_rejected").await?,
        [(
            lease.draft,
            maria.id,
            json!({ "number": 2, "reason": "Page 3 is missing" })
        )]
    );
    reject(maria, "Again").await.assert_invalid(&["version"]);
    assert_eq!(
        lease.may(&app, maria).await,
        ["mark", "mark_unapproved", "ask"],
        "not approved"
    );

    approvals::ask(a, jose.id, lease.draft).await?;
    let shown = lease.shown(&app, jose).await["approval"].clone();
    assert_eq!(shown["state"], json!("open"));
    assert_eq!(shown["reason"], Value::Null);
    assert_eq!(shown["steps"][0]["by"], Value::Null, "from the first step");
    assert_eq!(waiting(&app, office, pia).await, ["Lease contract v2 1/2"]);
    assert!(waiting(&app, office, maria).await.is_empty());

    // Whoever asked stops it, or a manager; nobody else.
    let stop = async |user: &User| {
        app.delete(lease.at("approval"))
            .acting_as(user)
            .with_session(in_a(office))
            .await
    };
    stop(pia).await.assert_forbidden();
    stop(jose).await.assert_redirect();
    stop(jose).await.assert_invalid(&["version"]);
    assert!(told(&app, office, pia).await.is_empty(), "nothing to do");
    approvals::ask(a, jose.id, lease.draft).await?;
    stop(maria).await.assert_redirect();
    assert_eq!(logged(a, "version.approval_cancelled").await?.len(), 2);
    Ok(())
}

/// Being named in a step opens nothing, and nothing says that a Version waits
/// that the person cannot see.
#[laravel::test]
async fn a_step_gives_nobody_access(app: Application) -> laravel::Result<()> {
    let lease = lease().await?;
    let office = &lease.office;
    let (maria, jose, pia, vera) = (&office.pair.both, &office.jose, &office.pia, &office.vera);
    let a = office.pair.a.company;
    fixtures::grant_person(a, office.contracts, vera.id, "view").await?;

    // Someone who only views cannot see the Draft, so cannot approve it.
    let steps = async |who: &User| {
        approvals::set_steps(
            a,
            maria.id,
            lease.document_type,
            &[format!("person:{}", who.id)],
        )
        .await
    };
    let ask = async |user: &User| send(&app, office, user, &lease.at("approval"), json!({})).await;
    steps(vera).await?;
    ask(jose).await.assert_invalid(&["version"]);
    steps(jose).await?;
    ask(jose).await.assert_invalid(&["version"]);
    ask(vera).await.assert_forbidden();
    assert!(
        refused("folder:contribute")
            .await?
            .contains(&(Some(vera.id), Some(a)))
    );

    // A step whose person can see it no more waits, and says so.
    steps(pia).await?;
    ask(jose).await.assert_redirect();
    assert_eq!(waiting(&app, office, pia).await.len(), 1);
    let (contracts, staff) = (office.contracts, "Staff");
    db::query!(
        "DELETE FROM folder_grants g USING roles r
         WHERE g.folder_id = {contracts} AND r.id = g.role_id AND r.name = {staff}"
    )
    .delete()
    .await?;
    assert!(waiting(&app, office, pia).await.is_empty());
    assert!(told(&app, office, pia).await.is_empty());
    let approve = lease.at("approval/approve");
    send(&app, office, pia, &approve, json!({}))
        .await
        .assert_not_found();
    let shown = lease.shown(&app, maria).await["approval"].clone();
    assert_eq!(shown["stuck"], json!(true));

    // Nor does the page of someone with View say that anything waits.
    let uri = format!("/documents/{}", lease.document);
    let hers = prop(&app, office, vera, &uri, "versions").await;
    assert_eq!(hers.get("all"), None);
    assert_eq!(hers["official"].get("approval"), None);

    // In Trash it waits for nobody, and comes back as it was.
    fixtures::grant_person(a, contracts, pia.id, "contribute").await?;
    assert_eq!(waiting(&app, office, pia).await.len(), 1);
    trash_version(a, lease.draft, maria.id).await?;
    assert!(waiting(&app, office, pia).await.is_empty());
    assert!(told(&app, office, pia).await.is_empty());
    send(&app, office, pia, &approve, json!({}))
        .await
        .assert_not_found();
    versions::restore(a, maria.id, lease.draft).await?;
    assert_eq!(waiting(&app, office, pia).await.len(), 1);
    Ok(())
}

#[laravel::test]
async fn admins_keep_the_steps_of_a_type(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (maria, jose, pia) = (&office.pair.both, &office.jose, &office.pia);
    let (a, b) = (office.pair.a.company, office.pair.b.company);
    let contract = fixtures::preset_type(a, "contract").await?;
    let uri = format!("/document-types/{contract}/steps");
    let (admin, staff) = (role(a, "Admin").await?, role(a, "Staff").await?);
    let person = |user: &User| format!("person:{}", user.id);
    let save = async |user, steps: Vec<String>| {
        send(&app, &office, user, &uri, json!({ "steps": steps })).await
    };

    save(jose, vec![admin.clone()]).await.assert_forbidden();
    save(maria, vec![staff.clone(), person(pia), staff.clone()])
        .await
        .assert_redirect_to(format!("/document-types?type={contract}"));
    let page = async |name| prop(&app, &office, maria, "/document-types", name).await;
    let steps = page("steps").await[contract.to_string()].clone();
    assert_eq!(
        steps,
        json!([
            { "who": staff, "name": "Staff", "gone": false },
            { "who": person(pia), "name": "Pia Lim", "gone": false },
            { "who": staff, "name": "Staff", "gone": false },
        ])
    );
    let types = page("document_types").await;
    let needing: Vec<_> = types
        .as_array()
        .expect("types")
        .iter()
        .filter(|one| one["needs_approval"] == true)
        .map(|one| one["id"].clone())
        .collect();
    // And Waybill, which its look-alike has too.
    assert_eq!(needing.len(), 2);
    assert!(needing.contains(&json!(contract)));
    let offered = page("approvers").await;
    let people: Vec<_> = offered["people"]
        .as_array()
        .expect("people")
        .iter()
        .map(|one| one["name"].as_str().expect("name"))
        .collect();
    assert_eq!(
        people,
        ["Jose Reyes", "Maria Santos", "Pia Lim", "Vera Cruz"]
    );

    // Another company's role or person is not on the list, nor is nonsense.
    let theirs = User::with_email(office.pair.b.colleague_email)
        .await?
        .expect("their colleague");
    for wrong in [
        role(b, "Admin").await?,
        person(&theirs),
        format!("role:{}", str::ulid()),
        "Finance".to_owned(),
        "person:x".to_owned(),
    ] {
        save(maria, vec![wrong]).await.assert_invalid(&["steps"]);
    }
    save(maria, vec![person(pia), staff.clone(), person(pia)])
        .await
        .assert_invalid(&["steps"]);
    save(maria, vec![staff.clone(); 6])
        .await
        .assert_invalid(&["steps"]);
    save(maria, vec![staff.clone(); 5]).await.assert_redirect();
    save(maria, vec![staff.clone(); 5]).await.assert_redirect();
    let theirs = fixtures::preset_type(b, "contract").await?;
    let body = json!({ "steps": [admin] });
    send(
        &app,
        &office,
        maria,
        &format!("/document-types/{theirs}/steps"),
        body,
    )
    .await
    .assert_not_found();
    let log = logged(a, "document_type.approval_changed").await?;
    assert_eq!(log.len(), 2, "one for each change, none for the same again");
    assert_eq!(
        log[0],
        (
            contract,
            maria.id,
            json!({ "old": [], "new": [{ "role": "Staff" }, { "user_id": pia.id }, { "role": "Staff" }] })
        )
    );

    // Someone deactivated is not offered, and a step that names them says so.
    save(maria, vec![person(pia)]).await.assert_redirect();
    let (gone, by) = (pia.id, maria.id);
    db::query!(
        "UPDATE memberships SET deactivated_at = now(), deactivated_by = {by} WHERE company_id = {a} AND user_id = {gone}"
    )
    .update()
    .await?;
    let steps = page("steps").await[contract.to_string()].clone();
    assert_eq!(steps[0]["gone"], json!(true));
    save(maria, vec![staff, person(pia)])
        .await
        .assert_invalid(&["steps"]);
    Ok(())
}

#[laravel::test]
async fn a_role_that_approves_is_not_deleted(_app: Application) -> laravel::Result<()> {
    let lease = lease().await?;
    let office = &lease.office;
    let (a, maria) = (office.pair.a.company, office.pair.both.id);
    let finance = fixtures::role(a, "Finance", &["use"]).await?;
    let delete = async || {
        app::roles::delete(&app::testing::reentered(), a, maria, finance)
            .await
            .map_err(|error| error.to_string())
    };
    approvals::set_steps(a, maria, lease.document_type, &[format!("role:{finance}")]).await?;
    assert!(delete().await.unwrap_err().contains(app::roles::APPROVES));

    // One that waits keeps its steps, though the type has others now.
    db::query!("UPDATE memberships SET role_id = {finance} WHERE company_id = {a} AND user_id = (SELECT id FROM users WHERE name = 'Pia Lim')")
        .update()
        .await?;
    fixtures::grant_person(a, office.contracts, office.pia.id, "contribute").await?;
    approvals::ask(a, office.jose.id, lease.draft).await?;
    approvals::set_steps(a, maria, lease.document_type, &[]).await?;
    fixtures::grant_person(a, office.contracts, office.vera.id, "contribute").await?;
    db::query!("UPDATE memberships SET role_id = (SELECT id FROM roles WHERE company_id = {a} AND name = 'Staff') WHERE company_id = {a} AND role_id = {finance}")
        .update()
        .await?;
    assert!(delete().await.unwrap_err().contains(app::roles::APPROVES));
    approvals::cancel(a, maria, lease.draft).await?;
    assert_eq!(delete().await, Ok(()));
    let kept: Option<i64> = db::query!("SELECT count(*) FROM approval_steps WHERE role_id IS NULL AND user_id IS NULL AND company_id = {a}")
        .scalar()
        .await?;
    assert_eq!(kept, Some(1), "what was asked stays");
    Ok(())
}

/// A file of a type that needs approval is filed as a Draft, whatever was
/// asked for; the log says what was done.
#[laravel::test]
async fn such_a_file_is_filed_as_a_draft(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let maria = &office.pair.both;
    let a = office.pair.a.company;
    let invoice = fixtures::preset_type(a, "purchase_invoice").await?;
    approvals::set_steps(a, maria.id, invoice, &[role(a, "Staff").await?]).await?;
    let upload = office.pair.a.ready_upload;
    let document: Option<Ulid> = db::query!("SELECT document_id FROM uploads WHERE id = {upload}")
        .scalar()
        .await?;
    let document = document.expect("an Inbox item");
    let body = json!({
        "document_type": invoice, "file_as": "official", "title": "Meralco March 2026",
        "reference": "", "document_date": "", "folder": office.contracts, "paper_location": "",
    });
    send(
        &app,
        &office,
        maria,
        &format!("/inbox/{document}/file"),
        body,
    )
    .await
    .assert_redirect();
    let states = db::query!("SELECT state FROM version_states WHERE document_id = {document}")
        .select_as::<(String,)>()
        .await?;
    assert_eq!(states, [("draft".to_owned(),)]);
    let filed = logged(a, "document.filed").await?;
    assert_eq!(filed.last().expect("it").2["file_as"], json!("draft"));
    Ok(())
}

#[laravel::test]
async fn another_type_has_other_steps(app: Application) -> laravel::Result<()> {
    let lease = lease().await?;
    let office = &lease.office;
    let (maria, jose, pia) = (&office.pair.both, &office.jose, &office.pia);
    let a = office.pair.a.company;
    approvals::ask(a, jose.id, lease.draft).await?;
    let (page, contract) = (
        format!("/documents/{}", lease.document),
        fixtures::preset_type(a, "contract").await?,
    );
    let change = async |document_type: Ulid| {
        let held = prop(&app, office, maria, &page, "document").await;
        let body = json!({
            "document_type": document_type, "title": "Lease contract", "revision": held["revision"],
        });
        send(&app, office, maria, &format!("{page}/details"), body).await
    };
    change(contract).await.assert_redirect();
    assert_eq!(logged(a, "version.approval_cancelled").await?.len(), 1);
    assert!(waiting(&app, office, pia).await.is_empty());
    let shown = lease.shown(&app, maria).await;
    assert_eq!(shown["approval"], Value::Null, "of the type it had");
    assert_eq!(shown["can"]["mark_unapproved"], json!(false));

    // An approval for one type says nothing for another.
    approvals::set_steps(a, maria.id, contract, &[format!("person:{}", pia.id)]).await?;
    approvals::ask(a, jose.id, lease.draft).await?;
    approvals::answer(a, pia.id, lease.draft, approvals::Answer::Approve).await?;
    change(lease.document_type).await.assert_redirect();
    send(&app, office, maria, &lease.at("official"), json!({}))
        .await
        .assert_invalid(&["reason"]);
    change(contract).await.assert_redirect();
    send(&app, office, maria, &lease.at("official"), json!({}))
        .await
        .assert_redirect();
    Ok(())
}

fn refusal<T: std::fmt::Debug>(result: laravel::Result<T>, reason: &str) {
    let error = result.expect_err(reason).to_string();
    assert!(error.contains(reason), "{reason:?} is not in {error}");
}

/// What the app holds to, the database refuses too, as the app's own role.
#[laravel::test]
async fn the_database_holds_to_the_steps(_app: Application) -> laravel::Result<()> {
    let lease = lease().await?;
    let office = &lease.office;
    let (maria, jose, pia) = (office.pair.both.id, office.jose.id, office.pia.id);
    let (a, draft) = (office.pair.a.company, lease.draft);
    let official = async || {
        tenancy::within(a, async |tx| {
            db::query!(
                tx,
                "UPDATE version_states SET state = 'official' WHERE version_id = {draft}"
            )
            .update()
            .await
        })
        .await
    };
    let decide = async |position: i32, person: i64| {
        tenancy::within(a, async |tx| {
            db::query!(
                tx,
                "UPDATE approval_steps SET decided_by = {person}, decided_at = now()
                 WHERE position = {position} AND approval_id = (SELECT id FROM approvals WHERE version_id = {draft} AND state = 'open')"
            )
            .update()
            .await
        })
        .await
    };
    let end = async |state: &str| {
        tenancy::within(a, async |tx| {
            db::query!(
                tx,
                "UPDATE approvals SET state = {state}, ended_by = {maria}, ended_at = now()
                 WHERE id = (SELECT max(id) FROM approvals WHERE version_id = {draft})"
            )
            .update()
            .await
        })
        .await
    };
    refusal(
        official().await,
        "needs approval before a Version is Official",
    );
    approvals::ask(a, jose, draft).await?;
    refusal(decide(2, maria).await, "approved in turn");
    refusal(decide(1, jose).await, "not by whoever asked");
    refusal(end("approved").await, "every step has to approve first");
    assert_eq!(decide(1, pia).await?, 1);
    refusal(decide(1, maria).await, "stays approved");
    refusal(decide(2, pia).await, "approval_steps_nobody_twice");
    refusal(end("approved").await, "every step has to approve first");
    refusal(
        official().await,
        "needs approval before a Version is Official",
    );
    assert_eq!(decide(2, maria).await?, 1);
    assert_eq!(end("approved").await?, 1);
    refusal(end("cancelled").await, "stays as it ended");
    assert_eq!(official().await?, 1);

    // The flag never changes by itself.
    let flag = tenancy::within(a, async |tx| {
        db::query!(
            tx,
            "UPDATE version_states SET unapproved = true WHERE version_id = {draft}"
        )
        .update()
        .await
    })
    .await;
    refusal(flag, "is already official");
    Ok(())
}

/// Two companies with the same steps, and one that waits in each, for the
/// one person who works for both.
#[laravel::test]
async fn each_company_sees_its_own_alone(app: Application) -> laravel::Result<()> {
    let lease = lease().await?;
    let office = &lease.office;
    let maria = &office.pair.both;
    let b = &office.pair.b;
    let theirs = *b.versions.last().expect("their Draft");
    let of = type_of(*b.documents.last().expect("their lease")).await?;
    approvals::set_steps(b.company, maria.id, of, &[role(b.company, "Admin").await?]).await?;
    let colleague = User::with_email(b.colleague_email).await?.expect("theirs");
    approvals::ask(b.company, colleague.id, theirs).await?;

    assert!(waiting(&app, office, maria).await.is_empty());
    assert!(told(&app, office, maria).await.is_empty());
    let there = json!({ "company_id": b.company.to_string() });
    let page = app
        .get("/requests")
        .acting_as(maria)
        .with_session(there)
        .await;
    let hers = page.assert_inertia().prop("to_approve").cloned();
    assert_eq!(hers.expect("rows").as_array().map(Vec::len), Some(1));
    for what in ["approval/approve", "approval/reject", "approval"] {
        let body = json!({ "reason": "No" });
        send(
            &app,
            office,
            maria,
            &format!("/versions/{theirs}/{what}"),
            body,
        )
        .await
        .assert_not_found();
    }
    Ok(())
}
