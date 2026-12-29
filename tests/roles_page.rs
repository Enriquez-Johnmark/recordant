//! W7.1 (D-165): the Roles page, over HTTP. What the rules are is
//! `tests/roles.rs`; here, who reaches them, with which re-entry, and what
//! the page shows. Company B is A's look-alike.

mod support;

use app::reentry::NEEDED;
use app::roles;
use app::testing::fixtures;
use laravel::db;
use laravel::str::Ulid;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::folders::{in_a, logged, office};

fn reentered(company: Ulid) -> Value {
    json!({
        "company_id": company.to_string(),
        "reentry.confirmed_at": laravel::now().timestamp().as_second(),
    })
}

async fn names(company: Ulid) -> laravel::Result<Vec<String>> {
    let rows = db::query!("SELECT name FROM roles WHERE company_id = {company} ORDER BY name")
        .select()
        .await?;
    rows.iter().map(|row| row.try_get("name")).collect()
}

#[laravel::test]
async fn an_admin_adds_changes_and_deletes_a_role(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let both = &office.pair.both;
    let clerk = json!({ "name": "Clerk", "abilities": ["download"] });

    // Each change needs a recent re-entry, and an admin.
    app.post("/roles")
        .acting_as(both)
        .with_session(in_a(&office))
        .json(clerk.clone())
        .await
        .assert_invalid_messages(&[("reentry", NEEDED)]);
    app.post("/roles")
        .acting_as(&office.jose)
        .with_session(reentered(a))
        .json(clerk.clone())
        .await
        .assert_forbidden();
    assert_eq!(names(a).await?, ["Admin", "Staff", "Viewer"]);

    app.post("/roles")
        .acting_as(both)
        .with_session(reentered(a))
        .json(clerk)
        .await
        .assert_redirect_to("/roles");
    let made = logged(a, "role.created").await?;
    let (clerk, by, detail) = &made[0];
    assert_eq!(*by, both.id);
    assert_eq!(
        *detail,
        json!({ "name": "Clerk", "abilities": ["use", "download"] })
    );

    let uri = format!("/roles/{clerk}");
    for request in [app.post(&uri), app.delete(&uri)] {
        request
            .acting_as(both)
            .with_session(in_a(&office))
            .json(json!({ "name": "Head", "abilities": ["admin"] }))
            .await
            .assert_invalid_messages(&[("reentry", NEEDED)]);
    }
    app.post(&uri)
        .acting_as(both)
        .with_session(reentered(a))
        .json(json!({ "name": "Archivist", "abilities": ["root"] }))
        .await
        .assert_invalid(&["abilities"]);
    app.post(&uri)
        .acting_as(both)
        .with_session(reentered(a))
        .json(json!({ "name": "Archivist" }))
        .await
        .assert_redirect_to("/roles");
    assert_eq!(names(a).await?, ["Admin", "Archivist", "Staff", "Viewer"]);

    app.delete(&uri)
        .acting_as(both)
        .with_session(reentered(a))
        .await
        .assert_redirect_to("/roles");
    assert_eq!(names(a).await?, ["Admin", "Staff", "Viewer"]);
    assert_eq!(names(office.pair.b.company).await?, names(a).await?);
    Ok(())
}

#[laravel::test]
async fn the_page_says_what_each_role_allows_and_who_has_it(
    app: Application,
) -> laravel::Result<()> {
    let _mail = laravel::mail::fake();
    let office = office().await?;
    let a = office.pair.a.company;
    let both = &office.pair.both;
    let proof = app::testing::reentered();
    app::members::deactivate(&proof, a, both.id, office.pia.id).await?;
    let clerk = fixtures::role(a, "Clerk", &["use", "export"]).await?;
    app::invitations::send(&proof, a, both, "ana@example.test", "Ana", clerk).await?;
    // The company may call its Viewer role what it likes: it stays third.
    let viewer: Option<Ulid> =
        db::query!("SELECT id FROM roles WHERE company_id = {a} AND name = 'Viewer'")
            .scalar()
            .await?;
    let viewer = viewer.expect("Viewer");
    let plain = app::abilities::Abilities::from_names(["use"])?;
    roles::change(&proof, a, both.id, viewer, "A guest", plain).await?;

    app.get("/roles")
        .acting_as(&office.jose)
        .with_session(in_a(&office))
        .await
        .assert_forbidden();
    let page = app
        .get("/roles")
        .acting_as(both)
        .with_session(in_a(&office))
        .await;
    let rows = page.assert_inertia().prop("roles").cloned();
    let rows = rows.expect("roles");
    let rows: Vec<Value> = rows
        .as_array()
        .expect("a list")
        .iter()
        .map(|role| {
            json!([
                role["name"],
                role["preset"],
                role["abilities"],
                role["members"],
                role["deactivated"],
                role["invitations"],
            ])
        })
        .collect();
    assert_eq!(
        rows,
        [
            json!([
                "Admin",
                "admin",
                [
                    "use",
                    "download",
                    "export",
                    "admin",
                    "inbox_review",
                    "connect"
                ],
                1,
                0,
                0
            ]),
            json!(["Staff", "staff", ["use", "download"], 1, 1, 0]),
            json!(["A guest", "viewer", ["use"], 1, 0, 0]),
            json!(["Clerk", null, ["use", "export"], 0, 0, 1]),
        ]
    );
    Ok(())
}
