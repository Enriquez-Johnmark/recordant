//! W1.4: invitations as the database keeps them (D-145). A company sees only
//! its own invitations; an invitation's role is its own company's; one open
//! invitation per address; a link's token names only an active company; and
//! the console can invite, re-send and cancel only a company's first admin.
//! Refusals run as the app's and the console's roles, because the tests'
//! own connection is a superuser that skips row-level security.

use app::tenancy;
use app::testing::fixtures;
use laravel::db;
use laravel::str::{self, Ulid};
use laravel::testing::prelude::*;

/// The reason must be the expected one: any error is not enough.
#[track_caller]
fn refused<T: std::fmt::Debug>(result: laravel::Result<T>, reason: &str) {
    match result {
        Ok(value) => panic!("expected a refusal ({reason}), but it succeeded: {value:?}"),
        Err(error) => {
            let message = format!("{error:#}");
            assert!(
                message.contains(reason),
                "expected a refusal containing {reason:?}, got: {message}"
            );
        }
    }
}

/// A token's stored form: 64 hexadecimal characters.
fn hash(n: u32) -> String {
    format!("{n:064x}")
}

/// An open invitation written as the test's connection, the way the app
/// would write it inside the guard.
async fn invite(
    company: Ulid,
    email: &str,
    role: &str,
    by: i64,
    token: &str,
) -> laravel::Result<Ulid> {
    let id = str::ulid();
    let added = db::query!(
        "INSERT INTO invitations (company_id, id, email, name, role_id, token_hash, invited_by, sent_at, expires_at)
         SELECT {company}, {id}, {email}, 'Someone', r.id, {token}, {by}, now(), now() + interval '7 days'
         FROM roles r WHERE r.company_id = {company} AND r.name = {role}"
    )
    .insert()
    .await?;
    assert_eq!(added.rows_affected(), 1, "no role named {role}");
    Ok(id)
}

struct Two {
    acme: Ulid,
    bravo: Ulid,
    alice: i64,
    bob: i64,
}

async fn two_companies() -> laravel::Result<Two> {
    let acme = fixtures::company("Acme Law", "acme").await?;
    let bravo = fixtures::company("Bravo Builders", "bravo").await?;
    let alice = fixtures::user("Alice", "alice@acme.test").await?.id;
    let bob = fixtures::user("Bob", "bob@bravo.test").await?.id;
    fixtures::member(acme, alice, "Admin").await?;
    fixtures::member(bravo, bob, "Admin").await?;
    Ok(Two {
        acme,
        bravo,
        alice,
        bob,
    })
}

#[laravel::test]
async fn a_company_sees_and_changes_only_its_own_invitations(
    _app: Application,
) -> laravel::Result<()> {
    let two = two_companies().await?;
    // The same address invited by both companies: only the company filter
    // tells them apart.
    let acme_invite = invite(two.acme, "maria@example.test", "Staff", two.alice, &hash(1)).await?;
    let bravo_invite = invite(two.bravo, "maria@example.test", "Staff", two.bob, &hash(2)).await?;

    let (seen, changed) = tenancy::within(two.acme, async |tx| {
        let seen: Vec<Ulid> = db::query!(tx, "SELECT id FROM invitations ORDER BY id")
            .select()
            .await?
            .iter()
            .map(|row| row.try_get::<Ulid>("id"))
            .collect::<laravel::Result<_>>()?;
        let changed = db::query!(
            tx,
            "UPDATE invitations SET cancelled_at = now() WHERE id = {bravo_invite}"
        )
        .update()
        .await?;
        Ok((seen, changed))
    })
    .await?;
    assert_eq!(seen, [acme_invite]);
    assert_eq!(changed, 0, "company A cancelled company B's invitation");

    // Nor can company A write an invitation into company B.
    let bravo = two.bravo;
    let alice = two.alice;
    refused(
        tenancy::within(two.acme, async |tx| {
            let id = str::ulid();
            let token = hash(3);
            db::query!(
                tx,
                "INSERT INTO invitations (company_id, id, email, name, role_id, token_hash, invited_by, sent_at, expires_at)
                 VALUES ({bravo}, {id}, 'x@example.test', 'X', {id}, {token}, {alice}, now(), now() + interval '1 day')"
            )
            .insert()
            .await
        })
        .await,
        "row-level security",
    );

    Ok(())
}

