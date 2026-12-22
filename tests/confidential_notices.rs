//! W7.1 (D-165): when an admin's change to a person lets them into a
//! Confidential folder, the people who manage it are told: another role, a
//! person invited into one, a reactivation. Nobody is told of a folder they
//! may not know of, nor of one that was open before.

mod support;

use app::invitations::{self, Joining};
use app::mail::ConfidentialFolderOpened;
use app::members;
use app::models::User;
use app::roles;
use app::testing::{fixtures, reentered};
use laravel::db;
use laravel::hash::Password;
use laravel::mail::MailFake;
use laravel::str::{self, Ulid};
use laravel::testing::prelude::*;
use support::folders::{Office, office};

/// A role of company A's that opens the Confidential folder Personnel.
async fn payroll_role(office: &Office) -> laravel::Result<Ulid> {
    let a = office.pair.a.company;
    let role = fixtures::role(a, "Payroll clerk", &["use"]).await?;
    fixtures::grant_role(a, office.personnel, "Payroll clerk", "contribute").await?;
    Ok(role)
}

/// (address, what it says) of each email queued, by address.
fn told(mail: &MailFake) -> Vec<(String, Vec<String>)> {
    let mut told: Vec<(String, Vec<String>)> = mail
        .queued::<ConfidentialFolderOpened>()
        .iter()
        .map(|queued| {
            let email = queued.mailable();
            let to = [
                "jose@delacruz.test",
                "rosa@delacruz.test",
                "maria@bookkeeping.test",
                "pia@delacruz.test",
                "vera@delacruz.test",
            ]
            .into_iter()
            .find(|address| queued.has_to(*address))
            .unwrap_or("someone else");
            let mut lines = vec![email.what.clone()];
            lines.extend(email.folders.clone());
            (to.to_owned(), lines)
        })
        .collect();
    told.sort();
    told
}

fn one(to: &str, what: &str, folder: &str) -> (String, Vec<String>) {
    (to.to_owned(), vec![what.to_owned(), folder.to_owned()])
}

#[laravel::test]
async fn another_role_that_opens_one_is_told_to_its_managers(
    _app: Application,
) -> laravel::Result<()> {
    let mail = laravel::mail::fake();
    let office = office().await?;
    let a = office.pair.a.company;
    let admin = office.pair.both.id;
    let clerk = payroll_role(&office).await?;

    roles::change_member_role(&reentered(), a, admin, office.pia.id, clerk).await?;
    let what = "Maria Santos changed the role of Pia Lim to Payroll clerk";
    assert_eq!(
        told(&mail),
        [one("jose@delacruz.test", what, "Personnel (Contribute)")]
    );
    mail.assert_queued_where::<ConfidentialFolderOpened>(|queued| {
        queued.subject() == "Someone can now open a Confidential folder"
            && queued.html().is_some_and(|html| {
                html.contains("Personnel (Contribute)")
                    && html.contains("Hello Jose Reyes")
                    && html.contains("at Dela Cruz Trading on")
            })
    });

    // One that opens nothing new is not news: Jose already manages it, and
    // Pia already could open it.
    roles::change_member_role(&reentered(), a, admin, office.jose.id, clerk).await?;
    let other = fixtures::role(a, "Second clerk", &["use"]).await?;
    fixtures::grant_role(a, office.personnel, "Second clerk", "view").await?;
    roles::change_member_role(&reentered(), a, admin, office.pia.id, other).await?;
    assert_eq!(told(&mail).len(), 1);
    // A refused change tells nobody.
    let own = roles::change_member_role(&reentered(), a, admin, admin, clerk).await;
    assert!(own.is_err());
    assert_eq!(told(&mail).len(), 1);
    Ok(())
}

/// The role's own managers include the admin who did it and the person let
/// in: neither is told. With nobody else, the other admins are, by the name
/// of the folder at the top.
#[laravel::test]
async fn with_no_other_manager_the_admins_are_told_only_what_they_may_know(
    _app: Application,
) -> laravel::Result<()> {
    let mail = laravel::mail::fake();
    let office = office().await?;
    let a = office.pair.a.company;
    let admin = office.pair.both.id;
    let rosa = fixtures::user("Rosa Cruz", "rosa@delacruz.test").await?;
    fixtures::member(a, rosa.id, "Admin").await?;
    // Inside Personnel, with a list of its own that only a role is on.
    let cases = fixtures::folder(a, Some(office.personnel), "Cases", true).await?;
    let lead = fixtures::role(a, "Case lead", &["use"]).await?;
    fixtures::grant_role(a, cases, "Case lead", "manage").await?;

    roles::change_member_role(&reentered(), a, admin, office.pia.id, lead).await?;
    let what = "Maria Santos changed the role of Pia Lim to Case lead";
    assert_eq!(
        told(&mail),
        [one("rosa@delacruz.test", what, "Personnel (Manage)")]
    );
    // From now on Pia manages it, and is the one to tell.
    roles::change_member_role(&reentered(), a, admin, office.vera.id, lead).await?;
    let what = "Maria Santos changed the role of Vera Cruz to Case lead";
    assert_eq!(
        told(&mail)[0],
        one("pia@delacruz.test", what, "Cases (Manage)")
    );
    assert_eq!(told(&mail).len(), 2);
    // Once Pia is deactivated she is told nothing: Vera is.
    members::deactivate(&reentered(), a, admin, office.pia.id).await?;
    roles::change_member_role(&reentered(), a, admin, office.jose.id, lead).await?;
    let what = "Maria Santos changed the role of Jose Reyes to Case lead";
    assert!(told(&mail).contains(&one("vera@delacruz.test", what, "Cases (Manage)")));
    assert_eq!(told(&mail).len(), 3, "{:?}", told(&mail));
    Ok(())
}

