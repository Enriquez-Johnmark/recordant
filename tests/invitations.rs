//! W1.4: invitations (D-145), through `app::invitations`. Sending, the email
//! and its link, re-sending, cancelling, the limits, the log, accepting as a
//! new person or with an account, and the console's first-admin invitation.
//! Company A's link never grants company B: the look-alike pair has one
//! admin in both companies, so only the company filter keeps them apart.

use app::invitations::{self, InvitationEmail, Joining};
use app::models::User;
use app::testing::{fixtures, look_alike, reentered};
use laravel::db;
use laravel::hash::{self, Password};
use laravel::mail;
use laravel::str::{self, Ulid};
use laravel::testing::prelude::*;
use laravel::validation::InvalidInput;

/// The message a validation error gives `field`.
#[track_caller]
fn invalid<T: std::fmt::Debug>(result: laravel::Result<T>, field: &str) -> String {
    let error = result.expect_err("expected a validation error");
    let errors = error
        .downcast_ref::<InvalidInput>()
        .unwrap_or_else(|| panic!("expected a validation error, got: {error:#}"))
        .errors();
    errors
        .get(field)
        .and_then(|messages| messages.first())
        .unwrap_or_else(|| panic!("no error for {field}: {errors:?}"))
        .clone()
}

#[track_caller]
fn status<T: std::fmt::Debug>(result: laravel::Result<T>) -> u16 {
    result.expect_err("expected a refusal").status().as_u16()
}

async fn role(company: Ulid, name: &str) -> laravel::Result<Ulid> {
    let id: Option<Ulid> =
        db::query!("SELECT id FROM roles WHERE company_id = {company} AND name = {name}")
            .scalar()
            .await?;
    Ok(id.expect("a preset role"))
}

/// The token in the last invitation email queued.
fn last_token(mail: &mail::MailFake) -> String {
    let queued = mail.queued::<InvitationEmail>();
    let email = queued.last().expect("an invitation email");
    email
        .mailable()
        .url
        .rsplit('/')
        .next()
        .expect("a token")
        .to_owned()
}

async fn log(company: Ulid) -> laravel::Result<Vec<(String, Option<i64>, String)>> {
    let rows = db::query!(
        "SELECT l.action, l.actor_id, p.payload::text AS detail
         FROM activity_log l LEFT JOIN activity_payloads p ON p.company_id = l.company_id AND p.entry_id = l.id
         WHERE l.company_id = {company} AND l.action LIKE 'invitation.%'
         ORDER BY (SELECT c.position FROM activity_chain c WHERE c.company_id = l.company_id AND c.entry_id = l.id)"
    )
    .select()
    .await?;
    rows.iter()
        .map(|row| {
            Ok((
                row.try_get("action")?,
                row.try_get("actor_id")?,
                row.try_get("detail")?,
            ))
        })
        .collect()
}

#[laravel::test]
async fn an_admin_invites_and_the_email_carries_a_working_link(
    _app: Application,
) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let staff = role(pair.a.company, "Staff").await?;
    let mail = mail::fake();

    invitations::send(
        &reentered(),
        pair.a.company,
        &pair.both,
        "ana@example.test",
        "Ana Cruz",
        staff,
    )
    .await?;

    mail.assert_queued_times::<InvitationEmail>(1);
    mail.assert_queued_where::<InvitationEmail>(|queued| {
        queued.has_to("ana@example.test")
            && queued.subject() == "Maria Santos invited you to Dela Cruz Trading on Recordant"
            && queued.html().is_some_and(|html| {
                html.contains("as Staff") && html.contains("you can ignore this email")
            })
    });

    let token = last_token(&mail);
    let opened = invitations::open(&token).await?.expect("the link works");
    assert_eq!(opened.company, "Dela Cruz Trading");
    assert_eq!(opened.inviter.as_deref(), Some("Maria Santos"));
    assert_eq!(opened.role, "Staff");
    assert_eq!(opened.email, "ana@example.test");
    assert_eq!(opened.name, "Ana Cruz");

    // Only the token's hash is kept.
    let stored: Option<String> = db::query!("SELECT token_hash FROM invitations")
        .scalar()
        .await?;
    assert_eq!(stored, Some(invitations::hash(&token)));
    assert_ne!(stored.as_deref(), Some(token.as_str()));

    assert_eq!(
        log(pair.a.company).await?,
        [(
            "invitation.sent".to_owned(),
            Some(pair.both.id),
            r#"{"by": "admin", "role": "Staff", "email": "ana@example.test"}"#.to_owned()
        )]
    );
    assert!(log(pair.b.company).await?.is_empty());

    Ok(())
}

