//! W2.7 (D-151): the Folders page shows each person the Folders they can
//! open, at their level, and nothing that hints at the others. Creating,
//! renaming and deleting a Folder follow the person's level there, and each
//! is in the Activity log. Two look-alike companies throughout: company B's
//! Folders never reach company A's page (the route sweep checks every id).

mod support;

use app::access::Level;
use app::folders::{NAME_TAKEN, NOT_EMPTY};
use app::models::User;
use app::testing::fixtures;
use laravel::db;
use laravel::str::Ulid;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::folders::{Office, folder_named, in_a, logged, office, refused};

/// The Folders page's props for `user`, with `query` (`""` or `?folder=…`),
/// on the Access and settings tab, which has everything but the Documents.
async fn page(app: &Application, office: &Office, user: &User, query: &str) -> Value {
    let join = if query.is_empty() { '?' } else { '&' };
    let page = app
        .get(format!("/folders{query}{join}tab=access"))
        .acting_as(user)
        .with_session(in_a(office))
        .await;
    page.assert_ok();
    let inertia = page.assert_inertia();
    inertia.component("folders/Index");
    json!({
        "folders": inertia.prop("folders").cloned().unwrap_or(Value::Null),
        "selected": inertia.prop("selected").cloned().unwrap_or(Value::Null),
        "access": inertia.prop("access").cloned().unwrap_or(Value::Null),
        "can_create_top_level": inertia.prop("can_create_top_level").cloned().unwrap_or(Value::Null),
    })
}

