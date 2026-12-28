//! Notifications (W10.5, D-228): whoever took part in a Document is told what
//! others did with it, on a page of their own and by email as they choose,
//! and only for as long as they can open it.

mod support;

use app::activity::{self, Event};
use app::mail::NewNotifications;
use app::models::User;
use app::tenancy;
use app::testing::fixtures;
use laravel::db;
use laravel::mail;
use laravel::mail::MailFake;
use laravel::str::{self, Ulid};
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::folders::{Office, in_a, office};
use support::trash::{lease, trash_document, trash_version};

const PAGE: &str = "/notifications";

async fn prop(app: &Application, office: &Office, user: &User, uri: &str, name: &str) -> Value {
    let page = app
        .get(uri)
        .acting_as(user)
        .with_session(in_a(office))
        .await;
    page.assert_ok();
    page.assert_inertia()
        .prop(name)
        .cloned()
        .unwrap_or(Value::Null)
}

/// What the page tells `user`, as "kind vN", in order of the words. It is
/// read from then on.
async fn told(app: &Application, office: &Office, user: &User) -> Vec<String> {
    let items = prop(app, office, user, PAGE, "items").await;
    let mut told: Vec<String> = items
        .as_array()
        .expect("items")
        .iter()
        .map(|one| {
            let kind = one["kind"].as_str().expect("a kind");
            match one["number"].as_i64() {
                Some(number) => format!("{kind} v{number}"),
                None => kind.to_owned(),
            }
        })
        .collect();
    told.sort();
    told
}

/// The number in the sidebar, as any page has it.
async fn unread(app: &Application, office: &Office, user: &User) -> Value {
    prop(app, office, user, "/folders", "auth.company.unread").await
}

async fn post(
    app: &Application,
    office: &Office,
    user: &User,
    uri: &str,
    form: &[(&str, &str)],
) -> laravel::testing::TestResponse {
    app.post(uri)
        .acting_as(user)
        .with_session(in_a(office))
        .form(form)
        .await
}

async fn official(app: &Application, office: &Office, by: &User, version: Ulid) {
    post(
        app,
        office,
        by,
        &format!("/versions/{version}/official"),
        &[],
    )
    .await
    .assert_redirect();
}

/// The next Version of `document`, as the scan job adds it for `by`: in the
/// worker's own login.
async fn added(company: Ulid, document: Ulid, by: i64) -> laravel::Result<Ulid> {
    let version = fixtures::version(company, document, by).await?;
    let number: Option<i32> = db::query!("SELECT number FROM versions WHERE id = {version}")
        .scalar()
        .await?;
    tenancy::within_for_worker(company, async |tx| {
        let event = Event::VersionAdded {
            version,
            number: number.expect("a number"),
            upload: str::ulid(),
            filename: "lease.pdf",
            sha256: &"a".repeat(64),
            size: 10,
        };
        activity::record(tx, company, Some(by), &event).await
    })
    .await?;
    Ok(version)
}

/// Everyone who has a notification in any company, once each.
async fn people_told() -> laravel::Result<Vec<i64>> {
    db::query!("SELECT DISTINCT user_id FROM notifications ORDER BY user_id")
        .select()
        .await?
        .iter()
        .map(|row| row.try_get("user_id"))
        .collect()
}

async fn choose(app: &Application, office: &Office, user: &User, emails: &str) {
    post(
        app,
        office,
        user,
        "/notifications/emails",
        &[("emails", emails)],
    )
    .await
    .assert_redirect_to(PAGE);
}

/// Send what is due, and give back how many emails there were in all by now.
async fn sent(app: &Application, mail: &MailFake, command: &str, many: usize) {
    app.command(command).await.assert_successful();
    mail.assert_queued_times::<NewNotifications>(many);
}