#[laravel::test]
async fn only_an_admin_invites(_app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let jose = User::with_email(pair.a.colleague_email)
        .await?
        .expect("Jose");
    let staff = role(pair.a.company, "Staff").await?;
    let mail = mail::fake();

    assert_eq!(
        status(
            invitations::send(
                &reentered(),
                pair.a.company,
                &jose,
                "ana@example.test",
                "Ana",
                staff
            )
            .await
        ),
        403
    );
    // Someone of another company is no admin here either.
    let outsider = fixtures::user("Olga", "olga@elsewhere.test").await?;
    assert_eq!(
        status(
            invitations::send(
                &reentered(),
                pair.a.company,
                &outsider,
                "ana@example.test",
                "Ana",
                staff
            )
            .await
        ),
        403
    );
    mail.assert_nothing_sent();
    let count: Option<i64> = db::query!("SELECT count(*) FROM invitations")
        .scalar()
        .await?;
    assert_eq!(count, Some(0));

    Ok(())
}

#[laravel::test]
async fn members_invited_addresses_and_other_companies_roles_are_refused(
    _app: Application,
) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let staff = role(pair.a.company, "Staff").await?;
    let send = |email: &'static str, role: Ulid| {
        let admin = pair.both.clone();
        let company = pair.a.company;
        async move { invitations::send(&reentered(), company, &admin, email, "Someone", role).await }
    };

    assert_eq!(
        invalid(send(pair.a.colleague_email, staff).await, "email"),
        invitations::ALREADY_MEMBER
    );
    // Company B's colleague is no member of A: they may be invited.
    send(pair.b.colleague_email, staff).await?;
    assert_eq!(
        invalid(send(pair.b.colleague_email, staff).await, "email"),
        invitations::ALREADY_INVITED
    );
    let b_staff = role(pair.b.company, "Staff").await?;
    assert_eq!(
        invalid(send("ana@example.test", b_staff).await, "role"),
        invitations::NO_SUCH_ROLE
    );

    Ok(())
}

#[laravel::test]
async fn a_company_has_at_most_fifty_open_invitations(_app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let company = pair.a.company;
    let staff = role(company, "Staff").await?;
    let admin = pair.both.id;
    // 49 open, one cancelled and one expired: those two do not count.
    db::query!(
        "INSERT INTO invitations (company_id, id, email, name, role_id, token_hash, invited_by, sent_at, expires_at, cancelled_at)
         SELECT {company}, new_ulid(), 'p' || n || '@example.test', 'P', {staff}, md5(n::text) || md5('x' || n),
                {admin}, now(), now() + interval '7 days', CASE WHEN n = 50 THEN now() END
         FROM generate_series(1, 50) n"
    )
    .insert()
    .await?;
    db::query!(
        "INSERT INTO invitations (company_id, id, email, name, role_id, token_hash, invited_by, sent_at, expires_at)
         VALUES ({company}, new_ulid(), 'old@example.test', 'Old', {staff}, md5('old') || md5('old2'), {admin},
                 now() - interval '8 days', now() - interval '1 day')"
    )
    .insert()
    .await?;

    invitations::send(
        &reentered(),
        company,
        &pair.both,
        "fiftieth@example.test",
        "F",
        staff,
    )
    .await?;
    assert_eq!(
        invalid(
            invitations::send(
                &reentered(),
                company,
                &pair.both,
                "one-more@example.test",
                "O",
                staff
            )
            .await,
            "email"
        ),
        invitations::TOO_MANY_OPEN
    );
    // Company B's count is its own.
    let b_staff = role(pair.b.company, "Staff").await?;
    invitations::send(
        &reentered(),
        pair.b.company,
        &pair.both,
        "one-more@example.test",
        "O",
        b_staff,
    )
    .await?;

    Ok(())
}

