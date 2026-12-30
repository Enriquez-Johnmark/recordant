//! W2.10 (D-155, F2.13): moving Documents and single Versions to Trash and
//! back, through the app's routes, in a look-alike pair of companies. Who
//! may (Manage; Contribute only for a Draft they added), what is refused and
//! how, that a trashed item is a 404 everywhere but the Trash page, that it
//! comes back as it was, the entries and who reads them, and what the Trash
//! page lists for whom. Permanent delete is in `tests/permanent_delete.rs`.

mod support;

use app::document_list::{self, Filter, Order};
use app::testing::fixtures;
use app::versions::{LAST_STAYS, OFFICIAL_STAYS};
use app::{abilities, access, activity, folders};
use laravel::db;
use laravel::str::Ulid;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::folders::{Office, in_a, logged, office, refused};
use support::trash::{filed, lease, trash_document, trash_version, whole};

/// Post to `uri` as `person`, working in company A.
async fn post(
    app: &Application,
    office: &Office,
    person: &app::models::User,
    uri: String,
) -> laravel::testing::TestResponse {
    app.post(uri)
        .acting_as(person)
        .with_session(in_a(office))
        .form([("note", "")])
        .await
}

/// What the Trash page lists for `person` in company A.
async fn listed(app: &Application, office: &Office, person: &app::models::User) -> Value {
    let page = app
        .get("/trash")
        .acting_as(person)
        .with_session(in_a(office))
        .await;
    page.assert_ok();
    let page = page.assert_inertia();
    page.component("trash/Index");
    page.prop("items").cloned().unwrap_or(Value::Null)
}

/// The (kind, id) of each item listed.
fn ids(items: &Value) -> Vec<(String, String)> {
    items
        .as_array()
        .expect("items")
        .iter()
        .map(|item| {
            (
                item["kind"].as_str().expect("a kind").to_owned(),
                item["id"].as_str().expect("an id").to_owned(),
            )
        })
        .collect()
}

#[laravel::test]
async fn a_document_goes_to_trash_whole_and_comes_back_as_it_was(
    app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let (document, _, v2) = lease(&office);
    fixtures::grant_person(a, office.contracts, office.pia.id, "manage").await?;
    // One Version went to Trash alone before.
    trash_version(a, v2, office.pair.both.id).await?;
    let before = whole(document).await?;
    let back = format!("/folders?folder={}", office.contracts);

    // No password is asked for, with an Official Version or not.
    post(
        &app,
        &office,
        &office.pia,
        format!("/documents/{document}/trash"),
    )
    .await
    .assert_redirect_to(&back);
    app.assert_database_has(
        "documents",
        json!({ "id": document.to_string(), "status": "filed", "trashed_by": office.pia.id, "folder_id": office.contracts.to_string() }),
    )
    .await;
    // A second time it is not there to move.
    post(
        &app,
        &office,
        &office.pia,
        format!("/documents/{document}/trash"),
    )
    .await
    .assert_not_found();

    post(
        &app,
        &office,
        &office.pia,
        format!("/trash/documents/{document}/restore"),
    )
    .await
    .assert_redirect_to("/trash");
    // Its details, Versions and states as they were; the Version that went
    // to Trash alone is still there.
    assert_eq!(whole(document).await?, before);
    post(
        &app,
        &office,
        &office.pia,
        format!("/trash/documents/{document}/restore"),
    )
    .await
    .assert_not_found();

    for action in ["document.trashed", "document.restored"] {
        app.assert_database_has(
            "activity_log",
            json!({ "company_id": a.to_string(), "action": action, "subject_type": "document",
                    "subject_id": document.to_string(), "actor_id": office.pia.id }),
        )
        .await;
    }
    Ok(())
}

