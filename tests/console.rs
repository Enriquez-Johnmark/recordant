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
use serde_json::json;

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
        .equals("companies.0.stored_bytes", 40)
        .equals("companies.0.status", "active")
        .equals("auth.user.is_staff", true);

    // A company's page is not there for them (W9.1).
    app.get("/inbox")
        .with_cookies_from(&signed_in)
        .await
        .assert_not_found();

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

/// D-264: our staff correct a company's own record, with their password and a
/// reason. Its log says what changed and why, as done by Recordant; ours says
/// who of us it was.
#[laravel::test]
async fn staff_correct_a_companys_record(app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let (a, b) = (pair.a.company, pair.b.company);
    let sam = staff().await?;
    let signed_in = fixtures::sign_in(&app, &sam, fixtures::PASSWORD).await?;
    let send = |company: Ulid, name: &'static str, tin: &'static str, reason: &'static str| {
        app.post(format!("/console/companies/{company}/correct"))
            .form([
                ("name", name),
                ("legal_name", "Reyes Trading Corporation"),
                ("tin", tin),
                ("reason", reason),
            ])
    };
    let logged = async || {
        db::query!(
            "SELECT l.company_id, l.actor_id, p.payload::text AS payload FROM activity_log l
             JOIN activity_payloads p ON p.company_id = l.company_id AND p.entry_id = l.id
             WHERE l.action = 'company.corrected' ORDER BY l.id"
        )
        .select()
        .await
    };
    let before = tin_and_names(b).await?;

    // Without the password typed a moment ago, nothing happens.
    send(a, "Reyes Trading", "123-456-789", "A slip")
        .acting_as(&sam)
        .await
        .assert_invalid(&["reentry"]);
    // Nor without a reason, with a TIN that is none, or the other's name.
    for (name, tin, reason, field) in [
        ("Reyes Trading", "", " ", "reason"),
        ("Reyes Trading", "12", "A slip", "tin"),
        ("…", "", "A slip", "name"),
    ] {
        send(a, name, tin, reason)
            .with_cookies_from(&signed_in)
            .await
            .assert_invalid(&[field]);
    }
    db::query!("UPDATE companies SET slug = 'luzon-freight' WHERE id = {b}")
        .update()
        .await?;
    send(a, "Luzon Freight", "", "A slip")
        .with_cookies_from(&signed_in)
        .await
        .assert_invalid(&["name"]);
    assert!(logged().await?.is_empty());

    let done = send(
        a,
        " Reyes Trading ",
        "123-456-789",
        "As on its registration",
    )
    .with_cookies_from(&signed_in)
    .await;
    console_after(&app, &sam, &done)
        .await
        .assert_inertia()
        .flash(
            "status",
            "The company’s record is corrected. Its Activity log says what changed and why.",
        );
    let now = tin_and_names(a).await?;
    assert_eq!(
        now,
        json!({ "name": "Reyes Trading", "legal_name": "Reyes Trading Corporation",
                "tin": "123456789", "slug": "reyes-trading" })
    );
    let entries = logged().await?;
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].try_get::<Ulid>("company_id")?, a);
    assert_eq!(entries[0].try_get::<Option<i64>>("actor_id")?, None);
    let payload: serde_json::Value =
        serde_json::from_str(&entries[0].try_get::<String>("payload")?)?;
    assert_eq!(payload["old"]["name"], pair.a.name);
    assert_eq!(payload["new"]["tin"], "123456789");
    assert_eq!(payload["reason"], "As on its registration");
    let ours: Option<i64> = db::query!(
        "SELECT actor_id FROM security_log WHERE event = 'console.company_corrected' AND company_id = {a}"
    )
    .scalar()
    .await?;
    assert_eq!(ours, Some(sam.id));

    // Only what differs is in the entry, and nothing is none.
    let again = send(a, "Reyes Trading", "123-456-789", "Again")
        .with_cookies_from(&signed_in)
        .await;
    console_after(&app, &sam, &again)
        .await
        .assert_inertia()
        .flash(
            "status",
            "Nothing was changed: the record says that already.",
        );
    send(a, "Reyes Trading", "", "It has none")
        .with_cookies_from(&signed_in)
        .await
        .assert_redirect_to("/console");
    let entries = logged().await?;
    assert_eq!(entries.len(), 2);
    let payload: serde_json::Value =
        serde_json::from_str(&entries[1].try_get::<String>("payload")?)?;
    assert_eq!(payload["old"], json!({ "tin": "123456789" }));
    assert_eq!(payload["new"], json!({ "tin": null }));

    // No other company changed, and there is none to correct elsewhere.
    let mut after = tin_and_names(b).await?;
    after["slug"] = before["slug"].clone();
    assert_eq!(after, before);
    send(laravel::str::ulid(), "Nobody", "", "A slip")
        .with_cookies_from(&signed_in)
        .await
        .assert_not_found();
    Ok(())
}