#[laravel::test]
async fn one_person_sends_at_most_twenty_an_hour(app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let staff = role(pair.a.company, "Staff").await?;
    let b_staff = role(pair.b.company, "Staff").await?;
    let mail = mail::fake();

    for n in 0..20 {
        // Across both companies: the limit is the person's.
        let (company, role) = if n % 2 == 0 {
            (pair.a.company, staff)
        } else {
            (pair.b.company, b_staff)
        };
        invitations::send(
            &reentered(),
            company,
            &pair.both,
            &format!("p{n}@example.test"),
            "P",
            role,
        )
        .await?;
    }
    assert_eq!(
        invalid(
            invitations::send(
                &reentered(),
                pair.a.company,
                &pair.both,
                "late@example.test",
                "L",
                staff
            )
            .await,
            "email"
        ),
        invitations::TOO_MANY_SENDS
    );
    mail.assert_queued_times::<InvitationEmail>(20);

    // The limit is each person's own: someone else still sends.
    let lea = fixtures::user("Lea", "lea@example.test").await?;
    fixtures::member(pair.a.company, lea.id, "Admin").await?;
    invitations::send(
        &reentered(),
        pair.a.company,
        &lea,
        "hers@example.test",
        "H",
        staff,
    )
    .await?;

    // A refused try does not count toward the limit; an hour later it works.
    app.travel(61.minutes());
    invitations::send(
        &reentered(),
        pair.a.company,
        &pair.both,
        "late@example.test",
        "L",
        staff,
    )
    .await?;

    Ok(())
}

#[laravel::test]
async fn a_link_works_for_seven_days(app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let staff = role(pair.a.company, "Staff").await?;
    let mail = mail::fake();
    invitations::send(
        &reentered(),
        pair.a.company,
        &pair.both,
        "ana@example.test",
        "Ana",
        staff,
    )
    .await?;
    let token = last_token(&mail);

    app.travel((7 * 24 * 60 - 1).minutes());
    assert!(invitations::open(&token).await?.is_some());
    app.travel(2.minutes());
    assert!(
        invitations::open(&token).await?.is_none(),
        "an expired link still works"
    );
    let password = Password::from("a long new passphrase");
    assert_eq!(
        invitations::accept_as_new_person(&token, "Ana", &password).await?,
        None
    );
    assert!(User::with_email("ana@example.test").await?.is_none());

    Ok(())
}

#[laravel::test]
async fn resending_ends_the_old_link_and_restarts_the_days(
    app: Application,
) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let staff = role(pair.a.company, "Staff").await?;
    let mail = mail::fake();
    invitations::send(
        &reentered(),
        pair.a.company,
        &pair.both,
        "ana@example.test",
        "Ana",
        staff,
    )
    .await?;
    let old = last_token(&mail);
    let id: Option<Ulid> = db::query!("SELECT id FROM invitations").scalar().await?;
    let id = id.expect("an invitation");

    app.travel(6.days());
    // Company B cannot reach company A's invitation, though the same admin
    // runs both.
    assert_eq!(
        status(invitations::resend(&reentered(), pair.b.company, &pair.both, id).await),
        404
    );
    invitations::resend(&reentered(), pair.a.company, &pair.both, id).await?;
    let new = last_token(&mail);
    assert_ne!(old, new);
    assert!(
        invitations::open(&old).await?.is_none(),
        "the old link still works"
    );

    app.travel(6.days());
    let opened = invitations::open(&new)
        .await?
        .expect("the new link works for seven more days");
    assert_eq!(opened.email, "ana@example.test");
    mail.assert_queued_times::<InvitationEmail>(2);

    let actions: Vec<String> = log(pair.a.company)
        .await?
        .into_iter()
        .map(|(a, _, _)| a)
        .collect();
    assert_eq!(actions, ["invitation.sent", "invitation.resent"]);
    assert!(log(pair.b.company).await?.is_empty());

    Ok(())
}

#[laravel::test]
async fn cancelling_ends_the_link(_app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let staff = role(pair.a.company, "Staff").await?;
    let mail = mail::fake();
    invitations::send(
        &reentered(),
        pair.a.company,
        &pair.both,
        "ana@example.test",
        "Ana",
        staff,
    )
    .await?;
    let token = last_token(&mail);
    let id: Option<Ulid> = db::query!("SELECT id FROM invitations").scalar().await?;
    let id = id.expect("an invitation");
    let jose = User::with_email(pair.a.colleague_email)
        .await?
        .expect("Jose");

    assert_eq!(
        status(invitations::cancel(pair.b.company, pair.both.id, id).await),
        404
    );
    assert_eq!(
        status(invitations::cancel(pair.a.company, jose.id, id).await),
        403
    );
    assert!(invitations::open(&token).await?.is_some());

    invitations::cancel(pair.a.company, pair.both.id, id).await?;
    assert!(
        invitations::open(&token).await?.is_none(),
        "a cancelled link still works"
    );
    assert_eq!(
        status(invitations::cancel(pair.a.company, pair.both.id, id).await),
        404
    );
    assert_eq!(
        status(invitations::resend(&reentered(), pair.a.company, &pair.both, id).await),
        404
    );

    let entries = log(pair.a.company).await?;
    assert_eq!(entries.len(), 2);
    assert_eq!(
        entries[1],
        (
            "invitation.cancelled".to_owned(),
            Some(pair.both.id),
            r#"{"by": "admin", "role": "Staff", "email": "ana@example.test"}"#.to_owned()
        )
    );
    // The address may be invited again.
    invitations::send(
        &reentered(),
        pair.a.company,
        &pair.both,
        "ana@example.test",
        "Ana",
        staff,
    )
    .await?;

    Ok(())
}