/// An invitation into such a role is told once the person is in, whether
/// they are new or have an account; the one who invited them is not.
#[laravel::test]
async fn someone_invited_into_one_is_told_when_they_join(_app: Application) -> laravel::Result<()> {
    let mail = laravel::mail::fake();
    let office = office().await?;
    let a = office.pair.a.company;
    let clerk = payroll_role(&office).await?;
    let invite = async |email: &str, name: &str| -> laravel::Result<String> {
        let token = str::random(40);
        let hash = invitations::hash(&token);
        let (id, admin) = (str::ulid(), office.pair.both.id);
        db::query!(
            "INSERT INTO invitations (company_id, id, email, name, role_id, token_hash, invited_by, sent_at, expires_at)
             VALUES ({a}, {id}, {email}, {name}, {clerk}, {hash}, {admin}, now(), now() + interval '7 days')"
        )
        .insert()
        .await?;
        Ok(token)
    };

    let token = invite("ana@example.test", "Ana Reyes").await?;
    assert!(told(&mail).is_empty());
    let ana = invitations::accept_as_new_person(
        &token,
        "Ana Reyes",
        &Password::from("a long new passphrase"),
    )
    .await?;
    assert!(ana.is_some());
    let what = "Ana Reyes joined as Payroll clerk, invited by Maria Santos";
    assert_eq!(
        told(&mail),
        [one("jose@delacruz.test", what, "Personnel (Contribute)")]
    );

    let ben: User = fixtures::user("Ben Uy", "ben@example.test").await?;
    let token = invite("ben@example.test", "Ben").await?;
    let joining = invitations::join(&token, &ben).await?;
    assert!(matches!(joining, Joining::Joined { .. }), "{joining:?}");
    let what = "Ben Uy joined as Payroll clerk, invited by Maria Santos";
    assert!(told(&mail).contains(&one("jose@delacruz.test", what, "Personnel (Contribute)")));
    assert_eq!(told(&mail).len(), 2);
    Ok(())
}

#[laravel::test]
async fn reactivating_someone_who_could_open_one_is_told(_app: Application) -> laravel::Result<()> {
    let mail = laravel::mail::fake();
    let office = office().await?;
    let a = office.pair.a.company;
    let admin = office.pair.both.id;
    let clerk = payroll_role(&office).await?;
    // A role given to someone deactivated opens nothing yet.
    members::deactivate(&reentered(), a, admin, office.pia.id).await?;
    roles::change_member_role(&reentered(), a, admin, office.pia.id, clerk).await?;
    assert!(told(&mail).is_empty());

    members::reactivate(&reentered(), a, admin, office.pia.id).await?;
    let what = "Maria Santos reactivated Pia Lim";
    assert_eq!(
        told(&mail),
        [one("jose@delacruz.test", what, "Personnel (Contribute)")]
    );
    Ok(())
}

/// The warning before the only manager is deactivated names the folders an
/// admin may know of, never one inside.
#[laravel::test]
async fn the_only_manager_of_one_is_known_before_they_leave(
    _app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let cases = fixtures::folder(a, Some(office.personnel), "Cases", true).await?;
    fixtures::grant_person(a, cases, office.pia.id, "manage").await?;
    let alone = async || app::tenancy::within(a, async |tx| members::only_managers(tx).await).await;

    let only = |user_id| members::OnlyManager {
        user_id,
        folder: "Personnel".to_owned(),
    };
    assert_eq!(alone().await?, [only(office.jose.id)]);
    // With a second manager nobody is alone; one who is deactivated, or who
    // only sees it, does not count.
    fixtures::grant_person(a, office.personnel, office.vera.id, "view").await?;
    assert_eq!(alone().await?, [only(office.jose.id)]);
    fixtures::grant_person(a, office.personnel, office.pia.id, "manage").await?;
    assert_eq!(alone().await?, []);
    members::deactivate(&reentered(), a, office.pair.both.id, office.pia.id).await?;
    assert_eq!(alone().await?, [only(office.jose.id)]);
    Ok(())
}
