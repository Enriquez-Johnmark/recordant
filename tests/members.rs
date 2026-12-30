//! W7.1 (D-165): deactivating and reactivating the people of a company, on
//! the People page and with real sign-ins. Someone deactivated is out at
//! their next click, keeps their name on what they did, and gets everything
//! back when reactivated; their other companies are untouched and unsaid.
//! Company B is A's look-alike throughout.

mod support;

use app::access::{self, Level};
use app::factors;
use app::invitations;
use app::mail::TwoStepResetByAdmin;
use app::members;
use app::models::User;
use app::reentry::NEEDED;
use app::roles;
use app::tenancy;
use app::testing::{fixtures, look_alike};
use laravel::db;
use laravel::str::Ulid;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::folders::{in_a, office};

/// Sessions in the database, as production keeps them, so signing out
/// everywhere can be seen.
fn app_with_database_sessions() -> Application {
    app::testing::configure()
        .with_envs([("SESSION_DRIVER", "database")])
        .create()
}

/// Working in `company`, with the password typed a moment ago.
fn reentered(company: Ulid) -> Value {
    json!({
        "company_id": company.to_string(),
        "reentry.confirmed_at": laravel::now().timestamp().as_second(),
    })
}

async fn change(
    app: &Application,
    company: Ulid,
    admin: &User,
    uri: String,
    body: Value,
) -> TestResponse {
    app.post(uri)
        .acting_as(admin)
        .with_session(reentered(company))
        .json(body)
        .await
}

async fn deactivate(app: &Application, company: Ulid, admin: &User, who: i64) -> TestResponse {
    let uri = format!("/people/{who}/deactivated");
    change(app, company, admin, uri, json!({ "deactivated": true })).await
}

async fn reactivate(app: &Application, company: Ulid, admin: &User, who: i64) -> TestResponse {
    let uri = format!("/people/{who}/deactivated");
    change(app, company, admin, uri, json!({ "deactivated": false })).await
}

async fn role(company: Ulid, name: &str) -> laravel::Result<Ulid> {
    let id: Option<Ulid> =
        db::query!("SELECT id FROM roles WHERE company_id = {company} AND name = {name}")
            .scalar()
            .await?;
    Ok(id.expect("the role"))
}

/// The company's entries of `action`, as (who did it, payload).
async fn logged(company: Ulid, action: &str) -> laravel::Result<Vec<(i64, Value)>> {
    let rows = db::query!(
        "SELECT l.actor_id, p.payload::text AS payload
         FROM activity_log l JOIN activity_payloads p ON p.company_id = l.company_id AND p.entry_id = l.id
         WHERE l.company_id = {company} AND l.action = {action} ORDER BY (SELECT c.position FROM activity_chain c WHERE c.company_id = l.company_id AND c.entry_id = l.id)"
    )
    .select()
    .await?;
    rows.iter()
        .map(|row| {
            let payload: String = row.try_get("payload")?;
            let payload = serde_json::from_str(&payload).expect("json");
            Ok((row.try_get("actor_id")?, payload))
        })
        .collect()
}

async fn active(company: Ulid, who: i64) -> laravel::Result<bool> {
    let active: Option<bool> = db::query!(
        "SELECT deactivated_at IS NULL AND deactivated_by IS NULL FROM memberships
         WHERE company_id = {company} AND user_id = {who}"
    )
    .scalar()
    .await?;
    Ok(active.expect("a membership"))
}

