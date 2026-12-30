//! W7.1 (D-165): the Company settings page. A company's admins choose how
//! long its people may be idle (W1.7), for their own company only, and see
//! the record our staff keep. Company B is A's look-alike.

mod support;

use app::company_settings::{self, STANDARD_IDLE};
use app::reentry::NEEDED;
use app::tenancy;
use app::testing::fixtures;
use laravel::db;
use laravel::str::Ulid;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::folders::{in_a, office};

fn reentered(company: Ulid) -> Value {
    json!({
        "company_id": company.to_string(),
        "reentry.confirmed_at": laravel::now().timestamp().as_second(),
    })
}

async fn log(company: Ulid) -> laravel::Result<Vec<Value>> {
    let rows = db::query!(
        "SELECT p.payload::text AS payload
         FROM activity_log l JOIN activity_payloads p ON p.company_id = l.company_id AND p.entry_id = l.id
         WHERE l.company_id = {company} AND l.action = 'company.idle_time_changed' ORDER BY (SELECT c.position FROM activity_chain c WHERE c.company_id = l.company_id AND c.entry_id = l.id)"
    )
    .select()
    .await?;
    rows.iter()
        .map(|row| {
            let payload: String = row.try_get("payload")?;
            Ok(serde_json::from_str(&payload).expect("json"))
        })
        .collect()
}

#[laravel::test]
async fn an_admin_sets_how_long_people_may_be_idle(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, b) = (office.pair.a.company, office.pair.b.company);
    let both = &office.pair.both;
    let set = async |who, session, minutes: Value| {
        app.post("/company-settings")
            .acting_as(who)
            .with_session(session)
            .json(json!({ "idle_minutes": minutes }))
            .await
    };

    set(both, in_a(&office), json!(15))
        .await
        .assert_invalid_messages(&[("reentry", NEEDED)]);
    set(&office.jose, reentered(a), json!(15))
        .await
        .assert_forbidden();
    for wrong in [
        json!(5),
        json!(20),
        json!(90),
        json!(0),
        json!("soon"),
        json!(null),
    ] {
        set(both, reentered(a), wrong)
            .await
            .assert_invalid(&["idle_minutes"]);
    }
    assert_eq!(company_settings::of(a).await?.idle_minutes, STANDARD_IDLE);

    set(both, reentered(a), json!(15))
        .await
        .assert_redirect_to("/company-settings");
    assert_eq!(company_settings::of(a).await?.idle_minutes, 15);
    assert_eq!(company_settings::of(b).await?.idle_minutes, STANDARD_IDLE);
    // The same again changes nothing and logs nothing.
    set(both, reentered(a), json!(15)).await;
    set(both, reentered(a), json!(60)).await;
    assert_eq!(
        log(a).await?,
        [
            json!({ "old": 60, "new": 15 }),
            json!({ "old": 15, "new": 60 })
        ]
    );
    assert!(log(b).await?.is_empty());
    Ok(())
}

/// It holds from the next request, whoever is signed in.
#[laravel::test]
async fn a_shorter_time_signs_out_someone_idle(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let device = fixtures::sign_in(&app, &office.jose, fixtures::PASSWORD).await?;
    let proof = app::testing::reentered();
    company_settings::set_idle_minutes(&proof, a, office.pair.both.id, 15).await?;
    app.travel(14.minutes());
    app.get("/inbox")
        .with_cookies_from(&device)
        .await
        .assert_ok();
    app.travel(16.minutes());
    app.get("/inbox")
        .with_cookies_from(&device)
        .await
        .assert_redirect_to("/login");
    Ok(())
}

#[laravel::test]
async fn admins_see_the_record_our_staff_keep(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    db::query!(
        "UPDATE companies SET legal_name = 'Dela Cruz Trading Inc.', tin = '12345678900000' WHERE id = {a}"
    )
    .update()
    .await?;
    app.get("/company-settings")
        .acting_as(&office.jose)
        .with_session(in_a(&office))
        .await
        .assert_forbidden();
    app.get("/company-settings")
        .acting_as(&office.pair.both)
        .with_session(in_a(&office))
        .await
        .assert_inertia()
        // No such button here, so the page does not speak of one (W15.8).
        .equals("sign_in_accounts", false)
        .equals(
            "settings",
            json!({
                "name": "Dela Cruz Trading",
                "legal_name": "Dela Cruz Trading Inc.",
                "tin": "12345678900000",
                "idle_minutes": 60,
                "fingerprint_emails": true,
                "share_links": "nobody",
                "upload_links": false,
                "sign_in_provider": null,
                "sign_in_organisation": null,
            }),
        );
    Ok(())
}

/// A query of the app's own that asked for more, or for another company's
/// time, gets nowhere.
#[laravel::test]
async fn the_app_can_change_nothing_else_of_a_company(_app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, b) = (office.pair.a.company, office.pair.b.company);
    let renamed = tenancy::within(a, async |tx| {
        db::query!(tx, "UPDATE companies SET name = 'Mine' WHERE id = {a}")
            .update()
            .await
    })
    .await;
    let error = format!("{:#}", renamed.expect_err("refused"));
    assert!(error.contains("permission denied"), "{error}");
    let theirs = tenancy::within(a, async |tx| {
        db::query!(tx, "UPDATE companies SET idle_minutes = 15 WHERE id = {b}")
            .update()
            .await
    })
    .await?;
    assert_eq!(theirs, 0);
    Ok(())
}
