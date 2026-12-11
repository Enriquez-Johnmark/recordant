//! W1.1 (F1.1, F1.13): our staff console. Staff create, suspend and
//! reactivate companies and see each one's size and members, and never
//! anything inside a document (D-095). Anyone else finds no console at all
//! (the route sweep in `tests/isolation.rs`).

use app::models::User;
use app::testing::{fixtures, look_alike};
use laravel::db;
use laravel::str::Ulid;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;

async fn staff() -> laravel::Result<User> {
    fixtures::staff("Sam Cruz", "sam@recordant.test").await
}

async fn find(email: &str) -> laravel::Result<User> {
    User::query()
        .filter(User::email.eq(email))
        .first()
        .await?
        .ok_or_else(|| laravel::Error::msg("no such user"))
}

/// The console page that follows `response`, with its flash message.
async fn console_after(app: &Application, sam: &User, response: &TestResponse) -> TestResponse {
    response.assert_redirect_to("/console");
    app.get("/console")
        .acting_as(sam)
        .with_cookies_from(response)
        .await
}

async fn company_by_slug(slug: &str) -> laravel::Result<Option<db::Row>> {
    db::query!("SELECT id, name, legal_name, tin, status FROM companies WHERE slug = {slug}")
        .select_one()
        .await
}

#[laravel::test]
async fn staff_sign_in_to_the_console(app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let sam = staff().await?;

    let signed_in = fixtures::sign_in(&app, &sam, fixtures::PASSWORD).await?;
    signed_in.assert_redirect_to("/console");

    app.get("/console")
        .with_cookies_from(&signed_in)
        .await
        .assert_ok()
        .assert_inertia()
        .component("console/Companies")
        .has_count("companies", 2)
        .equals("companies.0.name", pair.a.name)
        .equals("companies.0.members", 2)
        .equals("companies.0.stored_bytes", 20)
        .equals("companies.0.status", "active")
        .equals("auth.user.is_staff", true);

    // Company pages are not theirs: home sends them back to the console.
    app.get("/inbox")
        .with_cookies_from(&signed_in)
        .await
        .assert_redirect_to("/console");

    Ok(())
}

#[laravel::test]
async fn staff_create_a_company_with_its_preset_roles(app: Application) -> laravel::Result<()> {
    let sam = staff().await?;

    let created = app
        .post("/console/companies")
        .acting_as(&sam)
        .form([
            ("name", " Dela Cruz Trading "),
            ("legal_name", "Dela Cruz Trading Corporation"),
            ("tin", "123-456-789-000"),
        ])
        .await;
    console_after(&app, &sam, &created)
        .await
        .assert_inertia()
        .flash("status", "Dela Cruz Trading was created.")
        .equals("companies.0.tin", "123456789000");

    let row = company_by_slug("dela-cruz-trading")
        .await?
        .expect("the company exists");
    assert_eq!(row.try_get::<String>("name")?, "Dela Cruz Trading");
    assert_eq!(row.try_get::<String>("tin")?, "123456789000");
    assert_eq!(row.try_get::<String>("status")?, "active");
    let id = row.try_get::<Ulid>("id")?;
    let roles: Option<i64> = db::query!("SELECT count(*) FROM roles WHERE company_id = {id}")
        .scalar()
        .await?;
    assert_eq!(roles, Some(3));

    Ok(())
}

#[laravel::test]
async fn a_new_company_needs_valid_details(app: Application) -> laravel::Result<()> {
    let sam = staff().await?;
    fixtures::company("Acme", "acme").await?;

    let post = |fields: [(&'static str, &'static str); 3]| {
        app.post("/console/companies").acting_as(&sam).form(fields)
    };

    post([("name", "Acme"), ("legal_name", "Acme Inc."), ("tin", "")])
        .await
        .assert_invalid_messages(&[("name", "already exists")]);
    post([
        ("name", "Bravo"),
        ("legal_name", "Bravo Inc."),
        ("tin", "123-45"),
    ])
    .await
    .assert_invalid_messages(&[("tin", "9 digits")]);
    post([
        ("name", "Bravo"),
        ("legal_name", "Bravo Inc."),
        ("tin", "12345678x"),
    ])
    .await
    .assert_invalid_messages(&[("tin", "9 digits")]);
    post([("name", "Bravo"), ("legal_name", "   "), ("tin", "")])
        .await
        .assert_invalid(&["legal_name"]);
    post([("name", "—"), ("legal_name", "Dash Inc."), ("tin", "")])
        .await
        .assert_invalid_messages(&[("name", "letter or digit")]);

    let count: Option<i64> = db::query!("SELECT count(*) FROM companies")
        .scalar()
        .await?;
    assert_eq!(count, Some(1));

    Ok(())
}

