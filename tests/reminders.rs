//! Reminders (W10.2, D-229): so many days before a Document expires as its
//! type says, and on the day it is to be looked at again, whoever took part
//! in it is told, of the date it has now and of nothing they cannot open.

mod support;

use app::mail::NewNotifications;
use app::models::User;
use app::testing::fixtures;
use app::{reminders, tenancy};
use laravel::db;
use laravel::mail;
use laravel::str::Ulid;
use laravel::testing::prelude::*;
use laravel::time::civil::{Date, date};
use serde_json::{Value, json};
use support::folders::{Office, in_a, logged, office};
use support::trash::{filed, trash_document};

/// A day everything here is counted from.
const TODAY: Date = date(2027, 3, 1);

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

/// What the page reminds `user` of: "kind title day", in order of the words.
async fn reminded(app: &Application, office: &Office, user: &User) -> Vec<String> {
    let items = prop(app, office, user, "/notifications", "items").await;
    let mut reminded: Vec<String> = items
        .as_array()
        .expect("items")
        .iter()
        .map(|one| {
            assert_eq!(one["by"], json!({ "kind": "system" }));
            ["kind", "title", "day"]
                .map(|key| one[key].as_str().expect(key))
                .join(" ")
        })
        .collect();
    reminded.sort();
    reminded
}

/// A permit in `folder` that Pia sent and that expires on `expiry`.
async fn permit(office: &Office, folder: Ulid, title: &str, expiry: &str) -> laravel::Result<Ulid> {
    let document = filed(office.pair.a.company, folder, title, office.pia.id).await?;
    expires(document, Some(expiry)).await?;
    Ok(document)
}

async fn expires(document: Ulid, on: Option<&str>) -> laravel::Result<()> {
    db::query!("UPDATE documents SET expiry_date = {on}::text::date WHERE id = {document}")
        .update()
        .await?;
    Ok(())
}

async fn review(document: Ulid, on: Option<&str>) -> laravel::Result<()> {
    db::query!("UPDATE documents SET review_date = {on}::text::date WHERE id = {document}")
        .update()
        .await?;
    Ok(())
}

/// Have every type of company A remind on these days.
async fn remind_on(office: &Office, days: &str) -> laravel::Result<()> {
    db::query!(
        "UPDATE document_types SET remind_days = {days}::text::int[] WHERE company_id = {office.pair.a.company}"
    )
    .update()
    .await?;
    Ok(())
}

/// How many Documents company A is reminded of, `days` after [`TODAY`].
async fn morning(office: &Office, days: i64) -> laravel::Result<usize> {
    let day = TODAY
        .checked_add(laravel::time::Span::new().days(days))
        .expect("a day");
    reminders::send(office.pair.a.company, day).await
}

/// The roadmap's first criterion, by the command that runs every morning.
#[laravel::test]
async fn a_permit_that_expires_in_30_days_is_reminded_of_on_the_day(
    app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let mail = mail::fake();
    let pia = &office.pia;
    permit(&office, office.contracts, "Mayor’s permit", "2027-03-31").await?;
    let theirs = office.pair.b.documents[office.pair.b.documents.len() - 1];
    expires(theirs, Some("2027-03-31")).await?;

    // 31 days before, at 8 in the morning in Manila; and the next day.
    app.travel_to("2027-02-28T00:00:00Z".parse::<laravel::time::Timestamp>()?);
    app.command("notifications:send --daily")
        .await
        .assert_successful();
    assert_eq!(reminded(&app, &office, pia).await, Vec::<String>::new());
    mail.assert_queued_times::<NewNotifications>(0);
    app.travel_to("2027-03-01T00:00:00Z".parse::<laravel::time::Timestamp>()?);
    app.command("notifications:send --daily")
        .await
        .assert_successful();
    mail.assert_queued_where::<NewNotifications>(|email| {
        let html = email.html().unwrap_or_default();
        email.has_to(pia.email.as_str())
            && html.contains("1 Document is expiring")
            && !html.contains("permit")
    });
    // Maria took part in B's.
    mail.assert_queued_times::<NewNotifications>(2);
    assert_eq!(
        reminded(&app, &office, pia).await,
        ["expiry Mayor’s permit 2027-03-31"]
    );
    app.command("notifications:send --daily")
        .await
        .assert_successful();
    mail.assert_queued_times::<NewNotifications>(2);
    Ok(())
}