#[laravel::test(app = app_with_database_sessions)]
async fn someone_deactivated_is_out_everywhere_at_once(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let (both, jose) = (&office.pair.both, &office.jose);
    let device = fixtures::sign_in(&app, jose, fixtures::PASSWORD).await?;
    app.get("/inbox")
        .with_cookies_from(&device)
        .await
        .assert_ok();
    db::query!("UPDATE users SET remember_token = 'remembered' WHERE id = {jose.id}")
        .update()
        .await?;

    // Never without a recent re-entry.
    app.post(format!("/people/{}/deactivated", jose.id))
        .acting_as(both)
        .with_session(in_a(&office))
        .form([("deactivated", "1")])
        .await
        .assert_invalid_messages(&[("reentry", NEEDED)]);
    assert!(active(a, jose.id).await?);

    deactivate(&app, a, both, jose.id)
        .await
        .assert_redirect_to("/people");
    assert!(!active(a, jose.id).await?);

    // The open session is over, and so is the remembered device.
    app.get("/inbox")
        .with_cookies_from(&device)
        .await
        .assert_redirect_to("/login");
    let left: Option<bool> = db::query!(
        "SELECT NOT EXISTS (SELECT 1 FROM sessions WHERE user_id = {jose.id}) AND remember_token IS NULL
         FROM users WHERE id = {jose.id}"
    )
    .scalar()
    .await?;
    assert_eq!(left, Some(true), "a session or the token was left");

    // Signing in says why, but only to someone with the right password.
    let email = jose.email.as_str();
    app.post("/login")
        .form([("email", email), ("password", fixtures::PASSWORD)])
        .await
        .assert_invalid_messages(&[("email", tenancy::DEACTIVATED)]);
    let wrong = app
        .post("/login")
        .form([("email", email), ("password", "not the password")])
        .await;
    wrong.assert_invalid(&["email"]);
    assert!(!format!("{:?}", wrong.text()).contains("turned off"));

    // What they can open is nothing, whatever still calls itself them.
    let folders = tenancy::within(a, async |tx| {
        access::folders(tx, jose.id, Level::View).await
    })
    .await?;
    assert!(folders.is_empty());

    // The log says who did it, and as what they worked here.
    let entries = logged(a, "member.deactivated").await?;
    let detail = json!({ "user_id": jose.id, "role": "Staff" });
    assert_eq!(entries, [(both.id, detail)]);
    // Once is enough.
    deactivate(&app, a, both, jose.id).await;
    assert_eq!(logged(a, "member.deactivated").await?.len(), 1);
    Ok(())
}

#[laravel::test]
async fn reactivating_gives_everything_back(app: Application) -> laravel::Result<()> {
    let _mail = laravel::mail::fake();
    let office = office().await?;
    let a = office.pair.a.company;
    let (both, jose) = (&office.pair.both, &office.jose);
    let opens = async || {
        tenancy::within(a, async |tx| {
            access::folders(tx, jose.id, Level::View).await
        })
        .await
        .map(|folders| format!("{:?}", serde_json::to_value(&folders)))
    };
    let before = opens().await?;
    assert!(before.contains("Payroll"));

    deactivate(&app, a, both, jose.id).await;
    // Their role may change meanwhile, and they come back with it.
    let viewer = role(a, "Viewer").await?;
    change(
        &app,
        a,
        both,
        format!("/people/{}/role", jose.id),
        json!({ "role": viewer }),
    )
    .await
    .assert_redirect_to("/people");
    let staff = role(a, "Staff").await?;
    roles::change_member_role(&app::testing::reentered(), a, both.id, jose.id, staff).await?;

    reactivate(&app, a, both, jose.id)
        .await
        .assert_redirect_to("/people");
    assert!(active(a, jose.id).await?);
    assert_eq!(opens().await?, before);
    fixtures::sign_in(&app, jose, fixtures::PASSWORD).await?;
    let entries = logged(a, "member.reactivated").await?;
    assert_eq!(entries[0].1, json!({ "user_id": jose.id, "role": "Staff" }));
    // Someone who works here already is left as they are.
    reactivate(&app, a, both, jose.id).await;
    assert_eq!(logged(a, "member.reactivated").await?.len(), 1);
    Ok(())
}

