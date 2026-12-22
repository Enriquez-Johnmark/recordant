//! W8.3 (D-144, D-169): no admin account without a second step. `mfa:check`
//! finds those that have none; nobody can remove their own last one.

use app::models::User;
use app::testing::fixtures;
use laravel::db;
use laravel::str::{self, Ulid};
use laravel::testing::prelude::*;

/// Give `user` an authenticator app, or a passkey.
async fn second_step(user: &User, passkey: bool) -> laravel::Result<()> {
    if passkey {
        let (id, key) = (str::ulid(), format!("credential-of-{}", user.id));
        db::query!(
            "INSERT INTO passkeys (id, user_id, credential_id, name, credential)
             VALUES ({id}, {user.id}, {key}, 'Phone', '{{}}'::jsonb)"
        )
        .insert()
        .await?;
    } else {
        db::query!(
            "UPDATE users SET mfa_secret = 'secret', mfa_confirmed_at = now() WHERE id = {user.id}"
        )
        .update()
        .await?;
    }
    Ok(())
}

async fn person(company: Ulid, name: &str, role: &str) -> laravel::Result<User> {
    let email = format!("{}@luzon.test", name.to_lowercase());
    let user = fixtures::user(name, &email).await?;
    fixtures::member(company, user.id, role).await?;
    Ok(user)
}

#[laravel::test]
async fn every_admin_without_a_second_step_is_listed(app: Application) -> laravel::Result<()> {
    let luzon = fixtures::company("Luzon Freight", "luzon").await?;
    let visayas = fixtures::company("Visayas Freight", "visayas").await?;
    let rosa = person(luzon, "Rosa", "Admin").await?;
    let lea = person(visayas, "Lea", "Admin").await?;
    let sam = fixtures::staff("Sam", "sam@recordant.test").await?;
    // Not admins, so not the question, though they need one to sign in too.
    person(luzon, "Ana", "Staff").await?;
    person(visayas, "Vera", "Viewer").await?;
    // Deactivated here: cannot get in.
    let gone = person(luzon, "Gil", "Admin").await?;
    db::query!(
        "UPDATE memberships SET deactivated_at = now(), deactivated_by = {rosa.id}
         WHERE user_id = {gone.id}"
    )
    .update()
    .await?;
    db::query!(
        "UPDATE companies SET status = 'suspended', suspended_at = now() WHERE id = {visayas}"
    )
    .update()
    .await?;

    let found = app.command("mfa:check").await;
    found
        .assert_exit_code(1)
        .assert_error_output_contains("Luzon Freight: Rosa (rosa@luzon.test) has no second step.")
        .assert_error_output_contains("Visayas Freight: Lea (lea@luzon.test) has no second step.")
        .assert_error_output_contains("Our staff: Sam (sam@recordant.test) has no second step.");
    for name in ["Ana", "Vera", "Gil"] {
        found.assert_error_output_missing(name);
    }

    // Either kind will do.
    second_step(&rosa, true).await?;
    second_step(&lea, false).await?;
    app.command("mfa:check")
        .await
        .assert_exit_code(1)
        .assert_error_output_contains("Our staff: Sam");
    second_step(&sam, false).await?;
    app.command("mfa:check")
        .await
        .assert_successful()
        .assert_error_output_contains("Every admin and all our staff have a second step.");
    Ok(())
}
