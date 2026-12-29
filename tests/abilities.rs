//! W1.8 (F1.7, D-054, D-092): roles and abilities. The preset roles carry
//! exactly the abilities designed for them, abilities follow the person's
//! role in their current company, and pages are told what the person may do.
//! The route sweep in tests/isolation.rs proves every company route refuses a
//! role without the ability it needs.

use app::abilities::{self, Abilities, Ability};
use app::models::User;
use app::testing::fixtures;
use laravel::str::Ulid;
use laravel::testing::prelude::*;
use serde_json::json;

async fn person(name: &str, email: &str) -> laravel::Result<User> {
    fixtures::user(name, email).await
}

/// The ability matrix: each preset role, and someone with no role.
#[laravel::test]
async fn preset_roles_have_exactly_their_abilities(_app: Application) -> laravel::Result<()> {
    let company = fixtures::company("Dela Cruz Trading", "dela-cruz").await?;
    let expected: [(&str, &[&str]); 3] = [
        (
            "Admin",
            &[
                "use",
                "download",
                "export",
                "admin",
                "inbox_review",
                "connect",
            ],
        ),
        ("Staff", &["use", "download"]),
        ("Viewer", &["use"]),
    ];

    for (i, (role, names)) in expected.iter().enumerate() {
        let user = person(role, &format!("person{i}@delacruz.test")).await?;
        fixtures::member(company, user.id, role).await?;
        let abilities = abilities::of(company, user.id).await?;
        assert_eq!(abilities.names(), *names, "the {role} preset");
        for ability in Ability::ALL {
            assert_eq!(
                abilities.has(ability),
                names.contains(&ability.name()),
                "{role} and {ability:?}"
            );
        }
    }

    // Someone who is not a member has no ability there.
    let outsider = person("Outsider", "outsider@elsewhere.test").await?;
    assert_eq!(abilities::of(company, outsider.id).await?, Abilities::NONE);

    Ok(())
}

/// The same person can hold different roles in different companies: the
/// abilities are those of the company asked about.
#[laravel::test]
async fn abilities_belong_to_the_membership(_app: Application) -> laravel::Result<()> {
    let a = fixtures::company("Dela Cruz Trading", "dela-cruz").await?;
    let b = fixtures::company("Dela Cruz Trading Corp", "dela-cruz-corp").await?;
    let maria = person("Maria Santos", "maria@bookkeeping.test").await?;
    fixtures::member(a, maria.id, "Admin").await?;
    fixtures::member(b, maria.id, "Viewer").await?;

    assert!(abilities::of(a, maria.id).await?.has(Ability::Admin));
    let in_b = abilities::of(b, maria.id).await?;
    assert_eq!(in_b.names(), ["use"]);
    assert!(in_b.require(Ability::Download, maria.id, b).await.is_err());
    assert!(in_b.require(Ability::Use, maria.id, b).await.is_ok());

    Ok(())
}

#[laravel::test]
fn ability_names_round_trip_and_unknown_names_fail(_app: Application) {
    for ability in Ability::ALL {
        assert_eq!(Ability::from_name(ability.name()), Some(ability));
    }
    assert_eq!(Ability::from_name("superuser"), None);
    assert!(Abilities::from_names(["use", "superuser"]).is_err());
    let abilities = Abilities::from_names(["download", "use"]).expect("known names");
    assert_eq!(abilities.names(), ["use", "download"]);
    assert_eq!(
        serde_json::to_value(abilities).expect("serialises"),
        json!({ "use": true, "download": true, "export": false, "admin": false, "inbox_review": false, "connect": false })
    );
}

/// The Roles page and the Activity log name each ability in these words, and
/// someone refused is told what their role lacks.
#[laravel::test]
async fn people_read_what_an_ability_is_and_what_they_lack(
    app: Application,
) -> laravel::Result<()> {
    assert_eq!(
        Ability::ALL.map(Ability::label),
        [
            "Work here",
            "Download originals",
            "Export",
            "Run the company",
            "Review everyone’s Inbox",
            "Connect other software",
        ]
    );
    let company = fixtures::company("Dela Cruz Trading", "dela-cruz").await?;
    let vera = person("Vera Cruz", "vera@dela-cruz.test").await?;
    fixtures::member(company, vera.id, "Viewer").await?;
    let refused = app
        .get("/people")
        .acting_as(&vera)
        .with_session(json!({ "company_id": company.to_string() }))
        .await;
    refused.assert_forbidden();
    assert!(refused.text().contains("Only company admins can do this."));
    Ok(())
}

