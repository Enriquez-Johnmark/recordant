//! W1.1, D-139: `staff:create` makes someone one of our staff. Staff belong
//! to no company, and nobody who belongs to a company becomes staff.

use app::models::User;
use app::testing::fixtures;
use laravel::testing::prelude::*;

async fn find(email: &str) -> laravel::Result<Option<User>> {
    User::query().filter(User::email.eq(email)).first().await
}

#[laravel::test]
async fn a_new_staff_account_has_no_company_and_no_known_password(
    app: Application,
) -> laravel::Result<()> {
    app.command_args(["staff:create", " Sam@Recordant.test ", "Sam Cruz"])
        .await
        .assert_successful()
        .assert_error_output_contains("sam@recordant.test is now staff.");

    let sam = find("sam@recordant.test")
        .await?
        .expect("the account exists");
    assert!(sam.is_staff);
    assert_eq!(sam.name, "Sam Cruz");
    assert!(sam.email_verified_at.is_some());
    assert!(app::tenancy::company_ids_for(sam.id).await?.is_empty());

    // Nobody knows the password until Sam sets one.
    app.post("/login")
        .form([
            ("email", "sam@recordant.test"),
            ("password", fixtures::PASSWORD),
        ])
        .await
        .assert_invalid_messages(&[("email", "do not match our records")]);

    Ok(())
}

#[laravel::test]
async fn a_person_without_a_company_can_become_staff(app: Application) -> laravel::Result<()> {
    fixtures::user("Lia", "lia@recordant.test").await?;

    app.command_args(["staff:create", "lia@recordant.test", "Lia"])
        .await
        .assert_successful();

    let lia = find("lia@recordant.test")
        .await?
        .expect("the account exists");
    assert!(lia.is_staff);
    // Their own password still works: nothing else about them changed.
    fixtures::sign_in(&app, &lia, fixtures::PASSWORD).await?;

    Ok(())
}

#[laravel::test]
async fn a_company_member_never_becomes_staff(app: Application) -> laravel::Result<()> {
    let acme = fixtures::company("Acme", "acme").await?;
    let mia = fixtures::user("Mia", "mia@acme.test").await?;
    fixtures::member(acme, mia.id, "Admin").await?;

    app.command_args(["staff:create", "mia@acme.test", "Mia"])
        .await
        .assert_exit_code(1)
        .assert_error_output_contains("belongs to a company");

    assert!(!find("mia@acme.test").await?.expect("mia").is_staff);

    Ok(())
}

#[laravel::test]
async fn staff_create_needs_an_address_and_a_name(app: Application) -> laravel::Result<()> {
    for args in [
        ["staff:create", "not-an-address", "Sam"],
        ["staff:create", "sam@recordant.test", "  "],
    ] {
        app.command_args(args)
            .await
            .assert_exit_code(1)
            .assert_error_output_contains("Give a work email address and a name.");
    }
    assert!(find("sam@recordant.test").await?.is_none());

    Ok(())
}