#[laravel::test]
async fn a_version_goes_to_trash_and_comes_back_in_its_state(
    app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let (document, v1, v2) = lease(&office);
    fixtures::grant_person(a, office.contracts, office.pia.id, "manage").await?;
    // Version 1 is Superseded, Version 2 Official.
    fixtures::state(a, v2, "official").await?;
    let before = whole(document).await?;

    // The Official stays, and the refusal says what to do.
    app.post(format!("/versions/{v2}/trash"))
        .acting_as(&office.pia)
        .with_session(in_a(&office))
        .form([("note", "")])
        .await
        .assert_invalid_messages(&[("version", OFFICIAL_STAYS)]);
    assert_eq!(whole(document).await?, before);

    post(&app, &office, &office.pia, format!("/versions/{v1}/trash"))
        .await
        .assert_redirect_to(format!("/documents/{document}"));
    assert_ne!(whole(document).await?, before);
    post(
        &app,
        &office,
        &office.pia,
        format!("/trash/versions/{v1}/restore"),
    )
    .await
    .assert_redirect_to("/trash");
    assert_eq!(whole(document).await?, before);
    for action in ["version.trashed", "version.restored"] {
        assert_eq!(
            logged(a, action).await?,
            vec![(v1, office.pia.id, json!({ "number": 1 }))],
            "{action}"
        );
    }

    // The last Version outside Trash stays too.
    let deed = filed(a, office.contracts, "Deed of sale", office.pia.id).await?;
    let only: Option<Ulid> = db::query!("SELECT id FROM versions WHERE document_id = {deed}")
        .scalar()
        .await?;
    let only = only.expect("its Version");
    app.post(format!("/versions/{only}/trash"))
        .acting_as(&office.pia)
        .with_session(in_a(&office))
        .form([("note", "")])
        .await
        .assert_invalid_messages(&[("version", LAST_STAYS)]);
    Ok(())
}

#[laravel::test]
async fn contribute_covers_only_a_draft_they_added(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let (document, _, marias_draft) = lease(&office);
    // Pia contributes on Contracts, as Staff; Vera gets View there.
    fixtures::grant_person(a, office.contracts, office.vera.id, "view").await?;
    let pias_draft = fixtures::version(a, document, office.pia.id).await?;

    post(
        &app,
        &office,
        &office.pia,
        format!("/versions/{pias_draft}/trash"),
    )
    .await
    .assert_redirect();
    // Someone else's Draft, and the whole Document, need Manage.
    for uri in [
        format!("/versions/{marias_draft}/trash"),
        format!("/documents/{document}/trash"),
    ] {
        post(&app, &office, &office.pia, uri)
            .await
            .assert_forbidden();
    }
    assert_eq!(
        refused("folder:manage").await?,
        vec![(Some(office.pia.id), Some(a)); 2]
    );
    // View does neither, even for a Version they added.
    let veras_draft = fixtures::version(a, document, office.vera.id).await?;
    post(
        &app,
        &office,
        &office.vera,
        format!("/versions/{veras_draft}/trash"),
    )
    .await
    .assert_forbidden();
    post(
        &app,
        &office,
        &office.vera,
        format!("/trash/versions/{pias_draft}/restore"),
    )
    .await
    .assert_forbidden();

    // Restoring follows the same rule.
    trash_version(a, marias_draft, office.pair.both.id).await?;
    post(
        &app,
        &office,
        &office.pia,
        format!("/trash/versions/{marias_draft}/restore"),
    )
    .await
    .assert_forbidden();
    post(
        &app,
        &office,
        &office.pia,
        format!("/trash/versions/{pias_draft}/restore"),
    )
    .await
    .assert_redirect_to("/trash");
    // Their own, once it is no longer a Draft, needs Manage.
    fixtures::state(a, pias_draft, "official").await?;
    fixtures::state(a, pias_draft, "withdrawn").await?;
    post(
        &app,
        &office,
        &office.pia,
        format!("/versions/{pias_draft}/trash"),
    )
    .await
    .assert_forbidden();
    Ok(())
}