/// Pages receive `auth.can` for the current company, so they can leave out
/// buttons the person may not use; it changes with the company.
#[laravel::test]
async fn pages_are_told_what_the_person_may_do(app: Application) -> laravel::Result<()> {
    let a = fixtures::company("Dela Cruz Trading", "dela-cruz").await?;
    let b = fixtures::company("Dela Cruz Trading Corp", "dela-cruz-corp").await?;
    let maria = person("Maria Santos", "maria@bookkeeping.test").await?;
    fixtures::member(a, maria.id, "Admin").await?;
    fixtures::member(b, maria.id, "Viewer").await?;

    let working_in = |company: Ulid| json!({ "company_id": company.to_string() });

    app.get("/inbox")
        .acting_as(&maria)
        .with_session(working_in(a))
        .await
        .assert_inertia()
        .equals("company", "Dela Cruz Trading")
        .equals("auth.can.admin", true)
        .equals("auth.can.download", true)
        .equals("auth.can.inbox_review", true);

    app.get("/inbox")
        .acting_as(&maria)
        .with_session(working_in(b))
        .await
        .assert_inertia()
        .equals("company", "Dela Cruz Trading Corp")
        .equals("auth.can.use", true)
        .equals("auth.can.admin", false)
        .equals("auth.can.download", false)
        .equals("auth.can.export", false)
        .equals("auth.can.inbox_review", false);

    // A guest has no abilities.
    app.get("/login")
        .await
        .assert_inertia()
        .equals("auth.can.use", false)
        .equals("auth.can.admin", false);

    Ok(())
}

/// Every page names the company being worked in, for the sidebar (D-142):
/// the one chosen, with the person's other companies for the switcher
/// (W1.5, D-146), and none for staff or guests.
#[laravel::test]
async fn pages_name_the_company_being_worked_in(app: Application) -> laravel::Result<()> {
    let a = fixtures::company("Dela Cruz Trading", "dela-cruz").await?;
    let b = fixtures::company("Dela Cruz Trading Corp", "dela-cruz-corp").await?;
    let maria = person("Maria Santos", "maria@bookkeeping.test").await?;
    fixtures::member(a, maria.id, "Admin").await?;
    fixtures::member(b, maria.id, "Viewer").await?;
    let sam = fixtures::staff("Sam Cruz", "sam@recordant.test").await?;

    for (company, name, other, other_name) in [
        (a, "Dela Cruz Trading", b, "Dela Cruz Trading Corp"),
        (b, "Dela Cruz Trading Corp", a, "Dela Cruz Trading"),
    ] {
        app.get("/account")
            .acting_as(&maria)
            .with_session(json!({ "company_id": company.to_string() }))
            .await
            .assert_inertia()
            .equals(
                "auth.company",
                json!({
                    "id": company.to_string(),
                    "name": name,
                    "others": [{ "id": other.to_string(), "name": other_name }],
                    "projects": { "one": "Project", "many": "Projects" },
                    "unread": 0,
                    "to_file": 0,
                    "readable_until": null,
                    "support_until": null,
                }),
            );
    }

    // Someone in one company has no others to switch to.
    let jose = person("Jose Reyes", "jose@delacruz.test").await?;
    fixtures::member(a, jose.id, "Staff").await?;
    app.get("/account")
        .acting_as(&jose)
        .await
        .assert_inertia()
        .equals("auth.company.id", a.to_string())
        .has_count("auth.company.others", 0);
    app.get("/account")
        .acting_as(&sam)
        .await
        .assert_inertia()
        .equals("auth.company", serde_json::Value::Null);
    app.get("/login")
        .await
        .assert_inertia()
        .equals("auth.company", serde_json::Value::Null);

    Ok(())
}