#[laravel::test]
async fn a_new_person_accepts_once_and_joins_only_the_inviting_company(
    _app: Application,
) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let viewer = role(pair.a.company, "Viewer").await?;
    let mail = mail::fake();
    invitations::send(
        &reentered(),
        pair.a.company,
        &pair.both,
        "ana@example.test",
        "Ana",
        viewer,
    )
    .await?;
    let token = last_token(&mail);
    let password = Password::from("a long new passphrase");

    let id = invitations::accept_as_new_person(&token, "Ana Cruz", &password)
        .await?
        .expect("accepted");
    let ana = User::find(id).await?.expect("Ana's account");
    assert_eq!(ana.name, "Ana Cruz");
    assert_eq!(ana.email, "ana@example.test");
    assert!(
        ana.email_verified_at.is_some(),
        "the address is not marked verified"
    );
    assert!(hash::check(&password, &ana.password).await);

    let memberships = db::query!(
        "SELECT m.company_id, r.name AS role FROM memberships m
         JOIN roles r ON r.company_id = m.company_id AND r.id = m.role_id
         WHERE m.user_id = {id}"
    )
    .select()
    .await?;
    assert_eq!(
        memberships.len(),
        1,
        "joined more than the inviting company"
    );
    assert_eq!(
        memberships[0].try_get::<Ulid>("company_id")?,
        pair.a.company
    );
    assert_eq!(memberships[0].try_get::<String>("role")?, "Viewer");

    let accepted = db::query!("SELECT accepted_by FROM invitations")
        .scalar::<Option<i64>>()
        .await?
        .flatten();
    assert_eq!(accepted, Some(id));
    let last = log(pair.a.company).await?.pop().expect("a log entry");
    assert_eq!(
        last,
        (
            "invitation.accepted".to_owned(),
            Some(id),
            r#"{"by": "admin", "role": "Viewer", "email": "ana@example.test"}"#.to_owned()
        )
    );

    // The link works once.
    assert!(invitations::open(&token).await?.is_none());
    assert_eq!(
        invitations::accept_as_new_person(&token, "Someone Else", &password).await?,
        None
    );
    let accounts: Option<i64> =
        db::query!("SELECT count(*) FROM users WHERE email = 'ana@example.test'")
            .scalar()
            .await?;
    assert_eq!(accounts, Some(1));

    Ok(())
}

/// An admin cancels in the moment between reading the link and using it: the
/// link no longer works, and leaves no account behind. Any other failure is
/// never told as that. A test is one transaction, so a trigger cancels here.
#[laravel::test]
async fn a_link_cancelled_while_it_is_used_makes_no_account(
    _app: Application,
) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let viewer = role(pair.a.company, "Viewer").await?;
    let mail = mail::fake();
    invitations::send(
        &reentered(),
        pair.a.company,
        &pair.both,
        "ana@example.test",
        "Ana",
        viewer,
    )
    .await?;
    let token = last_token(&mail);
    let password = Password::from("a long new passphrase");
    assert!(
        invitations::accept_as_new_person(&token, "no\0name", &password)
            .await
            .is_err(),
        "a fault was told as a link that no longer works"
    );

    db::query!(
        "CREATE FUNCTION cancel_meanwhile() RETURNS trigger LANGUAGE plpgsql SECURITY DEFINER AS $$
         BEGIN
             UPDATE invitations SET cancelled_at = now() WHERE email = NEW.email;
             RETURN NEW;
         END $$"
    )
    .statement()
    .await?;
    db::query!(
        "CREATE TRIGGER cancel_meanwhile AFTER INSERT ON users
         FOR EACH ROW WHEN (NEW.email = 'ana@example.test') EXECUTE FUNCTION cancel_meanwhile()"
    )
    .statement()
    .await?;
    assert_eq!(
        invitations::accept_as_new_person(&token, "Ana", &password).await?,
        None
    );
    assert!(User::with_email("ana@example.test").await?.is_none());
    Ok(())
}