/// Someone deactivated by one company goes on working in another, and
/// neither company learns of the other.
#[laravel::test(app = app_with_database_sessions)]
async fn other_companies_are_untouched_and_unsaid(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, b) = (&office.pair.a, &office.pair.b);
    let both = &office.pair.both;
    // A second admin in A, to act on the person who works in both.
    let rosa = fixtures::user("Rosa Cruz", "rosa@delacruz.test").await?;
    fixtures::member(a.company, rosa.id, "Admin").await?;
    let device = fixtures::sign_in(&app, both, fixtures::PASSWORD).await?;
    app.get("/inbox")
        .with_cookies_from(&device)
        .await
        .assert_inertia()
        .equals("company", a.name);

    let answer = deactivate(&app, a.company, &rosa, both.id).await;
    answer.assert_redirect_to("/people");
    assert!(active(b.company, both.id).await?);

    // Rosa's page says the same as for someone who works nowhere else.
    let page = app
        .get("/people")
        .acting_as(&rosa)
        .with_session(reentered(a.company))
        .await;
    page.assert_ok();
    assert!(!page.text().contains(b.name));
    // Maria's open session moves to B and says which company let her go.
    let moved = app.get("/inbox").with_cookies_from(&device).await;
    moved.assert_redirect_to("/inbox");
    app.get("/inbox")
        .with_cookies_from(&device)
        .await
        .assert_inertia()
        .equals("company", b.name)
        .flash(
            "toast",
            format!(
                "Your access to {} has been turned off; you're now in {}.",
                a.name, b.name
            ),
        );
    // The switcher no longer offers A, and its address is not found.
    let home = app.get("/inbox").with_cookies_from(&device).await;
    assert!(!home.text().contains(&a.company.to_string()));
    app.get(format!("/companies/{}/switch", a.company))
        .with_cookies_from(&device)
        .await
        .assert_not_found();
    // She signs in again, into B.
    assert_eq!(tenancy::company_ids_for(both.id).await?, [b.company]);
    assert!(!tenancy::is_deactivated(both.id).await?);
    Ok(())
}

/// The client portal of another company goes on in the same session; once
/// that has ended too, nothing is left open (D-261).
#[laravel::test(app = app_with_database_sessions)]
async fn another_companys_client_portal_stays_open(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, b) = (office.pair.a.company, office.pair.b.company);
    let both = &office.pair.both;
    let there = fixtures::outside(b, &office.jose, both.id).await?;
    let device = fixtures::sign_in(&app, &office.jose, fixtures::PASSWORD).await?;
    let sessions = async || {
        let jose = office.jose.id;
        db::query!("SELECT count(*) FROM sessions WHERE user_id = {jose}")
            .scalar::<i64>()
            .await
    };
    assert_eq!(sessions().await?, Some(1));

    deactivate(&app, a, both, office.jose.id)
        .await
        .assert_redirect_to("/people");
    assert!(!active(a, office.jose.id).await?);
    assert_eq!(sessions().await?, Some(1));
    app.get(format!("/portal/{b}"))
        .with_cookies_from(&device)
        .await
        .assert_ok();

    reactivate(&app, a, both, office.jose.id).await;
    db::query!("UPDATE outside_people SET ended_at = now() WHERE id = {there}")
        .update()
        .await?;
    deactivate(&app, a, both, office.jose.id).await;
    assert_eq!(sessions().await?, Some(0));
    Ok(())
}

#[laravel::test]
async fn who_may_not_be_deactivated(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let both = &office.pair.both;
    // Not oneself, though another admin works here.
    let rosa = fixtures::user("Rosa Cruz", "rosa@delacruz.test").await?;
    fixtures::member(a, rosa.id, "Admin").await?;
    deactivate(&app, a, both, both.id)
        .await
        .assert_invalid_messages(&[("member", members::ONESELF)]);
    // Not by someone who is not an admin.
    deactivate(&app, a, &office.jose, office.pia.id)
        .await
        .assert_forbidden();
    // Not someone of another company, or nobody at all.
    let theirs = office.pair.b.colleague_email;
    let theirs: Option<i64> = db::query!("SELECT id FROM users WHERE email = {theirs}")
        .scalar()
        .await?;
    let theirs = theirs.expect("B's colleague");
    for nobody in [theirs, 0] {
        for path in ["deactivated", "role", "two-step-reset"] {
            let body = json!({ "deactivated": true, "role": role(a, "Viewer").await? });
            change(&app, a, both, format!("/people/{nobody}/{path}"), body)
                .await
                .assert_not_found();
        }
    }
    assert!(active(office.pair.b.company, theirs).await?);
    assert!(active(a, both.id).await?);
    assert!(active(a, office.pia.id).await?);
    assert!(logged(a, "member.deactivated").await?.is_empty());

    // Each of two admins may deactivate the other, and then one is left.
    deactivate(&app, a, both, rosa.id)
        .await
        .assert_redirect_to("/people");
    deactivate(&app, a, &rosa, both.id).await.assert_forbidden();
    assert!(active(a, both.id).await?);
    Ok(())
}