#[laravel::test]
async fn an_invitation_gets_a_role_of_its_own_company(_app: Application) -> laravel::Result<()> {
    let two = two_companies().await?;
    let bravo = two.bravo;
    let bravo_admin: Ulid =
        db::query!("SELECT id FROM roles WHERE company_id = {bravo} AND name = 'Admin'")
            .scalar()
            .await?
            .expect("the Admin preset");
    let acme = two.acme;
    let alice = two.alice;

    refused(
        tenancy::within(acme, async |tx| {
            let id = str::ulid();
            let token = hash(1);
            db::query!(
                tx,
                "INSERT INTO invitations (company_id, id, email, name, role_id, token_hash, invited_by, sent_at, expires_at)
                 VALUES ({acme}, {id}, 'x@example.test', 'X', {bravo_admin}, {token}, {alice}, now(), now() + interval '1 day')"
            )
            .insert()
            .await
        })
        .await,
        "invitations_role_fkey",
    );

    Ok(())
}

#[laravel::test]
async fn an_address_has_one_open_invitation_per_company(_app: Application) -> laravel::Result<()> {
    let two = two_companies().await?;
    let first = invite(two.acme, "maria@example.test", "Staff", two.alice, &hash(1)).await?;

    refused(
        invite(
            two.acme,
            "maria@example.test",
            "Viewer",
            two.alice,
            &hash(2),
        )
        .await,
        "invitations_one_open_per_address",
    );

    // Once the first one is cancelled, the address can be invited again.
    db::query!("UPDATE invitations SET cancelled_at = now() WHERE id = {first}")
        .update()
        .await?;
    invite(
        two.acme,
        "maria@example.test",
        "Viewer",
        two.alice,
        &hash(2),
    )
    .await?;

    // Addresses are stored as typed in lower case, so "Maria@" is the same.
    refused(
        invite(two.acme, "Maria@example.test", "Staff", two.alice, &hash(3)).await,
        "invitations_email_check",
    );

    Ok(())
}

/// Run `sql` as the web app's role with no company set, the way a link is
/// opened, and read one value.
async fn as_app_scalar(sql: String) -> laravel::Result<Option<String>> {
    db::transaction(async move |tx| {
        db::query!(tx, "SET LOCAL ROLE recordant_app")
            .statement()
            .await?;
        let value: Option<Option<String>> = tx.query(&*sql.leak()).scalar().await?;
        // Each test runs in one outer transaction, so put the role back.
        db::query!(tx, "SET LOCAL ROLE NONE").statement().await?;
        Ok(value.flatten())
    })
    .await
}

#[laravel::test]
async fn a_token_names_only_its_own_active_company(_app: Application) -> laravel::Result<()> {
    let two = two_companies().await?;
    invite(two.acme, "maria@example.test", "Staff", two.alice, &hash(1)).await?;
    invite(two.bravo, "maria@example.test", "Staff", two.bob, &hash(2)).await?;

    let lookup = |n: u32| format!("SELECT invitation_company('{}')::text", hash(n));
    assert_eq!(as_app_scalar(lookup(1)).await?, Some(two.acme.to_string()));
    assert_eq!(as_app_scalar(lookup(2)).await?, Some(two.bravo.to_string()));
    assert_eq!(as_app_scalar(lookup(3)).await?, None, "an unknown token");

    // A suspended company's links lead nowhere.
    let acme = two.acme;
    db::query!("UPDATE companies SET status = 'suspended', suspended_at = now() WHERE id = {acme}")
        .update()
        .await?;
    assert_eq!(as_app_scalar(lookup(1)).await?, None);

    // Without the lookup, the app's role reads no invitation at all.
    refused(
        as_app_scalar("SELECT count(*)::text FROM invitations".to_owned()).await,
        "no company is set",
    );

    Ok(())
}

/// Run `sql` as the web app's role with no company set, as the console does.
async fn console(sql: String) -> laravel::Result<Vec<db::Row>> {
    db::transaction(async move |tx| {
        db::query!(tx, "SET LOCAL ROLE recordant_app")
            .statement()
            .await?;
        let rows = tx.query(&*sql.leak()).select().await?;
        db::query!(tx, "SET LOCAL ROLE NONE").statement().await?;
        Ok(rows)
    })
    .await
}