#[laravel::test]
async fn a_trashed_item_is_a_404_everywhere_else(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let maria = &office.pair.both;
    let (document, v1, v2) = lease(&office);
    let folder = [("folder", office.general.to_string())];
    let mark = async |version: Ulid, how: &str| {
        app.post(format!("/versions/{version}/{how}"))
            .acting_as(maria)
            .with_session(in_a(&office))
            .form([("reason", "Signed in error")])
            .await
    };
    let in_the_list = async || -> laravel::Result<i64> {
        access::within(a, maria.id, async |tx, gate| {
            let (filter, order) = (Filter::default(), Order::default());
            document_list::page(tx, gate, office.contracts, &filter, order, 1).await
        })
        .await
        .map(|page| page.total)
    };
    let count = async || -> laravel::Result<i64> {
        let page = app
            .get("/folders")
            .acting_as(maria)
            .with_session(in_a(&office))
            .await;
        let page = page.assert_inertia();
        Ok(page
            .prop("folders")
            .and_then(Value::as_array)
            .expect("folders")
            .iter()
            .find(|f| f["id"] == office.contracts.to_string())
            .expect("Contracts")["documents"]
            .as_i64()
            .expect("a count"))
    };
    assert_eq!(count().await?, 1);
    assert_eq!(in_the_list().await?, 1);

    // A trashed Version cannot be marked Official, nor trashed again.
    trash_version(a, v2, maria.id).await?;
    mark(v2, "official").await.assert_not_found();
    mark(v2, "trash").await.assert_not_found();

    trash_document(a, document, maria.id).await?;
    mark(v1, "withdraw").await.assert_not_found();
    mark(v1, "official").await.assert_not_found();
    mark(v1, "trash").await.assert_not_found();
    app.post(format!("/documents/{document}/move"))
        .acting_as(maria)
        .with_session(in_a(&office))
        .form(folder)
        .await
        .assert_not_found();
    // Its Version comes back with it, never alone.
    post(
        &app,
        &office,
        maria,
        format!("/trash/versions/{v2}/restore"),
    )
    .await
    .assert_not_found();

    // Neither its details nor the Folder's list give it (W2.5).
    let contract = fixtures::preset_type(a, "contract").await?;
    app.post(format!("/documents/{document}/details"))
        .acting_as(maria)
        .with_session(in_a(&office))
        .form([
            ("revision", "0".to_owned()),
            ("title", "Taken over".to_owned()),
            ("document_type", contract.to_string()),
        ])
        .await
        .assert_not_found();
    assert_eq!(in_the_list().await?, 0);

    // It is not counted, but its Folder is not empty.
    assert_eq!(count().await?, 0);
    app.delete(format!("/folders/{}", office.contracts))
        .acting_as(maria)
        .with_session(in_a(&office))
        .await
        .assert_invalid_messages(&[("folder", folders::NOT_EMPTY)]);
    let deeds = fixtures::folder(a, None, "Deeds", false).await?;
    let deed = filed(a, deeds, "Deed of sale", maria.id).await?;
    trash_document(a, deed, maria.id).await?;
    app.delete(format!("/folders/{deeds}"))
        .acting_as(maria)
        .with_session(in_a(&office))
        .await
        .assert_invalid_messages(&[("folder", folders::NOT_EMPTY)]);
    Ok(())
}

/// Another company's items are a 404 to someone who is an admin in both, in
/// Trash or not; so is a Folder the person cannot open.
#[laravel::test]
async fn another_companys_trash_is_not_there(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, b) = (office.pair.a.company, office.pair.b.company);
    let maria = &office.pair.both;
    let theirs = *office.pair.b.documents.last().expect("B's Lease");
    let their_v2 = *office.pair.b.versions.last().expect("B's Draft");

    post(&app, &office, maria, format!("/documents/{theirs}/trash"))
        .await
        .assert_not_found();
    post(&app, &office, maria, format!("/versions/{their_v2}/trash"))
        .await
        .assert_not_found();
    trash_version(b, their_v2, maria.id).await?;
    let their_deed = filed(b, office.pair.b.folders[1], "Deed of sale", maria.id).await?;
    trash_document(b, their_deed, maria.id).await?;
    let before = (whole(theirs).await?, whole(their_deed).await?);
    post(
        &app,
        &office,
        maria,
        format!("/trash/versions/{their_v2}/restore"),
    )
    .await
    .assert_not_found();
    post(
        &app,
        &office,
        maria,
        format!("/trash/documents/{their_deed}/restore"),
    )
    .await
    .assert_not_found();
    assert_eq!((whole(theirs).await?, whole(their_deed).await?), before);

    // In A: the admin has no grant on Personnel, a Confidential folder.
    let contract = filed(a, office.personnel, "Employment contract", office.jose.id).await?;
    post(&app, &office, maria, format!("/documents/{contract}/trash"))
        .await
        .assert_not_found();
    trash_document(a, contract, office.jose.id).await?;
    post(
        &app,
        &office,
        maria,
        format!("/trash/documents/{contract}/restore"),
    )
    .await
    .assert_not_found();
    // B's items in Trash are not on A's page, and neither is that one.
    assert_eq!(listed(&app, &office, maria).await, json!([]));
    post(
        &app,
        &office,
        &office.jose,
        format!("/trash/documents/{contract}/restore"),
    )
    .await
    .assert_redirect_to("/trash");
    Ok(())
}