/// Each Folder seen, as (path, level, filed Documents).
fn seen(props: &Value) -> Vec<(String, String, i64)> {
    props["folders"]
        .as_array()
        .map(|folders| {
            folders
                .iter()
                .map(|f| {
                    (
                        f["path"].as_str().unwrap_or_default().to_owned(),
                        f["level"].as_str().unwrap_or_default().to_owned(),
                        f["documents"].as_i64().unwrap_or(-1),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

fn row(path: &str, level: &str, documents: i64) -> (String, String, i64) {
    (path.to_owned(), level.to_owned(), documents)
}

#[laravel::test]
async fn each_person_sees_the_folders_they_can_open(app: Application) -> laravel::Result<()> {
    let office = office().await?;

    // A Viewer opens General only: the preset grants them View there.
    let vera = page(&app, &office, &office.vera, "").await;
    assert_eq!(seen(&vera), vec![row("General", "view", 0)]);
    assert_eq!(vera["access"], Value::Null);
    assert_eq!(vera["can_create_top_level"], json!(false));
    // Asking for a Folder they cannot open shows what they could anyway.
    let asked = page(
        &app,
        &office,
        &office.vera,
        &format!("?folder={}", office.contracts),
    )
    .await;
    assert_eq!(asked["selected"], json!(office.general));
    assert_eq!(seen(&asked), vec![row("General", "view", 0)]);

    // Staff contribute to Contracts; Jose also manages Payroll, a
    // Restricted Folder inside it, and sees who may open it.
    let jose = page(
        &app,
        &office,
        &office.jose,
        &format!("?folder={}", office.payroll),
    )
    .await;
    assert_eq!(
        seen(&jose),
        vec![
            row("Contracts", "contribute", 1),
            row("Contracts › Payroll", "manage", 0),
            row("General", "contribute", 0),
            row("Personnel", "manage", 0),
        ]
    );
    assert_eq!(jose["access"]["list_id"], json!(office.payroll));
    assert_eq!(
        jose["access"]["grants"],
        json!([{
            "id": office.pair.a.grants[1],
            "grantee": format!("person:{}", office.jose.id),
            "kind": "person",
            "name": "Jose Reyes",
            "email": office.pair.a.colleague_email,
            "deactivated": false,
            "level": "manage",
        }])
    );
    // Contracts they only contribute to: no list of who may open it.
    let contracts = page(
        &app,
        &office,
        &office.jose,
        &format!("?folder={}", office.contracts),
    )
    .await;
    assert_eq!(contracts["selected"], json!(office.contracts));
    assert_eq!(contracts["access"], Value::Null);

    // Pia, Staff too, does not follow Contracts into the Restricted Payroll.
    let pia = page(&app, &office, &office.pia, "").await;
    assert_eq!(
        seen(&pia),
        vec![
            row("Contracts", "contribute", 1),
            row("General", "contribute", 0),
        ]
    );

    // Given Payroll only, Vera sees it at the top: nothing of Contracts.
    fixtures::grant_person(
        office.pair.a.company,
        office.payroll,
        office.vera.id,
        "view",
    )
    .await?;
    let vera = page(&app, &office, &office.vera, "").await;
    assert_eq!(
        seen(&vera),
        vec![row("General", "view", 0), row("Payroll", "view", 0)]
    );
    let payroll = &vera["folders"][1];
    assert_eq!(payroll["parent_id"], Value::Null);
    assert!(!vera.to_string().contains("Contracts"));

    // An admin manages everything and may create at the top.
    let maria = page(&app, &office, &office.pair.both, "").await;
    assert_eq!(
        seen(&maria),
        vec![
            row("Contracts", "manage", 1),
            row("Contracts › Payroll", "manage", 0),
            row("General", "manage", 0),
        ]
    );
    assert_eq!(maria["can_create_top_level"], json!(true));
    Ok(())
}

#[laravel::test]
async fn a_folder_inside_follows_the_one_above_unless_restricted(
    app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    fixtures::folder(a, Some(office.contracts), "Leases", false).await?;

    // Leases follows Contracts: Pia contributes there as Staff.
    assert!(
        seen(&page(&app, &office, &office.pia, "").await).contains(&row(
            "Contracts › Leases",
            "contribute",
            0
        ))
    );
    // Restricted, Payroll does not; a grant on Contracts changes nothing there.
    fixtures::grant_person(a, office.contracts, office.pia.id, "manage").await?;
    let pia = seen(&page(&app, &office, &office.pia, "").await);
    assert!(pia.contains(&row("Contracts › Leases", "manage", 0)));
    assert!(!pia.iter().any(|(path, _, _)| path.contains("Payroll")));
    Ok(())
}

/// The words people choose a level by, on every screen and in the log.
#[laravel::test]
fn each_level_has_its_word(_app: Application) {
    assert_eq!(
        Level::ALL.map(Level::label),
        ["View", "Contribute", "Manage"]
    );
}

#[laravel::test]
async fn creating_a_folder_needs_admin_at_the_top_and_manage_inside(
    app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;

    // Only an admin creates at the top.
    app.post("/folders")
        .acting_as(&office.jose)
        .with_session(in_a(&office))
        .form([("name", "Taxes")])
        .await
        .assert_forbidden();
    assert_eq!(
        refused("ability:admin").await?,
        vec![(Some(office.jose.id), Some(a))]
    );

    // Inside, it takes Manage: Contribute is refused, and logged.
    let told = app
        .post(format!("/folders/{}/folders", office.contracts))
        .acting_as(&office.jose)
        .with_session(in_a(&office))
        .form([("name", "Leases")])
        .await;
    told.assert_forbidden();
    assert!(
        told.text()
            .contains("Only people who manage this Folder can do this.")
    );
    assert_eq!(
        refused("folder:manage").await?,
        vec![(Some(office.jose.id), Some(a))]
    );
    // A Folder they cannot open is not there at all.
    app.post(format!("/folders/{}/folders", office.contracts))
        .acting_as(&office.vera)
        .with_session(in_a(&office))
        .form([("name", "Leases")])
        .await
        .assert_not_found();
    assert_eq!(folder_named(a, "Leases").await?, None);

    // Managing Payroll, Jose creates inside it.
    let created = app
        .post(format!("/folders/{}/folders", office.payroll))
        .acting_as(&office.jose)
        .with_session(in_a(&office))
        .form([("name", "  2026 payslips ")])
        .await;
    let id = folder_named(a, "2026 payslips")
        .await?
        .expect("the new Folder");
    created.assert_redirect_to(format!("/folders?folder={id}&tab=access"));
    app.assert_database_has(
        "folders",
        json!({ "id": id, "parent_id": office.payroll, "acl_folder_id": office.payroll, "created_by": office.jose.id }),
    )
    .await;
    assert_eq!(
        logged(a, "folder.created").await?,
        vec![(
            id,
            office.jose.id,
            json!({ "parent_id": office.payroll, "name": "2026 payslips" })
        )]
    );

    // A name already used beside it, whatever its case, is refused.
    app.post(format!("/folders/{}/folders", office.payroll))
        .acting_as(&office.jose)
        .with_session(in_a(&office))
        .from("/folders")
        .form([("name", "2026 PAYSLIPS")])
        .await
        .assert_invalid_messages(&[("name", NAME_TAKEN)]);
    app.post("/folders")
        .acting_as(&office.pair.both)
        .with_session(in_a(&office))
        .from("/folders")
        .form([("name", "contracts")])
        .await
        .assert_invalid_messages(&[("name", NAME_TAKEN)]);

    // An admin's top-level Folder has its own, empty list.
    app.post("/folders")
        .acting_as(&office.pair.both)
        .with_session(in_a(&office))
        .form([("name", "Payroll")])
        .await
        .assert_redirect();
    let taxes: Option<Ulid> = db::query!(
        "SELECT id FROM folders WHERE company_id = {a} AND parent_id IS NULL AND name = 'Payroll'"
    )
    .scalar()
    .await?;
    let taxes = taxes.expect("a top-level Payroll");
    app.assert_database_has(
        "folders",
        json!({ "id": taxes, "parent_id": null, "acl_folder_id": taxes }),
    )
    .await;
    app.assert_database_missing("folder_grants", json!({ "folder_id": taxes }))
        .await;
    // Nothing of this reached company B.
    assert_eq!(
        folder_named(office.pair.b.company, "2026 payslips").await?,
        None
    );
    Ok(())
}

#[laravel::test]
async fn a_folder_is_not_renamed_to_what_another_beside_it_is_called(
    app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    app.post(format!("/folders/{}/rename", office.contracts))
        .acting_as(&office.pair.both)
        .with_session(in_a(&office))
        .from("/folders")
        .form([("name", "PERSONNEL")])
        .await
        .assert_invalid_messages(&[("name", NAME_TAKEN)]);
    assert_eq!(
        logged(office.pair.a.company, "folder.renamed").await?,
        vec![]
    );
    Ok(())
}

#[laravel::test]
async fn renaming_and_deleting_need_manage(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;

    app.post(format!("/folders/{}/rename", office.contracts))
        .acting_as(&office.jose)
        .with_session(in_a(&office))
        .form([("name", "Agreements")])
        .await
        .assert_forbidden();
    app.post(format!("/folders/{}/rename", office.payroll))
        .acting_as(&office.jose)
        .with_session(in_a(&office))
        .form([("name", "Payroll 2026")])
        .await
        .assert_redirect_to(format!("/folders?folder={}&tab=access", office.payroll));
    app.post(format!("/folders/{}/rename", office.payroll))
        .acting_as(&office.jose)
        .with_session(in_a(&office))
        .form([("name", "Payroll 2026")])
        .await
        .assert_redirect();
    // The second, unchanged, is not logged again.
    assert_eq!(
        logged(a, "folder.renamed").await?,
        vec![(
            office.payroll,
            office.jose.id,
            json!({ "old": "Payroll", "new": "Payroll 2026" })
        )]
    );
    // B's look-alike Payroll keeps its name.
    assert!(
        folder_named(office.pair.b.company, "Payroll")
            .await?
            .is_some()
    );

    // Contracts holds Payroll and a Document: it stays.
    app.delete(format!("/folders/{}", office.contracts))
        .acting_as(&office.pair.both)
        .with_session(in_a(&office))
        .from("/folders")
        .await
        .assert_invalid_messages(&[("folder", NOT_EMPTY)]);
    app.assert_database_has("folders", json!({ "id": office.contracts }))
        .await;
    // Holding only a Document is not empty either.
    let leases = fixtures::folder(a, None, "Leases", false).await?;
    let lease = fixtures::document(a, "Lease 2026", office.jose.id).await?;
    fixtures::file(a, lease, leases).await?;
    app.delete(format!("/folders/{leases}"))
        .acting_as(&office.pair.both)
        .with_session(in_a(&office))
        .from("/folders")
        .await
        .assert_invalid_messages(&[("folder", NOT_EMPTY)]);

    // Payroll is empty: Jose, who manages it, deletes it, and its grants go too.
    app.delete(format!("/folders/{}", office.payroll))
        .acting_as(&office.vera)
        .with_session(in_a(&office))
        .await
        .assert_not_found();
    app.delete(format!("/folders/{}", office.payroll))
        .acting_as(&office.jose)
        .with_session(in_a(&office))
        .await
        .assert_redirect_to("/folders");
    app.assert_database_missing("folders", json!({ "id": office.payroll }))
        .await;
    app.assert_database_missing("folder_grants", json!({ "folder_id": office.payroll }))
        .await;
    assert_eq!(
        logged(a, "folder.deleted").await?,
        vec![(
            office.payroll,
            office.jose.id,
            json!({ "name": "Payroll 2026", "confidential": false })
        )]
    );
    Ok(())
}