async fn tin_and_names(company: Ulid) -> laravel::Result<serde_json::Value> {
    let row: Option<String> = db::query!(
        "SELECT json_build_object('name', name, 'legal_name', legal_name, 'tin', tin, 'slug', slug)::text
         FROM companies WHERE id = {company}"
    )
    .scalar()
    .await?;
    Ok(serde_json::from_str(&row.expect("the company"))?)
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
        // The first admin a walk invites: staff see until when the link
        // works, never to whom it went (D-145).
        "Ana Lim",
        "ana@carmen.test",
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

/// The app with support access turned on (W9.1).
fn with_support() -> Application {
    app::testing::configure()
        .with_envs([("SUPPORT_ACCESS", "true")])
        .create()
}

/// The acceptance test for D-095: walk every console route, from the
/// framework's own route table, and find no document content in any answer
/// or in the page that follows. A new console route fails here until it is
/// added to the walk.
#[laravel::test(app = with_support)]
async fn no_console_route_shows_document_content(app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let sam = staff().await?;
    let a = pair.a.company;
    // A company with no members yet, for the first-admin routes (W1.4), and
    // the re-entry they need (W1.9).
    let carmen = fixtures::company("Carmen Foods", "carmen-foods").await?;
    let signed_in = fixtures::sign_in(&app, &sam, fixtures::PASSWORD).await?;
    // Let into every Folder of company A, and an emergency someone else of
    // ours asks for (W9.1): the console says nothing of what is there.
    let ben = fixtures::staff("Ben Ang", "ben@recordant.test").await?;
    let access = fixtures::support(a, sam.id, Some((&pair.a.folders, 60))).await?;
    let own = fixtures::support(pair.b.company, sam.id, None).await?;
    let waits = laravel::str::ulid();
    db::query!(
        "INSERT INTO support_accesses (company_id, id, kind, staff_id, ticket, reason, hours)
         VALUES ({a}, {waits}, 'emergency', {ben.id}, 'T-2', 'Nobody can sign in.', 1)"
    )
    .insert()
    .await?;

    let pack = fixtures::pack(
        &serde_json::from_value(json!({
            "name": "Accounting firms", "about": "", "word": null, "types": [], "folders": []
        }))?,
        sam.id,
    )
    .await?;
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
    assert_eq!(routes.len(), 25, "console routes changed: {routes:?}");

    for (method, uri) in &routes {
        let response = match (method.as_str(), uri.as_str()) {
            ("GET", "/console") => {
                let page = app.get("/console").acting_as(&sam).await;
                page.assert_ok();
                // The page does show the companies, so "no content" means something.
                page.assert_see(pair.a.name).assert_see(pair.b.name);
                page
            }
            // How search does: counts, never what was searched for (W4.7).
            ("GET", "/console/search") => {
                app.command("search:measure").await.assert_successful();
                let page = app.get("/console/search").acting_as(&sam).await;
                page.assert_ok();
                page.assert_see(pair.a.name).assert_see(pair.b.name);
                page
            }
            ("GET", "/console/support") => {
                let page = app.get("/console/support").acting_as(&sam).await;
                page.assert_ok()
                    .assert_see(pair.a.name)
                    .assert_see("Nobody can sign in.");
                page
            }
            ("POST", "/console/companies/{company}/support") => {
                let asked = app
                    .post(uri.replace("{company}", &carmen.to_string()))
                    .acting_as(&sam)
                    .form([("ticket", "T-1"), ("reason", "Why"), ("hours", "4")])
                    .await;
                asked.assert_redirect_to("/console/support");
                asked
            }
            ("POST", "/console/companies/{company}/support/{access}/approve") => {
                let approved = app
                    .post(
                        uri.replace("{company}", &a.to_string())
                            .replace("{access}", &waits.to_string()),
                    )
                    .with_cookies_from(&signed_in)
                    .await;
                approved.assert_redirect_to("/console/support");
                approved
            }
            ("POST", "/console/support/{access}/enter") => {
                let entered = app
                    .post(uri.replace("{access}", &access.to_string()))
                    .with_cookies_from(&signed_in)
                    .await;
                entered.assert_redirect_to("/folders");
                entered
            }
            ("POST", "/console/support/leave") => {
                let left = app.post(uri).acting_as(&sam).await;
                left.assert_redirect_to("/console/support");
                left
            }
            ("DELETE", "/console/companies/{company}/support/{access}") => {
                let ended = app
                    .delete(
                        uri.replace("{company}", &pair.b.company.to_string())
                            .replace("{access}", &own.to_string()),
                    )
                    .acting_as(&sam)
                    .await;
                ended.assert_redirect_to("/console/support");
                ended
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
            ("POST", "/console/companies/{company}/correct") => {
                let corrected = app
                    .post(uri.replace("{company}", &carmen.to_string()))
                    .with_cookies_from(&signed_in)
                    .form([
                        ("name", "Carmen Foods"),
                        ("legal_name", "Carmen Foods Inc."),
                        ("reason", "Its registration"),
                    ])
                    .await;
                corrected.assert_redirect_to("/console");
                corrected
            }
            (
                "POST",
                "/console/companies/{company}/suspend"
                | "/console/companies/{company}/reactivate"
                | "/console/companies/{company}/end-contract"
                | "/console/companies/{company}/continue-contract",
            ) => {
                app.post(uri.replace("{company}", &a.to_string()))
                    .acting_as(&sam)
                    .await
            }
            ("POST", "/console/companies/{company}/admin-invitation") => {
                let sent = app
                    .post(uri.replace("{company}", &carmen.to_string()))
                    .with_cookies_from(&signed_in)
                    .form([("name", "Ana Lim"), ("email", "ana@carmen.test")])
                    .await;
                sent.assert_redirect_to("/console");
                sent
            }
            ("POST", "/console/companies/{company}/admin-invitation/resend") => {
                let resent = app
                    .post(uri.replace("{company}", &carmen.to_string()))
                    .with_cookies_from(&signed_in)
                    .await;
                resent.assert_redirect_to("/console");
                resent
            }
            ("DELETE", "/console/companies/{company}/admin-invitation") => {
                let cancelled = app
                    .delete(uri.replace("{company}", &carmen.to_string()))
                    .acting_as(&sam)
                    .await;
                cancelled.assert_redirect_to("/console");
                cancelled
            }
            // The pack builder holds what our staff wrote, and nothing of a
            // company (W13.1; what it does is in tests/pack_builder.rs).
            (method, uri) if uri.starts_with("/console/packs") => {
                let uri = uri.replace("{pack}", &pack.to_string());
                let form = json!({ "edits": 0, "name": "Firms", "about": "For firms." });
                let request = match method {
                    "GET" => app.get(uri),
                    "POST" => app.post(uri),
                    _ => app.delete(uri),
                };
                let request = request.with_cookies_from(&signed_in);
                if method == "GET" {
                    let page = request.await;
                    page.assert_ok().assert_see("Accounting firms");
                    page
                } else {
                    request.json(form).await
                }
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

/// W1.4 (D-145): staff invite the first admin of a company with no members.
/// The row then says until when the link works, never to whom it went; it
/// needs a password re-entry, and a company with members has no such action.
#[laravel::test]
async fn staff_invite_the_first_admin_of_a_new_company(app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let sam = staff().await?;
    let carmen = fixtures::company("Carmen Foods", "carmen-foods").await?;
    let mail = laravel::mail::fake();
    // Carmen's row on a console page.
    let row = |page: &TestResponse| -> serde_json::Value {
        let page = page.assert_inertia();
        let companies = page.prop("companies").and_then(serde_json::Value::as_array);
        companies
            .and_then(|rows| rows.iter().find(|row| row["id"] == carmen.to_string()))
            .cloned()
            .unwrap_or_default()
    };

    // Without a recent re-entry, nothing is sent (W1.9).
    app.post(format!("/console/companies/{carmen}/admin-invitation"))
        .acting_as(&sam)
        .form([("name", "Ana Lim"), ("email", "ana@carmen.test")])
        .await
        .assert_invalid_messages(&[("reentry", app::reentry::NEEDED)]);
    mail.assert_nothing_sent();

    let signed_in = fixtures::sign_in(&app, &sam, fixtures::PASSWORD).await?;
    let sent = app
        .post(format!("/console/companies/{carmen}/admin-invitation"))
        .with_cookies_from(&signed_in)
        .form([("name", " Ana Lim "), ("email", "ANA@carmen.test")])
        .await;
    let page = console_after(&app, &sam, &sent).await;
    page.assert_inertia().flash("status", "Invitation sent.");
    assert!(row(&page)["admin_invited_until"].is_string());
    assert_eq!(row(&page)["admin_invitation_expired"], false);
    assert!(!page.text().contains("ana@carmen.test"));
    assert!(!page.text().contains("Ana Lim"));
    mail.assert_queued_times::<app::invitations::InvitationEmail>(1);

    // A second invitation waits for the first to end.
    app.post(format!("/console/companies/{carmen}/admin-invitation"))
        .with_cookies_from(&signed_in)
        .form([("name", "Ben Uy"), ("email", "ben@carmen.test")])
        .await
        .assert_invalid_messages(&[(
            "email",
            "This company already has members or an invitation waiting.",
        )]);
    // A company with members has no first admin to invite.
    app.post(format!(
        "/console/companies/{}/admin-invitation",
        pair.a.company
    ))
    .with_cookies_from(&signed_in)
    .form([("name", "Ben Uy"), ("email", "ben@carmen.test")])
    .await
    .assert_invalid_messages(&[(
        "email",
        "This company already has members or an invitation waiting.",
    )]);
    // Name and address are checked.
    app.post(format!("/console/companies/{carmen}/admin-invitation"))
        .with_cookies_from(&signed_in)
        .form([("name", ""), ("email", "not-an-address")])
        .await
        .assert_invalid(&["name", "email"]);

    // After 7 days the row says the link expired; re-sending restarts it.
    app.travel((8 * 24 * 60).minutes());
    let page = app.get("/console").acting_as(&sam).await;
    assert_eq!(row(&page)["admin_invitation_expired"], true);
    let resend = app
        .post(format!(
            "/console/companies/{carmen}/admin-invitation/resend"
        ))
        .acting_as(&sam)
        .await;
    resend.assert_invalid_messages(&[("reentry", app::reentry::NEEDED)]);
    let signed_in = fixtures::sign_in(&app, &sam, fixtures::PASSWORD).await?;
    let resent = app
        .post(format!(
            "/console/companies/{carmen}/admin-invitation/resend"
        ))
        .with_cookies_from(&signed_in)
        .await;
    let page = console_after(&app, &sam, &resent).await;
    assert_eq!(row(&page)["admin_invitation_expired"], false);
    mail.assert_queued_times::<app::invitations::InvitationEmail>(2);

    // Cancelling needs no re-entry, and the row goes back to "no members".
    let cancelled = app
        .delete(format!("/console/companies/{carmen}/admin-invitation"))
        .acting_as(&sam)
        .await;
    let page = console_after(&app, &sam, &cancelled).await;
    assert!(row(&page)["admin_invited_until"].is_null());
    assert_eq!(row(&page)["members"], 0);
    app.delete(format!("/console/companies/{carmen}/admin-invitation"))
        .acting_as(&sam)
        .await
        .assert_not_found();
    app.post(format!(
        "/console/companies/{carmen}/admin-invitation/resend"
    ))
    .with_cookies_from(&signed_in)
    .await
    .assert_not_found();
    Ok(())
}