/// The roadmap's second criterion.
#[laravel::test]
async fn only_what_someone_can_open_is_named_to_them(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, pia) = (office.pair.a.company, &office.pia);
    permit(&office, office.contracts, "Open permit", "2027-03-05").await?;
    // Pia sent this one too, and cannot open Payroll; Jose manages it.
    let closed = permit(&office, office.payroll, "Closed permit", "2027-03-05").await?;
    assert_eq!(morning(&office, 0).await?, 2);
    assert_eq!(
        reminded(&app, &office, pia).await,
        ["expiry Open permit 2027-03-05"]
    );
    let jose = &office.jose;
    assert_eq!(
        reminded(&app, &office, jose).await,
        ["expiry Closed permit 2027-03-05"],
        "whoever manages the Folder, for want of someone who took part"
    );
    // An admin manages it too; someone who may only add to it is not told.
    assert_eq!(
        reminded(&app, &office, &office.pair.both).await,
        ["expiry Closed permit 2027-03-05"]
    );
    assert_eq!(
        reminded(&app, &office, &office.vera).await,
        Vec::<String>::new()
    );

    // Once someone who took part can open it, it is theirs alone; and who
    // may only view it is reminded like everyone.
    fixtures::grant_person(a, office.payroll, pia.id, "view").await?;
    expires(closed, Some("2027-03-06")).await?;
    assert_eq!(morning(&office, 0).await?, 1);
    assert_eq!(
        reminded(&app, &office, pia).await,
        [
            "expiry Closed permit 2027-03-06",
            "expiry Open permit 2027-03-05"
        ]
    );
    assert_eq!(reminded(&app, &office, jose).await, Vec::<String>::new());

    // Who has left is not counted among those who took part.
    db::query!("UPDATE memberships SET deactivated_at = now(), deactivated_by = {jose.id} WHERE company_id = {a} AND user_id = {pia.id}")
        .update()
        .await?;
    expires(closed, Some("2027-03-07")).await?;
    assert_eq!(morning(&office, 0).await?, 1);
    assert_eq!(
        reminded(&app, &office, jose).await,
        ["expiry Closed permit 2027-03-07"]
    );
    Ok(())
}

#[laravel::test]
async fn each_date_is_reminded_of_as_often_as_its_type_says(
    app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let pia = &office.pia;
    let permit = permit(&office, office.contracts, "Permit", "2027-03-31").await?;
    remind_on(&office, "{30,7,0}").await?;
    let mut mornings = Vec::new();
    for day in 0..40 {
        if morning(&office, day).await? > 0 {
            mornings.push(day);
        }
    }
    assert_eq!(mornings, [0, 23, 30]);
    // The last of them took the place of the others.
    assert_eq!(
        reminded(&app, &office, pia).await,
        ["expiry Permit 2027-03-31"]
    );

    // Renewed: the old one is gone, and the new date gets its own.
    expires(permit, Some("2027-05-10")).await?;
    assert_eq!(reminded(&app, &office, pia).await, Vec::<String>::new());
    assert_eq!(morning(&office, 39).await?, 0);
    assert_eq!(morning(&office, 40).await?, 1);
    assert_eq!(
        reminded(&app, &office, pia).await,
        ["expiry Permit 2027-05-10"]
    );
    // Typed late, or a morning missed: the nearest alone, and once.
    expires(permit, Some("2027-04-15")).await?;
    assert_eq!(morning(&office, 42).await?, 1);
    assert_eq!(morning(&office, 43).await?, 0);
    assert_eq!(morning(&office, 45).await?, 1);
    // A week past there is nothing more to say.
    expires(permit, Some("2027-04-14")).await?;
    assert_eq!(morning(&office, 52).await?, 0);
    assert_eq!(morning(&office, 51).await?, 1);
    expires(permit, None).await?;
    assert_eq!(morning(&office, 44).await?, 0);

    // A type that never reminds.
    remind_on(&office, "{}").await?;
    expires(permit, Some("2027-03-01")).await?;
    assert_eq!(morning(&office, 0).await?, 0);
    Ok(())
}

#[laravel::test]
async fn the_day_to_look_at_it_again_is_set_on_its_page(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, jose) = (office.pair.a.company, &office.jose);
    let contract = filed(a, office.contracts, "Service contract", jose.id).await?;
    let kind = prop(
        &app,
        &office,
        jose,
        &format!("/documents/{contract}"),
        "document.type_id",
    )
    .await;
    let page = format!("/documents/{contract}");
    let before = prop(&app, &office, jose, &page, "document.revision")
        .await
        .as_i64()
        .expect("a revision");
    let save = async |revision: i64, day: &str| {
        app.post(format!("/documents/{contract}/details"))
            .acting_as(jose)
            .with_session(in_a(&office))
            .json(json!({
                "revision": revision, "title": "Service contract", "document_type": kind, "review_date": day,
            }))
            .await
    };
    save(before, "someday")
        .await
        .assert_invalid(&["review_date"]);
    save(before, "2027-03-02").await.assert_redirect();
    assert_eq!(
        prop(
            &app,
            &office,
            jose,
            &format!("/documents/{contract}"),
            "document.standard.review_date"
        )
        .await,
        "2027-03-02"
    );
    assert_eq!(
        logged(a, "document.details_changed").await?,
        vec![(
            contract,
            jose.id,
            json!({ "old": { "review_date": null }, "new": { "review_date": "2027-03-02" }, "labels": {} })
        )]
    );
    // It is a detail like the others: a page from before it is refused.
    save(before, "2027-03-03")
        .await
        .assert_invalid(&["revision"]);

    assert_eq!(morning(&office, 0).await?, 0);
    assert_eq!(morning(&office, 2).await?, 1);
    assert_eq!(morning(&office, 2).await?, 0);
    assert_eq!(
        reminded(&app, &office, jose).await,
        ["review Service contract 2027-03-02"]
    );
    // Both days of one Document are two reminders.
    expires(contract, Some("2027-03-10")).await?;
    assert_eq!(morning(&office, 2).await?, 1);
    assert_eq!(
        reminded(&app, &office, jose).await,
        [
            "expiry Service contract 2027-03-10",
            "review Service contract 2027-03-02"
        ]
    );
    review(contract, None).await?;
    assert_eq!(
        reminded(&app, &office, jose).await,
        ["expiry Service contract 2027-03-10"]
    );
    review(contract, Some("2027-02-22")).await?;
    assert_eq!(morning(&office, 1).await?, 0, "more than a week past");
    assert_eq!(morning(&office, 0).await?, 1);
    Ok(())
}