#[laravel::test]
async fn staff_suspend_and_reactivate_a_company(app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let sam = staff().await?;
    let jose = find(pair.a.colleague_email).await?;
    let a = pair.a.company;
    // Signing in starts the ten minutes of a password re-entry, which
    // suspending needs (W1.9; `tests/reentry.rs` covers the refusals).
    let signed_in = fixtures::sign_in(&app, &sam, fixtures::PASSWORD).await?;

    let suspended = app
        .post(format!("/console/companies/{a}/suspend"))
        .with_cookies_from(&signed_in)
        .await;
    console_after(&app, &sam, &suspended)
        .await
        .assert_inertia()
        .equals("companies.0.status", "suspended")
        .flash(
            "status",
            "The company is suspended. Its people cannot sign in; its records are kept.",
        );
    assert!(
        fixtures::sign_in(&app, &jose, fixtures::PASSWORD)
            .await
            .is_err()
    );
    // Only that company: the other one is untouched.
    let b_status: Option<String> =
        db::query!("SELECT status FROM companies WHERE id = {pair.b.company}")
            .scalar()
            .await?;
    assert_eq!(b_status.as_deref(), Some("active"));

    app.post(format!("/console/companies/{a}/reactivate"))
        .acting_as(&sam)
        .await
        .assert_redirect_to("/console");
    fixtures::sign_in(&app, &jose, fixtures::PASSWORD).await?;

    // An unknown or malformed id is not found.
    app.post(format!(
        "/console/companies/{}/suspend",
        laravel::str::ulid()
    ))
    .with_cookies_from(&signed_in)
    .await
    .assert_not_found();
    app.post("/console/companies/not-a-ulid/suspend")
        .with_cookies_from(&signed_in)
        .await
        .assert_not_found();

    Ok(())
}

/// Everything in the look-alike companies that is document content or a
/// person's details: none of it may appear on any console page.
fn private_markers() -> Vec<String> {
    let mut markers: Vec<String> = [
        "Mayor's permit 2026",
        "Mayor\\u0027s permit",
        "Lease contract",
        "permit-2026.pdf",
        "aaaaaaaaaaaaaaaa",
        "application/pdf",
        "Maria Santos",
        "maria@bookkeeping.test",
        "Jose Reyes",
        "jose@delacruz",
    ]
    .iter()
    .map(|marker| (*marker).to_owned())
    .collect();
    markers.push("storage_key".to_owned());
    markers
}

#[track_caller]
fn shows_no_content(response: &TestResponse, what: &str) {
    let body = response.text();
    for marker in private_markers() {
        assert!(
            !body.contains(&marker),
            "{what} showed {marker:?}, which is document content or a person's details"
        );
    }
}

/// The acceptance test for D-095: walk every console route, from the
/// framework's own route table, and find no document content in any answer
/// or in the page that follows. A new console route fails here until it is
/// added to the walk.
#[laravel::test]
async fn no_console_route_shows_document_content(app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let sam = staff().await?;
    let a = pair.a.company;

    let routes: Vec<(String, String)> = app
        .routes()
        .iter()
        .filter(|route| route.uri.starts_with("/console"))
        .map(|route| {
            let methods: Vec<&str> = route
                .methods
                .iter()
                .map(String::as_str)
                .filter(|method| *method != "HEAD")
                .collect();
            (methods.join("|"), route.uri.clone())
        })
        .collect();
    assert_eq!(routes.len(), 4, "console routes changed: {routes:?}");

    for (method, uri) in &routes {
        let response = match (method.as_str(), uri.as_str()) {
            ("GET", "/console") => {
                let page = app.get("/console").acting_as(&sam).await;
                page.assert_ok();
                // The page does show the companies, so "no content" means something.
                page.assert_see(pair.a.name).assert_see(pair.b.name);
                page
            }
            ("POST", "/console/companies") => {
                app.post("/console/companies")
                    .acting_as(&sam)
                    .form([
                        ("name", "Bravo Builders"),
                        ("legal_name", "Bravo Builders Inc."),
                    ])
                    .await
            }
            (
                "POST",
                "/console/companies/{company}/suspend" | "/console/companies/{company}/reactivate",
            ) => {
                app.post(uri.replace("{company}", &a.to_string()))
                    .acting_as(&sam)
                    .await
            }
            _ => panic!("add {method} {uri} to the console walk"),
        };
        shows_no_content(&response, &format!("{method} {uri}"));
        let after = app.get("/console").acting_as(&sam).await;
        after.assert_ok();
        shows_no_content(&after, &format!("the console after {method} {uri}"));
    }

    Ok(())
}