#[laravel::test]
async fn the_page_lists_what_the_person_may_restore(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let maria = &office.pair.both;
    let (document, _, marias_draft) = lease(&office);

    // The same page for someone who may see nothing in it as for an empty
    // Trash.
    let empty = app::testing::same_text(
        &app.get("/trash")
            .acting_as(&office.vera)
            .with_session(in_a(&office))
            .await,
    );
    let salary = filed(a, office.payroll, "Salary table", office.jose.id).await?;
    trash_document(a, salary, office.jose.id).await?;
    let unseen = app::testing::same_text(
        &app.get("/trash")
            .acting_as(&office.vera)
            .with_session(in_a(&office))
            .await,
    );
    assert_eq!(empty, unseen, "Vera's page tells her something is there");

    let pias_draft = fixtures::version(a, document, office.pia.id).await?;
    trash_version(a, marias_draft, maria.id).await?;
    trash_version(a, pias_draft, office.pia.id).await?;
    let version = |id: Ulid| ("version".to_owned(), id.to_string());
    let whole_one = |id: Ulid| ("document".to_owned(), id.to_string());

    // Latest first: an admin manages both Folders and may delete each item.
    let items = listed(&app, &office, maria).await;
    assert_eq!(
        ids(&items),
        [
            version(pias_draft),
            version(marias_draft),
            whole_one(salary)
        ]
    );
    assert_eq!(items[0]["title"], "Lease contract");
    assert_eq!(items[0]["number"], 3);
    assert_eq!(items[0]["folder"], "Contracts");
    assert_eq!(items[0]["by"], "Pia Lim");
    assert_eq!(items[2]["folder"], "Contracts › Payroll");
    assert_eq!(items[2]["number"], Value::Null);
    assert!(
        items
            .as_array()
            .expect("items")
            .iter()
            // None of them came out of a scan that would go too (W14.4).
            .all(|item| item["can_delete"] == true && item["scan_goes"] == false)
    );

    // Jose manages Payroll and contributes on Contracts; he deletes nothing.
    let items = listed(&app, &office, &office.jose).await;
    assert_eq!(ids(&items), [whole_one(salary)]);
    assert_eq!(items[0]["can_delete"], false);
    // Pia contributes on Contracts: the Draft she added, not Maria's.
    let items = listed(&app, &office, &office.pia).await;
    assert_eq!(ids(&items), [version(pias_draft)]);

    // Once the whole Document is in Trash, its Versions are not listed.
    trash_document(a, document, maria.id).await?;
    let items = listed(&app, &office, maria).await;
    assert_eq!(ids(&items), [whole_one(document), whole_one(salary)]);
    assert_eq!(listed(&app, &office, &office.pia).await, json!([]));
    Ok(())
}

/// A trashed Document's entries stay readable by Folder level: changes from
/// Contribute up, as before (D-151).
#[laravel::test]
async fn a_trashed_documents_entries_stay_readable(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let maria = &office.pair.both;
    let (document, _, v2) = lease(&office);
    fixtures::grant_person(a, office.contracts, office.vera.id, "view").await?;
    post(&app, &office, maria, format!("/versions/{v2}/trash"))
        .await
        .assert_redirect();
    post(&app, &office, maria, format!("/documents/{document}/trash"))
        .await
        .assert_redirect();

    let seen = async |person: i64| -> laravel::Result<Vec<String>> {
        let held = abilities::of(a, person).await?;
        Ok(activity::entries(a, person, held, 100)
            .await?
            .into_iter()
            .map(|entry| entry.action)
            .collect())
    };
    assert_eq!(
        seen(office.pia.id).await?,
        ["document.trashed", "version.trashed"]
    );
    assert_eq!(
        seen(maria.id).await?,
        ["document.trashed", "version.trashed"]
    );
    assert_eq!(seen(office.vera.id).await?, Vec::<String>::new());
    Ok(())
}