#[laravel::test]
async fn nobody_is_reminded_of_what_is_not_at_work(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, pia) = (office.pair.a.company, &office.pia);
    let permit = permit(&office, office.contracts, "Permit", "2027-03-05").await?;
    // In an Inbox it has no Folder, so nobody but its sender knows of it.
    let waiting = fixtures::document(a, "Waiting", pia.id).await?;
    expires(waiting, Some("2027-03-05")).await?;
    trash_document(a, permit, pia.id).await?;
    assert_eq!(morning(&office, 0).await?, 0);
    db::query!("UPDATE documents SET trashed_at = NULL, trashed_by = NULL WHERE id = {permit}")
        .update()
        .await?;
    let now = async |change: &str| -> laravel::Result<()> {
        let sql = format!("UPDATE companies SET {change} WHERE id = '{a}'");
        db::transaction(async |tx| {
            tx.query(db::AssertSqlSafe(sql))
                .unprepared()
                .await
                .map(|_| ())
        })
        .await
    };
    now("status = 'suspended', suspended_at = now()").await?;
    assert_eq!(morning(&office, 0).await?, 0);
    now("status = 'active', suspended_at = NULL, leaving_at = now()").await?;
    assert_eq!(morning(&office, 0).await?, 0);
    now("leaving_at = NULL").await?;
    assert_eq!(morning(&office, 0).await?, 1);
    assert_eq!(
        reminded(&app, &office, pia).await,
        ["expiry Permit 2027-03-05"]
    );
    Ok(())
}

#[laravel::test]
async fn an_admin_says_how_many_days_before(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, &office.pair.both);
    let kind = fixtures::preset_type(a, "permit_licence").await?;
    let days = async || -> laravel::Result<Option<String>> {
        db::query!(
            "SELECT remind_days::text FROM document_types WHERE id = {kind} AND company_id = {a}"
        )
        .scalar()
        .await
    };
    assert_eq!(days().await?.as_deref(), Some("{30}"));
    let save = async |typed: Value| {
        app.post(format!("/document-types/{kind}"))
            .acting_as(maria)
            .with_session(in_a(&office))
            .json(json!({ "name": "Permit", "default_file_as": "official", "remind_days": typed }))
            .await
    };
    for wrong in [
        json!(["soon"]),
        json!(["366"]),
        json!(["-1"]),
        json!(["7.5"]),
        json!(["1", "2", "3", "4"]),
    ] {
        save(wrong).await.assert_invalid(&["remind_days"]);
    }
    save(json!([" 7", "60", "30", "7"])).await.assert_redirect();
    assert_eq!(days().await?.as_deref(), Some("{60,30,7}"));
    let (_, _, entry) = logged(a, "document_type.changed").await?.remove(0);
    assert_eq!(entry["old"]["remind_days"], json!([30]));
    assert_eq!(entry["new"]["remind_days"], json!([60, 30, 7]));
    let entries = prop(&app, &office, maria, "/activity", "entries").await;
    assert!(
        entries.to_string().contains("60, 30, 7"),
        "the Activity page says so: {entries}"
    );
    save(json!([])).await.assert_redirect();
    assert_eq!(days().await?.as_deref(), Some("{}"));

    // The database holds it too.
    for wrong in ["{366}", "{-1}", "{1,2,3,4}", "{NULL}"] {
        let tried = tenancy::within(a, async |tx| {
            db::query!(
                tx,
                "UPDATE document_types SET remind_days = {wrong}::text::int[] WHERE id = {kind}"
            )
            .update()
            .await
        })
        .await;
        let error = format!("{:#}", tried.expect_err(wrong));
        assert!(
            error.contains("document_types_remind_days_make_sense"),
            "{wrong}: {error}"
        );
    }
    Ok(())
}

#[laravel::test]
async fn a_company_with_many_is_reminded_of_them_all(_app: Application) -> laravel::Result<()> {
    let office = office().await?;
    for number in 0..101 {
        permit(
            &office,
            office.contracts,
            &format!("Permit {number}"),
            "2027-03-05",
        )
        .await?;
    }
    assert_eq!(morning(&office, 0).await?, 101);
    assert_eq!(morning(&office, 0).await?, 0);
    Ok(())
}