#[laravel::test]
async fn whoever_took_part_is_told_and_nobody_else(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, &office.pair.both);
    let (document, _, v2) = lease(&office);
    fixtures::grant_person(a, office.contracts, office.pia.id, "manage").await?;
    // Ana worked on it and has left; Jose added Version 3.
    let ana = fixtures::user("Ana Cruz", "ana@delacruz.test").await?;
    fixtures::member(a, ana.id, "Staff").await?;
    fixtures::version(a, document, ana.id).await?;
    db::query!("UPDATE memberships SET deactivated_at = now(), deactivated_by = {maria.id} WHERE user_id = {ana.id}")
        .update()
        .await?;
    added(a, document, office.jose.id).await?;
    assert_eq!(people_told().await?, vec![maria.id]);

    // Pia did it, and took no part before.
    official(&app, &office, &office.pia, v2).await;
    post(
        &app,
        &office,
        &office.pia,
        &format!("/versions/{v2}/withdraw"),
        &[("reason", "Wrong scan")],
    )
    .await
    .assert_redirect();
    assert_eq!(people_told().await?, vec![maria.id, office.jose.id]);
    assert_eq!(unread(&app, &office, maria).await, json!(3));
    let items = prop(&app, &office, maria, PAGE, "items").await;
    let newest = items
        .as_array()
        .expect("items")
        .iter()
        .find(|one| one["kind"] == "version_withdrawn")
        .expect("it was withdrawn");
    assert_eq!(newest["by"], json!({ "kind": "member", "name": "Pia Lim" }));
    assert_eq!(newest["title"], "Lease contract");
    assert_eq!(newest["document"], json!(document));
    assert_eq!(newest["new"], true);

    // Opening the page was reading it, for Maria alone.
    assert_eq!(unread(&app, &office, maria).await, json!(0));
    let items = prop(&app, &office, maria, PAGE, "items").await;
    assert!(
        items
            .as_array()
            .expect("items")
            .iter()
            .all(|one| one["new"] == false)
    );
    assert_eq!(
        told(&app, &office, maria).await,
        [
            "version_added v4",
            "version_official v2",
            "version_withdrawn v2"
        ]
    );
    assert_eq!(unread(&app, &office, &office.jose).await, json!(2));
    assert_eq!(
        told(&app, &office, &office.jose).await,
        ["version_official v2", "version_withdrawn v2"]
    );
    assert_eq!(told(&app, &office, &office.pia).await, Vec::<String>::new());

    // Maria works in company B too, where none of it is.
    let page = app
        .get(PAGE)
        .acting_as(maria)
        .with_session(json!({ "company_id": office.pair.b.company.to_string() }))
        .await;
    page.assert_ok();
    page.assert_inertia().equals("items", json!([]));
    Ok(())
}

#[laravel::test]
async fn whoever_sent_it_is_told_it_was_filed(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, &office.pair.both);
    let mut items = Vec::new();
    for sender in [office.pia.id, maria.id] {
        let document = fixtures::document(a, "Permit", sender).await?;
        fixtures::version(a, document, sender).await?;
        fixtures::upload(a, sender, "permit.pdf", "clean", Some(document)).await?;
        items.push(document);
    }
    let (kind, folder) = (
        fixtures::preset_type(a, "contract").await?.to_string(),
        office.contracts.to_string(),
    );
    // A reviewer files both; one is their own.
    for document in items {
        post(
            &app,
            &office,
            maria,
            &format!("/inbox/{document}/file"),
            &[
                ("document_type", &kind),
                ("file_as", "official"),
                ("title", "Permit"),
                ("folder", &folder),
            ],
        )
        .await
        .assert_redirect();
    }
    assert_eq!(people_told().await?, vec![office.pia.id]);
    // Filed as Official is one piece of news, not two.
    assert_eq!(told(&app, &office, &office.pia).await, ["filed"]);
    Ok(())
}

/// The roadmap's first criterion.
#[laravel::test]
async fn losing_access_to_a_folder_takes_its_notifications_away(
    app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let mail = mail::fake();
    let (a, jose) = (office.pair.a.company, &office.jose);
    let document = support::trash::filed(a, office.payroll, "Pay slips", jose.id).await?;
    let v1: Option<Ulid> = db::query!("SELECT id FROM versions WHERE document_id = {document}")
        .scalar()
        .await?;
    official(&app, &office, &office.pair.both, v1.expect("Version 1")).await;
    assert_eq!(unread(&app, &office, jose).await, json!(1));

    let levels = async |jose_has: bool| {
        db::query!("DELETE FROM folder_grants WHERE company_id = {a} AND folder_id = {office.payroll} AND user_id = {jose.id}")
            .delete()
            .await?;
        if jose_has {
            fixtures::grant_person(a, office.payroll, jose.id, "contribute").await?;
        }
        Ok::<_, laravel::Error>(())
    };
    levels(false).await?;
    assert_eq!(unread(&app, &office, jose).await, json!(0));
    assert_eq!(told(&app, &office, jose).await, Vec::<String>::new());

    // Nothing was lost by looking: with the Folder they come back, unread.
    levels(true).await?;
    assert_eq!(unread(&app, &office, jose).await, json!(1));
    // In Trash it is nobody's news, and out of it again it is.
    trash_document(a, document, office.pair.both.id).await?;
    assert_eq!(told(&app, &office, jose).await, Vec::<String>::new());
    db::query!("UPDATE documents SET trashed_at = NULL, trashed_by = NULL WHERE id = {document}")
        .update()
        .await?;
    assert_eq!(unread(&app, &office, jose).await, json!(1));

    // No email either, and it is not sent later as if it were new.
    levels(false).await?;
    sent(&app, &mail, "notifications:send --daily", 0).await;
    levels(true).await?;
    sent(&app, &mail, "notifications:send --daily", 0).await;
    assert_eq!(told(&app, &office, jose).await, ["version_official v1"]);
    Ok(())
}