async fn invite_first_admin(company: Ulid, staff: i64, n: u32) -> laravel::Result<String> {
    let id = str::ulid();
    let rows = console(format!(
        "SELECT console_invite_first_admin('{company}', '{id}', 'maria@example.test', 'Maria Santos', '{}', {staff}, now(), now() + interval '7 days') AS outcome",
        hash(n)
    ))
    .await?;
    rows[0].try_get::<String>("outcome")
}

#[laravel::test]
async fn the_console_invites_a_first_admin_only_where_nobody_is_a_member(
    _app: Application,
) -> laravel::Result<()> {
    let two = two_companies().await?;
    let sam = fixtures::staff("Sam", "sam@recordant.test").await?.id;
    let empty = fixtures::company("Dela Cruz Trading", "dela-cruz").await?;

    assert_eq!(invite_first_admin(empty, sam, 1).await?, "sent");
    assert_eq!(
        invite_first_admin(empty, sam, 2).await?,
        "invited",
        "a second open invitation"
    );
    assert_eq!(invite_first_admin(two.acme, sam, 3).await?, "has_members");
    assert_eq!(invite_first_admin(str::ulid(), sam, 4).await?, "missing");

    let paused = fixtures::company("Paused Co", "paused").await?;
    db::query!(
        "UPDATE companies SET status = 'suspended', suspended_at = now() WHERE id = {paused}"
    )
    .update()
    .await?;
    assert_eq!(invite_first_admin(paused, sam, 5).await?, "suspended");

    // The invitation is for the company's Admin role, marked as ours, and
    // the company's log says so.
    let row = db::query!(
        "SELECT i.email, r.name AS role, i.by_staff, i.invited_by
         FROM invitations i JOIN roles r ON r.company_id = i.company_id AND r.id = i.role_id
         WHERE i.company_id = {empty}"
    )
    .select_one()
    .await?
    .expect("an invitation");
    assert_eq!(row.try_get::<String>("email")?, "maria@example.test");
    assert_eq!(row.try_get::<String>("role")?, "Admin");
    assert!(row.try_get::<bool>("by_staff")?);
    assert_eq!(row.try_get::<i64>("invited_by")?, sam);

    let logged = db::query!(
        "SELECT l.action, l.actor_id, p.payload::text AS detail
         FROM activity_log l LEFT JOIN activity_payloads p ON p.company_id = l.company_id AND p.entry_id = l.id
         WHERE l.company_id = {empty}"
    )
    .select()
    .await?;
    assert_eq!(logged.len(), 1);
    assert_eq!(logged[0].try_get::<String>("action")?, "invitation.sent");
    assert_eq!(logged[0].try_get::<i64>("actor_id")?, sam);
    assert_eq!(
        logged[0].try_get::<String>("detail")?,
        r#"{"by": "staff", "role": "Admin", "email": "maria@example.test"}"#
    );

    // Nothing was written for the companies that were refused.
    let others: Option<i64> =
        db::query!("SELECT count(*) FROM invitations WHERE company_id <> {empty}")
            .scalar()
            .await?;
    assert_eq!(others, Some(0));

    Ok(())
}