/// Nothing that lists or counts the people who work here has a deactivated
/// one, while what they did keeps their name.
#[laravel::test]
async fn a_deactivated_person_is_offered_nowhere(app: Application) -> laravel::Result<()> {
    let mail = laravel::mail::fake();
    let office = office().await?;
    let a = office.pair.a.company;
    let (both, jose) = (&office.pair.both, &office.jose);
    let proof = app::testing::reentered();
    deactivate(&app, a, both, jose.id).await;

    // The page to give access on: not a choice, not in "everyone", and
    // marked on the grant that is still there.
    let page = app
        .get(format!("/folders?folder={}&tab=access", office.payroll))
        .acting_as(both)
        .with_session(in_a(&office))
        .await;
    let inertia = page.assert_inertia();
    let access = inertia.prop("access").cloned().expect("the access panel");
    let email = jose.email.as_str();
    assert!(!access["people"].to_string().contains(email));
    assert!(!access["everyone"].to_string().contains(email));
    let grant = access["grants"]
        .as_array()
        .and_then(|grants| grants.iter().find(|grant| grant["email"] == email))
        .expect("Jose's grant");
    assert_eq!(grant["deactivated"], json!(true));
    // Nor are they counted among those a role lets in: Staff has only Pia.
    let page = app
        .get(format!("/folders?folder={}&tab=access", office.contracts))
        .acting_as(both)
        .with_session(in_a(&office))
        .await;
    let inertia = page.assert_inertia();
    let roles = &inertia.prop("access").expect("the access panel")["everyone"]["roles"];
    let staff_in = roles
        .as_array()
        .and_then(|roles| roles.iter().find(|role| role["name"] == "Staff"))
        .expect("Staff can open Contracts");
    assert_eq!(staff_in["members"], json!(1));
    // A new grant to them is refused by the server too.
    change(
        &app,
        a,
        both,
        format!("/folders/{}/grants", office.contracts),
        json!({ "grantee": format!("person:{}", jose.id), "level": "view" }),
    )
    .await
    .assert_invalid(&["grantee"]);

    // An invitation is not the way back in, nor is an old one.
    let staff = role(a, "Staff").await?;
    let again = invitations::send(&proof, a, both, email, "Jose", staff).await;
    let again = format!("{:?}", again.expect_err("refused"));
    assert!(again.contains(invitations::DEACTIVATED_MEMBER), "{again}");

    // Their two-step sign-in waits until they are back.
    change(
        &app,
        a,
        both,
        format!("/people/{}/two-step-reset", jose.id),
        json!({}),
    )
    .await
    .assert_invalid_messages(&[("member", factors::NOT_WORKING_HERE)]);
    mail.assert_nothing_sent();

    // The People page has them last, with since when, and their name stays
    // in the log for the admins.
    let page = app
        .get("/people")
        .acting_as(both)
        .with_session(in_a(&office))
        .await;
    let members = page.assert_inertia().prop("members").cloned();
    let members = members.expect("members");
    let last = members.as_array().and_then(|all| all.last()).expect("one");
    assert_eq!(last["email"], email);
    assert!(last["deactivated_at"].is_string());
    app.get("/activity")
        .acting_as(both)
        .with_session(in_a(&office))
        .await
        .assert_see("deactivated Jose Reyes (Staff)");
    Ok(())
}