/// Someone with View is told what the Document's page shows them (D-053).
#[laravel::test]
async fn someone_who_may_only_view_hears_of_the_official_version_alone(
    app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let (a, vera, maria) = (office.pair.a.company, &office.vera, &office.pair.both);
    fixtures::grant_person(a, office.contracts, vera.id, "view").await?;
    let document = support::trash::filed(a, office.contracts, "Permit", vera.id).await?;
    let second = added(a, document, maria.id).await?;
    assert_eq!(told(&app, &office, vera).await, Vec::<String>::new());
    assert_eq!(unread(&app, &office, vera).await, json!(0));

    official(&app, &office, maria, second).await;
    assert_eq!(told(&app, &office, vera).await, ["version_official v2"]);
    let third = added(a, document, maria.id).await?;
    official(&app, &office, maria, third).await;
    assert_eq!(told(&app, &office, vera).await, ["version_official v3"]);
    fixtures::state(a, third, "withdrawn").await?;
    assert_eq!(told(&app, &office, vera).await, Vec::<String>::new());

    // With Contribute the same person hears of all of it, but for what is in
    // Trash.
    db::query!("UPDATE folder_grants SET level = 'contribute' WHERE company_id = {a} AND user_id = {vera.id}")
        .update()
        .await?;
    assert_eq!(
        told(&app, &office, vera).await,
        [
            "version_added v2",
            "version_added v3",
            "version_official v2",
            "version_official v3"
        ]
    );
    trash_version(a, second, maria.id).await?;
    assert_eq!(
        told(&app, &office, vera).await,
        ["version_added v3", "version_official v3"]
    );
    Ok(())
}

/// The roadmap's second criterion.
#[laravel::test]
async fn each_person_chooses_when_to_have_them_by_email(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let mail = mail::fake();
    let (a, maria) = (office.pair.a.company, &office.pair.both);
    let (document, _, _) = lease(&office);
    let (at_once, daily) = ("notifications:send", "notifications:send --daily");
    assert_eq!(prop(&app, &office, maria, PAGE, "emails").await, "daily");

    // Once a day, until one says otherwise; two things are one email.
    added(a, document, office.jose.id).await?;
    added(a, document, office.jose.id).await?;
    sent(&app, &mail, at_once, 0).await;
    sent(&app, &mail, daily, 1).await;
    mail.assert_queued_where::<NewNotifications>(|email| {
        email.has_to(maria.email.as_str())
            && email.subject() == "New notifications in Recordant"
            && email.html().unwrap_or_default().contains("2 Versions were added")
            // Only what there is any of.
            && !email.html().unwrap_or_default().contains("filed")
            && !email.html().unwrap_or_default().contains("withdrawn")
            && email.html().unwrap_or_default().contains("/notifications")
            && email.html().unwrap_or_default().contains(office.pair.a.name)
            // An inbox is not ours: no title and nobody's name.
            && !email.html().unwrap_or_default().contains("Lease")
            && !email.html().unwrap_or_default().contains("Jose")
    });
    sent(&app, &mail, daily, 1).await;
    // An email is not reading them.
    assert_eq!(unread(&app, &office, maria).await, json!(2));

    choose(&app, &office, maria, "at_once").await;
    assert_eq!(prop(&app, &office, maria, PAGE, "emails").await, "at_once");
    added(a, document, office.jose.id).await?;
    // Choosing the same again changes nothing, so what waits is still sent.
    choose(&app, &office, maria, "at_once").await;
    sent(&app, &mail, daily, 1).await;
    sent(&app, &mail, at_once, 2).await;
    // What was seen first is in no email.
    added(a, document, office.jose.id).await?;
    assert_eq!(told(&app, &office, maria).await.len(), 4);
    sent(&app, &mail, at_once, 2).await;

    choose(&app, &office, maria, "never").await;
    added(a, document, office.jose.id).await?;
    sent(&app, &mail, at_once, 2).await;
    sent(&app, &mail, daily, 2).await;
    assert_eq!(unread(&app, &office, maria).await, json!(1));
    // And what waited all that time is not sent once they change their mind.
    choose(&app, &office, maria, "at_once").await;
    sent(&app, &mail, at_once, 2).await;

    // The choice is for company A alone, and only one of the three.
    let elsewhere: Option<String> = db::query!(
        "SELECT notification_emails FROM memberships
         WHERE company_id = {office.pair.b.company} AND user_id = {maria.id}"
    )
    .scalar()
    .await?;
    assert_eq!(elsewhere.as_deref(), Some("daily"));
    post(
        &app,
        &office,
        maria,
        "/notifications/emails",
        &[("emails", "hourly")],
    )
    .await
    .assert_invalid(&["emails"]);
    post(&app, &office, maria, "/notifications/emails", &[])
        .await
        .assert_invalid(&["emails"]);
    Ok(())
}