#[laravel::test]
async fn an_address_with_an_account_signs_in_to_join(_app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let staff = role(pair.a.company, "Staff").await?;
    let mail = mail::fake();
    // Company B's colleague has an account and is invited into A.
    invitations::send(
        &reentered(),
        pair.a.company,
        &pair.both,
        pair.b.colleague_email,
        "Jose",
        staff,
    )
    .await?;
    let token = last_token(&mail);
    let jose_b = User::with_email(pair.b.colleague_email)
        .await?
        .expect("Jose of B");

    // A new-person acceptance does not take over the account.
    let password = Password::from("a long new passphrase");
    assert_eq!(
        invitations::accept_as_new_person(&token, "Mallory", &password).await?,
        None
    );
    let unchanged = User::find(jose_b.id).await?.expect("Jose");
    assert_eq!(unchanged.name, jose_b.name);
    assert!(invitations::open(&token).await?.is_some());

    // Someone else signed in cannot use it.
    let jose_a = User::with_email(pair.a.colleague_email)
        .await?
        .expect("Jose of A");
    assert_eq!(
        invitations::join(&token, &jose_a).await?,
        Joining::NotForYou
    );
    assert_eq!(
        invitations::join(&token, &pair.both).await?,
        Joining::NotForYou
    );

    // The person it is for joins, once.
    assert_eq!(
        invitations::join(&token, &jose_b).await?,
        Joining::Joined {
            company_id: pair.a.company,
            company: pair.a.name.to_owned(),
        }
    );
    let companies = app::tenancy::company_ids_for(jose_b.id).await?;
    assert!(companies.contains(&pair.a.company));
    assert!(companies.contains(&pair.b.company));
    assert_eq!(companies.len(), 2);
    assert_eq!(invitations::join(&token, &jose_b).await?, Joining::Gone);

    Ok(())
}

#[laravel::test]
async fn joining_verifies_the_address_and_refuses_members_and_staff(
    _app: Application,
) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let staff_role = role(pair.a.company, "Staff").await?;
    let mail = mail::fake();
    let unverified = fixtures::unverified_user("Lea", "lea@example.test").await?;
    let sam = fixtures::staff("Sam", "sam@recordant.test").await?;

    invitations::send(
        &reentered(),
        pair.a.company,
        &pair.both,
        "lea@example.test",
        "Lea",
        staff_role,
    )
    .await?;
    let lea_token = last_token(&mail);
    invitations::send(
        &reentered(),
        pair.a.company,
        &pair.both,
        "sam@recordant.test",
        "Sam",
        staff_role,
    )
    .await?;
    let sam_token = last_token(&mail);

    assert_eq!(invitations::join(&sam_token, &sam).await?, Joining::Staff);
    assert!(app::tenancy::company_ids_for(sam.id).await?.is_empty());

    assert_eq!(
        invitations::join(&lea_token, &unverified).await?,
        Joining::Joined {
            company_id: pair.a.company,
            company: pair.a.name.to_owned(),
        }
    );
    let lea = User::find(unverified.id).await?.expect("Lea");
    assert!(
        lea.email_verified_at.is_some(),
        "joining did not verify the address"
    );

    // Lea is a member now: an invitation that slipped through to her again
    // changes nothing.
    let company = pair.a.company;
    let id = str::ulid();
    let again = invitations::hash("lea-again");
    let admin = pair.both.id;
    let viewer = role(company, "Viewer").await?;
    db::query!(
        "INSERT INTO invitations (company_id, id, email, name, role_id, token_hash, invited_by, sent_at, expires_at)
         VALUES ({company}, {id}, 'lea@example.test', 'Lea', {viewer}, {again}, {admin}, now(), now() + interval '1 day')"
    )
    .insert()
    .await?;
    assert_eq!(
        invitations::join("lea-again", &lea).await?,
        Joining::AlreadyMember
    );
    let role_now: Option<String> = db::query!(
        "SELECT r.name FROM memberships m JOIN roles r ON r.company_id = m.company_id AND r.id = m.role_id
         WHERE m.user_id = {lea.id} AND m.company_id = {company}"
    )
    .scalar()
    .await?;
    assert_eq!(role_now.as_deref(), Some("Staff"));
    assert!(
        invitations::open("lea-again").await?.is_some(),
        "left for the admin to cancel"
    );

    Ok(())
}