/// A link sent before they joined another way does not let a deactivated
/// person back in.
#[laravel::test]
async fn an_old_invitation_does_not_reactivate(_app: Application) -> laravel::Result<()> {
    let _mail = laravel::mail::fake();
    let office = office().await?;
    let a = office.pair.a.company;
    let jose = &office.jose;
    let token = laravel::str::random(40);
    let hash = invitations::hash(&token);
    let (id, admin) = (laravel::str::ulid(), office.pair.both.id);
    db::query!(
        "INSERT INTO invitations (company_id, id, email, name, role_id, token_hash, invited_by, sent_at, expires_at)
         SELECT {a}, {id}, {jose.email}, 'Jose', r.id, {hash}, {admin}, now(), now() + interval '7 days'
         FROM roles r WHERE r.company_id = {a} AND r.name = 'Admin'"
    )
    .insert()
    .await?;
    members::deactivate(&app::testing::reentered(), a, admin, jose.id).await?;
    let joining = invitations::join(&token, jose).await?;
    assert_eq!(joining, invitations::Joining::Gone);
    assert!(!active(a, jose.id).await?);
    Ok(())
}

#[laravel::test]
async fn changing_a_role_on_the_page(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let both = &office.pair.both;
    let viewer = role(a, "Viewer").await?;
    let uri = |who: i64| format!("/people/{who}/role");

    app.post(uri(office.jose.id))
        .acting_as(both)
        .with_session(in_a(&office))
        .json(json!({ "role": viewer }))
        .await
        .assert_invalid_messages(&[("reentry", NEEDED)]);
    change(&app, a, both, uri(both.id), json!({ "role": viewer }))
        .await
        .assert_invalid_messages(&[("role", roles::ONESELF)]);
    let theirs = role(office.pair.b.company, "Viewer").await?;
    change(
        &app,
        a,
        both,
        uri(office.jose.id),
        json!({ "role": theirs }),
    )
    .await
    .assert_not_found();
    assert!(logged(a, "member.role_changed").await?.is_empty());

    change(
        &app,
        a,
        both,
        uri(office.jose.id),
        json!({ "role": viewer }),
    )
    .await
    .assert_redirect_to("/people");
    let now: Option<Ulid> = db::query!(
        "SELECT role_id FROM memberships WHERE company_id = {a} AND user_id = {office.jose.id}"
    )
    .scalar()
    .await?;
    assert_eq!(now, Some(viewer));
    Ok(())
}

/// The reset itself is `tests/factors.rs`; here, the button and the email.
#[laravel::test]
async fn a_two_step_reset_tells_the_person(app: Application) -> laravel::Result<()> {
    let mail = laravel::mail::fake();
    let office = office().await?;
    let a = office.pair.a.company;
    let both = &office.pair.both;
    let uri = format!("/people/{}/two-step-reset", office.jose.id);
    app.post(&uri)
        .acting_as(both)
        .with_session(in_a(&office))
        .await
        .assert_invalid_messages(&[("reentry", NEEDED)]);
    mail.assert_nothing_sent();

    change(&app, a, both, uri, json!({}))
        .await
        .assert_redirect_to("/people");
    mail.assert_queued_times::<TwoStepResetByAdmin>(1);
    mail.assert_queued_where::<TwoStepResetByAdmin>(|queued| {
        queued.has_to(office.pair.a.colleague_email)
            && queued.subject() == "Your two-step sign-in was reset"
            && queued.html().is_some_and(|html| {
                html.contains("Hello Jose Reyes")
                    && html.contains("Maria Santos, an admin of Dela Cruz Trading")
                    && html.contains("Philippine time")
            })
    });
    Ok(())
}

/// The console counts the people who work in a company (W1.1).
#[laravel::test]
async fn the_console_does_not_count_the_deactivated(_app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let count = async || {
        db::query!("SELECT members FROM console_companies() WHERE id = {pair.a.company}")
            .scalar::<i64>()
            .await
    };
    let before = count().await?.expect("a count");
    let jose = pair.a.colleague_email;
    let jose: Option<i64> = db::query!("SELECT id FROM users WHERE email = {jose}")
        .scalar()
        .await?;
    let jose = jose.expect("Jose");
    let proof = app::testing::reentered();
    members::deactivate(&proof, pair.a.company, pair.both.id, jose).await?;
    assert_eq!(count().await?, Some(before - 1));
    Ok(())
}