#[laravel::test]
async fn nobody_is_written_to_who_cannot_work_there(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let mail = mail::fake();
    let (a, maria) = (office.pair.a.company, &office.pair.both);
    let (document, _, _) = lease(&office);
    let daily = "notifications:send --daily";
    added(a, document, office.jose.id).await?;

    db::query!("UPDATE companies SET status = 'suspended', suspended_at = now() WHERE id = {a}")
        .update()
        .await?;
    sent(&app, &mail, daily, 0).await;
    db::query!("UPDATE companies SET status = 'active', suspended_at = NULL WHERE id = {a}")
        .update()
        .await?;
    db::query!("UPDATE memberships SET deactivated_at = now(), deactivated_by = {office.jose.id} WHERE company_id = {a} AND user_id = {maria.id}")
        .update()
        .await?;
    sent(&app, &mail, daily, 0).await;
    db::query!("UPDATE memberships SET deactivated_at = NULL, deactivated_by = NULL WHERE company_id = {a} AND user_id = {maria.id}")
        .update()
        .await?;
    sent(&app, &mail, daily, 1).await;
    Ok(())
}

#[laravel::test]
async fn they_go_after_90_days(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let _mail = mail::fake();
    let a = office.pair.a.company;
    let (document, _, _) = lease(&office);
    let (old, kept, new) = (
        added(a, document, office.jose.id).await?,
        added(a, document, office.jose.id).await?,
        added(a, document, office.jose.id).await?,
    );
    for (version, age) in [(old, "90 days 1 minute"), (kept, "89 days 23 hours")] {
        db::query!("UPDATE notifications SET created_at = now() - {age}::interval WHERE version_id = {version}")
            .update()
            .await?;
    }
    let about = async || -> laravel::Result<Vec<Ulid>> {
        db::query!("SELECT version_id FROM notifications ORDER BY version_id")
            .select()
            .await?
            .iter()
            .map(|row| row.try_get("version_id"))
            .collect()
    };
    let listed = |of: &[Ulid]| {
        let mut of = of.to_vec();
        of.sort();
        of
    };
    // The emails of every minute remove nothing.
    app.command("notifications:send").await.assert_successful();
    assert_eq!(about().await?, listed(&[old, kept, new]));
    app.command("notifications:send --daily")
        .await
        .assert_successful();
    assert_eq!(about().await?, listed(&[kept, new]));

    Ok(())
}

/// The database keeps to it by itself: the app's login neither writes for
/// another company nor changes what one says.
#[laravel::test]
async fn the_database_holds_them_to_the_company(_app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, b) = (&office.pair.a, &office.pair.b);
    let (document, _, _) = lease(&office);
    added(a.company, document, office.jose.id).await?;
    let seen: Option<i64> = tenancy::within(b.company, async |tx| {
        db::query!(tx, "SELECT count(*) FROM notifications")
            .scalar()
            .await
    })
    .await?;
    assert_eq!(seen, Some(0));
    let theirs = b.documents[b.documents.len() - 1];
    let insert = async |company: Ulid, document: Ulid, kind: &str, version: Option<Ulid>| {
        let (id, person) = (str::ulid(), office.pair.both.id);
        let result = tenancy::within(a.company, async |tx| {
            db::query!(
                tx,
                "INSERT INTO notifications (company_id, id, user_id, kind, document_id, version_id)
                 VALUES ({company}, {id}, {person}, {kind}, {document}, {version})"
            )
            .insert()
            .await
        })
        .await;
        format!("{:#}", result.expect_err("it was added"))
    };
    for (error, reason) in [
        (
            insert(b.company, theirs, "filed", None).await,
            "row-level security",
        ),
        (
            insert(a.company, theirs, "filed", None).await,
            "notifications_document",
        ),
        (
            insert(a.company, document, "read", None).await,
            "notifications_kind_is_known",
        ),
        (
            insert(a.company, document, "version_added", None).await,
            "notifications_name_the_version",
        ),
    ] {
        assert!(error.contains(reason), "{reason}: {error}");
    }
    let changed = tenancy::within(a.company, async |tx| {
        db::query!(tx, "UPDATE notifications SET user_id = {office.pia.id}")
            .update()
            .await
    })
    .await;
    let error = format!("{:#}", changed.expect_err("it was given to someone else"));
    assert!(error.contains("permission denied"), "{error}");
    Ok(())
}