#[laravel::test]
async fn our_staff_invite_a_first_admin_from_the_console(app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let sam = fixtures::staff("Sam", "sam@recordant.test").await?;
    let empty = fixtures::company("Bago Hardware", "bago").await?;
    let mail = mail::fake();

    assert!(
        invitations::invite_first_admin(&reentered(), empty, sam.id, "rosa@bago.test", "Rosa Bago")
            .await?
    );
    mail.assert_queued_where::<InvitationEmail>(|queued| {
        queued.has_to("rosa@bago.test")
            && queued.subject() == "Recordant invited you to Bago Hardware"
            && queued.mailable().role == "Admin"
    });
    let first = last_token(&mail);
    let opened = invitations::open(&first).await?.expect("the link works");
    assert_eq!(opened.inviter.as_deref(), Some("Recordant"));
    assert_eq!(opened.role, "Admin");

    // A second, and one for a company with members, are not sent.
    assert!(
        !invitations::invite_first_admin(&reentered(), empty, sam.id, "x@bago.test", "X").await?
    );
    assert!(
        !invitations::invite_first_admin(&reentered(), pair.a.company, sam.id, "x@a.test", "X")
            .await?
    );
    assert_eq!(
        status(
            invitations::invite_first_admin(&reentered(), str::ulid(), sam.id, "x@x.test", "X")
                .await
        ),
        404
    );
    mail.assert_queued_times::<InvitationEmail>(1);

    app.travel(3.days());
    invitations::resend_first_admin(&reentered(), empty, sam.id).await?;
    let second = last_token(&mail);
    assert!(
        invitations::open(&first).await?.is_none(),
        "the old link still works"
    );
    assert_eq!(
        status(invitations::resend_first_admin(&reentered(), pair.a.company, sam.id).await),
        404
    );

    let id = invitations::accept_as_new_person(
        &second,
        "Rosa Bago",
        &Password::from("a long new passphrase"),
    )
    .await?
    .expect("accepted");
    let role_name: Option<String> = db::query!(
        "SELECT r.name FROM memberships m JOIN roles r ON r.company_id = m.company_id AND r.id = m.role_id
         WHERE m.user_id = {id}"
    )
    .scalar()
    .await?;
    assert_eq!(role_name.as_deref(), Some("Admin"));
    let entries = log(empty).await?;
    let actions: Vec<&str> = entries.iter().map(|(a, _, _)| a.as_str()).collect();
    assert_eq!(
        actions,
        [
            "invitation.sent",
            "invitation.resent",
            "invitation.accepted"
        ]
    );
    assert_eq!(entries[0].1, Some(sam.id));
    assert!(entries[2].2.contains(r#""by": "staff""#));

    // Nothing open is left to cancel.
    assert_eq!(
        status(invitations::cancel_first_admin(empty, sam.id).await),
        404
    );

    Ok(())
}

#[laravel::test]
async fn the_console_cancels_a_first_admin_invitation(_app: Application) -> laravel::Result<()> {
    let sam = fixtures::staff("Sam", "sam@recordant.test").await?;
    let empty = fixtures::company("Bago Hardware", "bago").await?;
    let paused = fixtures::company("Paused Co", "paused").await?;
    db::query!(
        "UPDATE companies SET status = 'suspended', suspended_at = now() WHERE id = {paused}"
    )
    .update()
    .await?;
    let mail = mail::fake();

    assert_eq!(
        status(
            invitations::invite_first_admin(&reentered(), paused, sam.id, "p@p.test", "P").await
        ),
        422
    );
    invitations::invite_first_admin(&reentered(), empty, sam.id, "rosa@bago.test", "Rosa").await?;
    let token = last_token(&mail);
    invitations::cancel_first_admin(empty, sam.id).await?;
    assert!(invitations::open(&token).await?.is_none());
    assert_eq!(
        status(invitations::resend_first_admin(&reentered(), empty, sam.id).await),
        404
    );
    // Cancelled, the company can be invited again.
    assert!(
        invitations::invite_first_admin(&reentered(), empty, sam.id, "rosa@bago.test", "Rosa")
            .await?
    );

    Ok(())
}