#[laravel::test]
async fn the_console_resends_and_cancels_only_a_first_admin_invitation(
    _app: Application,
) -> laravel::Result<()> {
    let two = two_companies().await?;
    let sam = fixtures::staff("Sam", "sam@recordant.test").await?.id;
    let empty = fixtures::company("Dela Cruz Trading", "dela-cruz").await?;
    invite_first_admin(empty, sam, 1).await?;
    // A company admin's invitation, which the console must not touch.
    let admins = invite(two.acme, "joe@example.test", "Staff", two.alice, &hash(9)).await?;

    let resend = |company: Ulid, n: u32| {
        format!(
            "SELECT invitee_email, invitee_name FROM console_resend_first_admin('{company}', '{}', {sam}, now(), now() + interval '7 days')",
            hash(n)
        )
    };
    let rows = console(resend(empty, 2)).await?;
    assert_eq!(rows.len(), 1);
    assert_eq!(
        rows[0].try_get::<String>("invitee_email")?,
        "maria@example.test"
    );
    assert_eq!(rows[0].try_get::<String>("invitee_name")?, "Maria Santos");
    let token: Option<String> =
        db::query!("SELECT token_hash FROM invitations WHERE company_id = {empty}")
            .scalar()
            .await?;
    assert_eq!(
        token,
        Some(hash(2)),
        "re-sending replaces the token, ending the old link"
    );

    assert!(console(resend(two.acme, 3)).await?.is_empty());
    let untouched: Option<String> =
        db::query!("SELECT token_hash FROM invitations WHERE id = {admins}")
            .scalar()
            .await?;
    assert_eq!(untouched, Some(hash(9)));

    // The console's role itself sees only our staff's invitations, whatever
    // a console function asks for.
    let reached = db::transaction(async |tx| {
        db::query!(tx, "SET LOCAL ROLE recordant_console")
            .statement()
            .await?;
        let reached = db::query!(
            tx,
            "UPDATE invitations SET cancelled_at = now() WHERE id = {admins}"
        )
        .update()
        .await?;
        db::query!(tx, "SET LOCAL ROLE NONE").statement().await?;
        Ok(reached)
    })
    .await?;
    assert_eq!(
        reached, 0,
        "the console's role reached a company admin's invitation"
    );

    let cancel = |company: Ulid| {
        format!("SELECT console_cancel_first_admin('{company}', {sam}, now()) AS found")
    };
    assert!(!console(cancel(two.acme)).await?[0].try_get::<bool>("found")?);
    let open: Option<Option<String>> =
        db::query!("SELECT cancelled_at::text FROM invitations WHERE id = {admins}")
            .scalar()
            .await?;
    assert_eq!(
        open.flatten(),
        None,
        "the console cancelled a company admin's invitation"
    );

    assert!(console(cancel(empty)).await?[0].try_get::<bool>("found")?);
    assert!(
        !console(cancel(empty)).await?[0].try_get::<bool>("found")?,
        "cancelled twice"
    );
    assert!(
        console(resend(empty, 4)).await?.is_empty(),
        "re-sent after cancelling"
    );

    let actions: Vec<String> = db::query!(
        "SELECT l.action FROM activity_log l WHERE l.company_id = {empty}
         ORDER BY (SELECT c.position FROM activity_chain c WHERE c.company_id = l.company_id AND c.entry_id = l.id)"
    )
    .select()
    .await?
    .iter()
    .map(|row| row.try_get::<String>("action"))
    .collect::<laravel::Result<_>>()?;
    assert_eq!(
        actions,
        [
            "invitation.sent",
            "invitation.resent",
            "invitation.cancelled"
        ]
    );
    let acme = two.acme;
    let acme_log: Option<i64> =
        db::query!("SELECT count(*) FROM activity_log WHERE company_id = {acme}")
            .scalar()
            .await?;
    let acme_log = acme_log.unwrap_or_default();
    assert_eq!(acme_log, 0);

    Ok(())
}

#[laravel::test]
async fn the_console_lists_open_first_admin_invitations_without_the_address(
    _app: Application,
) -> laravel::Result<()> {
    let two = two_companies().await?;
    let sam = fixtures::staff("Sam", "sam@recordant.test").await?.id;
    let empty = fixtures::company("Dela Cruz Trading", "dela-cruz").await?;
    let cancelled = fixtures::company("Cancelled Co", "cancelled-co").await?;
    invite_first_admin(empty, sam, 1).await?;
    invite_first_admin(cancelled, sam, 2).await?;
    console(format!(
        "SELECT console_cancel_first_admin('{cancelled}', {sam}, now())"
    ))
    .await?;
    invite(two.acme, "joe@example.test", "Staff", two.alice, &hash(9)).await?;

    let rows = console("SELECT * FROM console_admin_invitations()".to_owned()).await?;
    let companies: Vec<Ulid> = rows
        .iter()
        .map(|row| row.try_get::<Ulid>("company_id"))
        .collect::<laravel::Result<_>>()?;
    assert_eq!(companies, [empty]);

    Ok(())
}
