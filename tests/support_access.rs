//! W9.1 (F9.1, D-057, D-234): support access. Someone of our staff reads in a
//! company only while an admin of it lets them in, only the Folders that
//! admin chose, for the hours they said; every page is in the company's log
//! first, and nothing can be changed. In an emergency a second one of us
//! stands in for the admin, for one hour, and every admin is told. That
//! staff reach nothing otherwise is swept over every route in
//! `tests/isolation.rs`.

mod support;

use app::activity::{self, Event};
use app::mail::{SupportAsked, SupportEmergency};
use app::models::User;
use app::reentry::NEEDED;
use app::support::{ASKED_ALREADY, LEAVING, OVER, READ_ONLY};
use app::testing::{fixtures, reentered};
use app::{folders, leaving, tenancy};
use laravel::db;
use laravel::mail;
use laravel::str::Ulid;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::folders::{Office, logged, office, refused};
use support::security::rows;

const PAGE: &str = "/support-access";
const CONSOLE: &str = "/console/support";

/// The app with support access turned on.
fn turned_on() -> Application {
    app::testing::configure()
        .with_envs([
            ("SUPPORT_ACCESS", "true"),
            ("ALERTS_TO", "oncall@recordant.test"),
        ])
        .create()
}

async fn sam() -> laravel::Result<User> {
    fixtures::staff("Sam Cruz", "sam@recordant.test").await
}

/// Working in company A, or using `access`, with the password typed just now.
fn session(office: &Office, access: Option<Ulid>) -> Value {
    json!({
        "company_id": office.pair.a.company.to_string(),
        "support_access": access.map(|id| id.to_string()),
        "reentry.confirmed_at": laravel::now().timestamp().as_second(),
    })
}

/// Our staff's `who` on a page, using `access`.
async fn looks(
    app: &Application,
    office: &Office,
    who: &User,
    access: Ulid,
    page: &str,
) -> TestResponse {
    app.get(page)
        .acting_as(who)
        .with_session(session(office, Some(access)))
        .await
}

async fn posts(
    app: &Application,
    office: &Office,
    who: &User,
    page: impl AsRef<str>,
    form: Value,
) -> TestResponse {
    app.post(page.as_ref())
        .acting_as(who)
        .with_session(session(office, None))
        .from(PAGE)
        .json(form)
        .await
}

/// `who` asks company A, as the form in our console does; gives the request.
async fn asks(
    app: &Application,
    office: &Office,
    who: &User,
    emergency: bool,
) -> laravel::Result<Ulid> {
    let a = office.pair.a.company;
    let form = json!({
        "ticket": " T-2041 ", "reason": "The lease does not open.", "hours": 4, "downloads": true, "emergency": emergency
    });
    let answer = posts(
        app,
        office,
        who,
        format!("/console/companies/{a}/support"),
        form,
    )
    .await;
    answer.assert_redirect_to(CONSOLE);
    newest(who).await
}

async fn newest(who: &User) -> laravel::Result<Ulid> {
    let id: Option<Ulid> = db::query!(
        "SELECT id FROM support_accesses WHERE staff_id = {who.id} ORDER BY id DESC LIMIT 1"
    )
    .scalar()
    .await?;
    Ok(id.expect("a request"))
}

/// (state, minutes it lasts, downloads)
async fn state(access: Ulid) -> laravel::Result<(String, Option<i32>, bool)> {
    let row = db::query!(
        "SELECT state, (extract(epoch FROM ends_at - now()) / 60)::int AS minutes, downloads
         FROM support_accesses WHERE id = {access}"
    )
    .select_one()
    .await?
    .expect("the request");
    Ok((
        row.try_get("state")?,
        row.try_get("minutes")?,
        row.try_get("downloads")?,
    ))
}

/// The pages of the log that say what `who` opened, as (page, about).
async fn pages_opened(office: &Office, who: &User) -> laravel::Result<Vec<(String, Option<Ulid>)>> {
    let a = office.pair.a.company;
    let rows = db::query!(
        "SELECT p.payload ->> 'page' AS page, l.subject_id FROM activity_log l
         JOIN activity_payloads p ON p.company_id = l.company_id AND p.entry_id = l.id
         WHERE l.company_id = {a} AND l.action = 'support.opened' AND l.actor_id = {who.id} ORDER BY l.id"
    )
    .select()
    .await?;
    rows.iter()
        .map(|row| {
            let about: Option<String> = row.try_get("subject_id")?;
            Ok((row.try_get("page")?, about.and_then(|id| id.parse().ok())))
        })
        .collect()
}

#[laravel::test]
async fn it_is_off_until_we_turn_it_on(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let sam = sam().await?;
    let a = office.pair.a.company;
    app.get(CONSOLE)
        .acting_as(&sam)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("on", false);
    let form = json!({ "ticket": "T-1", "reason": "Why", "hours": 4 });
    posts(
        &app,
        &office,
        &sam,
        format!("/console/companies/{a}/support"),
        form,
    )
    .await
    .assert_not_found();

    // Not even one that is there opens anything, nor is a new one given.
    let access = fixtures::support(a, sam.id, Some((&[office.contracts], 60))).await?;
    let page = looks(&app, &office, &sam, access, "/folders").await;
    page.assert_redirect_to(CONSOLE);
    posts(
        &app,
        &office,
        &sam,
        format!("/console/support/{access}/enter"),
        json!({}),
    )
    .await
    .assert_unprocessable();
    let waits = fixtures::support(a, sam.id, None).await?;
    let admin = &office.pair.both;
    posts(
        &app,
        &office,
        admin,
        format!("{PAGE}/{waits}/approve"),
        json!({ "hours": 1 }),
    )
    .await
    .assert_not_found();
    Ok(())
}

#[laravel::test(app = turned_on)]
async fn an_admin_lets_our_staff_in_to_the_folders_they_choose(
    app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let sam = sam().await?;
    let (a, admin) = (office.pair.a.company, &office.pair.both);
    let mail = mail::fake();

    let access = asks(&app, &office, &sam, false).await?;
    mail.assert_queued_where::<SupportAsked>(|sent| {
        let email = sent.mailable();
        email.ticket == "T-2041" && email.url.ends_with(PAGE) && email.hours == 4
    });
    assert_eq!(state(access).await?.0, "waiting");
    let asked = logged(a, "support.asked").await?;
    assert_eq!((asked[0].0, asked[0].1), (access, sam.id));
    assert_eq!(asked[0].2["reason"], "The lease does not open.");

    // One at a time, and nobody goes in before the answer.
    let form = json!({ "ticket": "T-2", "reason": "Again", "hours": 4 });
    posts(
        &app,
        &office,
        &sam,
        format!("/console/companies/{a}/support"),
        form,
    )
    .await
    .assert_invalid_messages(&[("reason", ASKED_ALREADY)]);
    let enter = format!("/console/support/{access}/enter");
    posts(&app, &office, &sam, &enter, json!({}))
        .await
        .assert_unprocessable();

    // The admin chooses, and gives no more than was asked for.
    let page = app
        .get(PAGE)
        .acting_as(admin)
        .with_session(session(&office, None))
        .await;
    page.assert_ok()
        .assert_inertia()
        .component("support-access/Index")
        .equals("requests.0.staff", "Sam Cruz")
        .equals("requests.0.state", "waiting");
    let approve = format!("{PAGE}/{access}/approve");
    let form = json!({ "hours": 24, "downloads": false, "folders": [office.contracts] });
    app.post(&approve)
        .acting_as(admin)
        .with_session(json!({ "company_id": a.to_string() }))
        .json(form.clone())
        .await
        .assert_invalid_messages(&[("reentry", NEEDED)]);
    assert_eq!(state(access).await?.0, "waiting", "without the password");
    posts(&app, &office, admin, &approve, form)
        .await
        .assert_redirect_to(PAGE);
    assert_eq!(
        state(access).await?,
        ("open".to_owned(), Some(240), false),
        "four hours were asked for"
    );
    let approved = logged(a, "support.approved").await?;
    assert_eq!(approved[0].1, admin.id);
    assert_eq!(approved[0].2["user_id"], json!(sam.id));
    posts(&app, &office, admin, &approve, json!({ "hours": 1 }))
        .await
        .assert_invalid_messages(&[("support", OVER)]);

    // Going in takes the password too, and is in our own log.
    app.post(&enter)
        .acting_as(&sam)
        .with_session(json!({}))
        .json(json!({}))
        .await
        .assert_invalid_messages(&[("reentry", NEEDED)]);
    let typed = laravel::now().timestamp().as_second();
    let inside = app
        .post(&enter)
        .acting_as(&sam)
        .with_session(json!({ "reentry.confirmed_at": typed }))
        .json(json!({}))
        .await;
    inside.assert_redirect_to("/folders");
    inside.assert_session_has("company_id", json!(a.to_string()));
    let list = app
        .get("/folders")
        .acting_as(&sam)
        .with_cookies_from(&inside)
        .await;
    list.assert_ok().assert_see("Contracts");
    // Nothing says that there is more.
    for closed in ["General", "Payroll", "Personnel"] {
        list.assert_dont_see(&format!("\"name\":\"{closed}\""));
    }
    let events: Vec<_> = rows().await?.into_iter().map(|row| row.event).collect();
    for event in ["support.asked", "support.approved", "support.entered"] {
        assert!(
            events.iter().any(|one| one == event),
            "{event} is not in our log"
        );
    }

    // They leave, and are out.
    let left = app
        .post("/console/support/leave")
        .acting_as(&sam)
        .with_cookies_from(&inside)
        .await;
    left.assert_redirect_to(CONSOLE);
    left.assert_session_missing("company_id");
    app.get("/folders")
        .acting_as(&sam)
        .with_cookies_from(&left)
        .await
        .assert_not_found();
    assert!(refused("not_let_in").await?.contains(&(Some(sam.id), None)));
    Ok(())
}

#[laravel::test(app = turned_on)]
async fn every_page_they_open_is_in_the_companys_log(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let sam = sam().await?;
    let a = office.pair.a.company;
    let contracts = [office.contracts];
    let access = fixtures::support(a, sam.id, Some((&contracts, 60))).await?;
    let lease = *office.pair.a.documents.last().expect("the Lease contract");
    let contact = office.pair.a.contacts[0];

    looks(&app, &office, &sam, access, "/folders")
        .await
        .assert_ok();
    let page = looks(&app, &office, &sam, access, &format!("/documents/{lease}")).await;
    page.assert_ok().assert_see("Lease");
    looks(&app, &office, &sam, access, &format!("/contacts/{contact}"))
        .await
        .assert_ok();
    // What they look for is not, only that they did.
    app.post("/search")
        .acting_as(&sam)
        .with_session(session(&office, Some(access)))
        .form([("text", "overdue rent")])
        .await
        .assert_ok();
    // A page that is not there for them was asked for all the same.
    let closed = filed_in(office.personnel, &office).await?;
    looks(&app, &office, &sam, access, &format!("/documents/{closed}"))
        .await
        .assert_not_found();

    assert_eq!(
        pages_opened(&office, &sam).await?,
        [
            ("folders".to_owned(), None),
            ("document".to_owned(), Some(lease)),
            ("contact".to_owned(), Some(contact)),
            ("searched".to_owned(), None),
            ("document".to_owned(), Some(closed)),
        ]
    );
    let said: Option<i64> = db::query!(
        "SELECT count(*) FROM activity_payloads WHERE company_id = {a} AND payload::text LIKE '%overdue%'"
    )
    .scalar()
    .await?;
    assert_eq!(said, Some(0));

    // Every other page that is meant for them opens too, and says which it was.
    let project = office.pair.a.projects[0];
    for (page, uri) in [
        ("search", "/search".to_owned()),
        ("contacts", "/contacts".to_owned()),
        ("projects", "/projects".to_owned()),
        ("facts", format!("/contacts/{contact}/facts")),
        ("project", format!("/projects/{project}")),
        ("facts", format!("/projects/{project}/facts")),
    ] {
        looks(&app, &office, &sam, access, &uri).await.assert_ok();
        let last = pages_opened(&office, &sam).await?.pop().expect("an entry");
        assert_eq!(last.0, page, "{uri}");
    }

    // An admin reads it with their name; a Document's page says nothing of it.
    let log = app
        .get("/activity")
        .acting_as(&office.pair.both)
        .with_session(session(&office, None))
        .await;
    log.assert_ok()
        .assert_see("Recordant Support – Sam Cruz")
        .assert_see("opened the page of a Document as support");
    let theirs = app
        .get(format!("/documents/{lease}"))
        .acting_as(&office.pia)
        .with_session(session(&office, None))
        .await;
    theirs.assert_ok().assert_dont_see("as support");
    Ok(())
}

/// A Document in `folder`.
async fn filed_in(folder: Ulid, office: &Office) -> laravel::Result<Ulid> {
    let a = office.pair.a.company;
    support::trash::filed(a, folder, "Warning letter", office.jose.id).await
}

#[laravel::test(app = turned_on)]
async fn it_ends_by_itself_and_an_admin_ends_it_sooner(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let sam = sam().await?;
    let (a, admin) = (office.pair.a.company, &office.pair.both);
    let contracts = [office.contracts];
    // Nobody did anything to this one: only its hours went by.
    let over = fixtures::support(a, sam.id, Some((&contracts, 0))).await?;
    let page = looks(&app, &office, &sam, over, "/folders").await;
    page.assert_redirect_to(CONSOLE);
    // Only someone who opens a page is sent there: a form or a program is
    // told that there is nothing.
    let used = session(&office, Some(over));
    app.post("/search")
        .acting_as(&sam)
        .with_session(used.clone())
        .form([("text", "rent")])
        .await
        .assert_not_found();
    app.get("/folders")
        .acting_as(&sam)
        .with_session(used)
        .header("Accept", "application/json")
        .await
        .assert_not_found();
    let lists = async || -> laravel::Result<i64> {
        tenancy::within(a, async |tx| {
            let seen: Option<i64> = db::query!(tx, "SELECT count(*) FROM folder_access({sam.id})")
                .scalar()
                .await?;
            Ok(seen.unwrap_or_default())
        })
        .await
    };
    assert_eq!(lists().await?, 0, "the Folder check asks the time itself");

    let open = fixtures::support(a, sam.id, Some((&contracts, 60))).await?;
    assert_eq!(lists().await?, 1);
    looks(&app, &office, &sam, open, "/folders")
        .await
        .assert_ok();
    // An admin ends it with one press, without the password.
    app.post(format!("{PAGE}/{open}/end"))
        .acting_as(admin)
        .with_session(json!({ "company_id": a.to_string() }))
        .await
        .assert_redirect_to(PAGE);
    assert_eq!(state(open).await?.0, "ended");
    assert_eq!(logged(a, "support.ended").await?[0].1, admin.id);
    assert_eq!(lists().await?, 0);
    looks(&app, &office, &sam, open, "/folders")
        .await
        .assert_redirect_to(CONSOLE);
    // Pressed twice, it is ended once.
    posts(
        &app,
        &office,
        admin,
        format!("{PAGE}/{open}/end"),
        json!({}),
    )
    .await
    .assert_redirect_to(PAGE);
    assert_eq!(logged(a, "support.ended").await?.len(), 1);
    // Our own log has it too, and not a request that was only taken back.
    let waits = fixtures::support(a, sam.id, None).await?;
    app.delete(format!("/console/companies/{a}/support/{waits}"))
        .acting_as(&sam)
        .await
        .assert_redirect_to(CONSOLE);
    assert_eq!(state(waits).await?.0, "withdrawn");
    let ours = rows().await?;
    let ended: Vec<_> = ours
        .iter()
        .filter(|row| row.event == "support.ended")
        .collect();
    assert_eq!(ended.len(), 1);
    assert_eq!(
        (ended[0].actor, ended[0].company),
        (Some(admin.id), Some(a))
    );

    // It is for the one it was given to, and nobody else of ours.
    let ben = fixtures::staff("Ben Ang", "ben@recordant.test").await?;
    let open = fixtures::support(a, sam.id, Some((&contracts, 60))).await?;
    looks(&app, &office, &ben, open, "/folders")
        .await
        .assert_redirect_to(CONSOLE);
    let own = format!("/console/companies/{a}/support/{open}");
    let ends = async |who: &User| app.delete(&own).acting_as(who).await;
    ends(&ben).await.assert_not_found();
    ends(&sam).await.assert_redirect_to(CONSOLE);
    assert_eq!(state(open).await?.0, "ended");

    // A company whose contract ended lets nobody in.
    let last = fixtures::support(a, sam.id, Some((&contracts, 60))).await?;
    leaving::set(a, true).await?;
    looks(&app, &office, &sam, last, "/folders")
        .await
        .assert_redirect_to(CONSOLE);
    let form = json!({ "ticket": "T-3", "reason": "Why", "hours": 4 });
    posts(
        &app,
        &office,
        &sam,
        format!("/console/companies/{a}/support"),
        form,
    )
    .await
    .assert_invalid_messages(&[("reason", LEAVING)]);
    Ok(())
}

#[laravel::test(app = turned_on)]
async fn they_change_nothing(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let sam = sam().await?;
    let a = office.pair.a.company;
    let access = fixtures::support(a, sam.id, Some((&[office.contracts], 60))).await?;
    let made = || {
        app.post("/contacts")
            .acting_as(&sam)
            .with_session(session(&office, Some(access)))
    };
    let form = json!({ "revision": 1, "name": "Taken over", "kind": "person" });
    let refusal = made().json(form.clone()).await;
    refusal.assert_forbidden().assert_see(READ_ONLY);
    // In the app the page they are on says so.
    made()
        .header("X-Inertia", "true")
        .json(form)
        .await
        .assert_invalid_messages(&[("leaving", READ_ONLY)]);
    assert!(
        refused("read_only")
            .await?
            .contains(&(Some(sam.id), Some(a)))
    );

    // And if a page forgot, PostgreSQL would not: as the app's own login.
    let wrote = tenancy::reading(tenancy::within(a, async |tx| {
        db::query!(
            tx,
            "UPDATE folders SET name = 'Theirs' WHERE company_id = {a}"
        )
        .update()
        .await
    }))
    .await;
    let error = wrote.expect_err("a write in a request that only reads");
    assert!(
        format!("{error:?}").contains("read-only transaction"),
        "refused for another reason: {error:?}"
    );
    Ok(())
}

#[laravel::test(app = turned_on)]
async fn only_what_was_chosen_opens(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let sam = sam().await?;
    let (a, admin) = (office.pair.a.company, &office.pair.both);
    let lease = *office.pair.a.documents.last().expect("the Lease contract");
    let may = async |access: Ulid, page: String| {
        looks(&app, &office, &sam, access, &page)
            .await
            .status()
            .as_u16()
    };

    // An admin lets nobody into a Folder they do not manage themselves.
    let access = asks(&app, &office, &sam, false).await?;
    let approve = format!("{PAGE}/{access}/approve");
    let form = json!({ "hours": 2, "downloads": true, "folders": [office.personnel] });
    posts(&app, &office, admin, &approve, form)
        .await
        .assert_not_found();
    assert_eq!(state(access).await?.0, "waiting");
    let form = json!({ "hours": 2, "downloads": true, "folders": [office.contracts] });
    posts(&app, &office, admin, &approve, form)
        .await
        .assert_redirect_to(PAGE);
    assert_eq!(state(access).await?, ("open".to_owned(), Some(120), true));
    assert_eq!(may(access, format!("/documents/{lease}")).await, 200);
    // Version 2 is a Draft, which is for who works on it.
    let page = looks(&app, &office, &sam, access, &format!("/documents/{lease}")).await;
    page.assert_dont_see("\"state\":\"draft\"");
    // What is shown of its file is part of the page (W3.6): of the Official
    // Version it is there, and here only storage has none of it.
    db::query!(
        "INSERT INTO derived_files (company_id, id, version_id, kind, storage_key, sha256, size_bytes, media_type)
         SELECT v.company_id, new_ulid(), v.id, 'preview', c.storage_folder || '/page/' || v.id, repeat('b', 64), 10, 'image/jpeg'
         FROM versions v JOIN companies c ON c.id = v.company_id WHERE v.document_id = {lease}"
    )
    .insert()
    .await?;
    let pages = async |version: i32| {
        may(
            access,
            format!("/documents/{lease}/versions/{version}/pages/1"),
        )
        .await
    };
    assert_eq!((pages(1).await, pages(2).await), (503, 404));
    // Payroll is inside Contracts with a list of its own: not chosen, not open.
    let slip = filed_in(office.payroll, &office).await?;
    assert_eq!(may(access, format!("/documents/{slip}")).await, 404);

    // One that gets a list of its own later, or becomes Confidential, is
    // closed again.
    let rates = fixtures::folder(a, Some(office.contracts), "Rates", false).await?;
    let sheet = filed_in(rates, &office).await?;
    let both = [office.contracts, rates];
    let second = fixtures::support(a, sam.id, Some((&both, 60))).await?;
    support_ends(a, access, admin.id).await?;
    let pages = [format!("/documents/{lease}"), format!("/documents/{sheet}")];
    assert_eq!(may(second, pages[1].clone()).await, 200);
    folders::set_restricted(&reentered(), a, admin.id, rates, true).await?;
    assert_eq!(may(second, pages[1].clone()).await, 404);
    assert_eq!(may(second, pages[0].clone()).await, 200);
    fixtures::grant_person(a, office.contracts, office.pia.id, "manage").await?;
    fixtures::confidential(a, office.contracts).await?;
    assert_eq!(may(second, pages[0].clone()).await, 404);
    Ok(())
}

async fn support_ends(company: Ulid, access: Ulid, admin: i64) -> laravel::Result<()> {
    app::support::end(company, access, app::support::By::Admin(admin)).await?;
    Ok(())
}

#[laravel::test(app = turned_on)]
async fn a_request_can_be_refused_or_withdrawn(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let sam = sam().await?;
    let (a, admin) = (office.pair.a.company, &office.pair.both);

    let first = asks(&app, &office, &sam, false).await?;
    posts(
        &app,
        &office,
        admin,
        format!("{PAGE}/{first}/refuse"),
        json!({}),
    )
    .await
    .assert_redirect_to(PAGE);
    assert_eq!(state(first).await?.0, "refused");
    assert_eq!(logged(a, "support.refused").await?[0].1, admin.id);

    let second = asks(&app, &office, &sam, false).await?;
    app.delete(format!("/console/companies/{a}/support/{second}"))
        .acting_as(&sam)
        .await
        .assert_redirect_to(CONSOLE);
    assert_eq!(state(second).await?.0, "withdrawn");
    assert_eq!(logged(a, "support.withdrawn").await?.len(), 1);

    Ok(())
}

#[laravel::test(app = turned_on)]
async fn nobody_answers_a_request_after_twelve_hours(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let sam = sam().await?;
    let (a, admin) = (office.pair.a.company, &office.pair.both);
    let old = laravel::str::ulid();
    db::query!(
        "INSERT INTO support_accesses (company_id, id, kind, staff_id, ticket, reason, hours, asked_at)
         VALUES ({a}, {old}, 'asked', {sam.id}, 'T-1', 'Why', 4, now() - interval '12 hours')"
    )
    .insert()
    .await?;
    let page = app
        .get(PAGE)
        .acting_as(admin)
        .with_session(session(&office, None))
        .await;
    page.assert_ok()
        .assert_inertia()
        .equals("requests.0.state", "unanswered");
    for answer in ["approve", "refuse"] {
        posts(
            &app,
            &office,
            admin,
            format!("{PAGE}/{old}/{answer}"),
            json!({ "hours": 1 }),
        )
        .await
        .assert_invalid_messages(&[("support", OVER)]);
    }
    assert_eq!(state(old).await?.0, "waiting");
    // And they may ask again.
    asks(&app, &office, &sam, false).await?;
    Ok(())
}

#[laravel::test(app = turned_on)]
async fn an_emergency_takes_two_of_us_and_tells_every_admin(
    app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let sam = sam().await?;
    let ben = fixtures::staff("Ben Ang", "ben@recordant.test").await?;
    let (a, admin) = (office.pair.a.company, &office.pair.both);
    let nina = fixtures::user("Nina Reyes", "nina@delacruz.test").await?;
    fixtures::member(a, nina.id, "Admin").await?;
    let mail = mail::fake();

    let access = asks(&app, &office, &sam, true).await?;
    assert!(mail.queued::<SupportAsked>().is_empty());
    let approve = format!("/console/companies/{a}/support/{access}/approve");
    // One is not enough.
    posts(&app, &office, &sam, &approve, json!({}))
        .await
        .assert_forbidden();
    assert_eq!(state(access).await?.0, "waiting");
    assert!(mail.queued::<SupportEmergency>().is_empty());
    assert!(!app::support::emergency_now().await?);
    // Nor does the second do it from a screen that was left open.
    app.post(&approve)
        .acting_as(&ben)
        .json(json!({}))
        .await
        .assert_invalid_messages(&[("reentry", NEEDED)]);
    // It is not an admin's to give on the company's page.
    posts(
        &app,
        &office,
        admin,
        format!("{PAGE}/{access}/approve"),
        json!({ "hours": 1 }),
    )
    .await
    .assert_not_found();

    posts(&app, &office, &ben, &approve, json!({}))
        .await
        .assert_redirect_to(CONSOLE);
    assert_eq!(state(access).await?, ("open".to_owned(), Some(60), false));
    for who in [admin, &nina] {
        mail.assert_queued_where::<SupportEmergency>(|sent| {
            let email = sent.mailable();
            email.name == who.name && email.ticket == "T-2041"
        });
    }
    // We are told too, at once.
    let told: Option<i64> =
        db::query!("SELECT count(*) FROM alerts WHERE kind = 'emergency_access'")
            .scalar()
            .await?;
    assert_eq!(told, Some(1));
    let entry = &logged(a, "support.emergency").await?[0];
    assert_eq!((entry.0, entry.1), (access, ben.id));
    assert!(app::support::emergency_now().await?);

    // Everything but what is Confidential.
    let lease = *office.pair.a.documents.last().expect("the Lease contract");
    let slip = filed_in(office.payroll, &office).await?;
    let letter = filed_in(office.personnel, &office).await?;
    for (document, status) in [(lease, 200), (slip, 200), (letter, 404)] {
        let page = looks(
            &app,
            &office,
            &sam,
            access,
            &format!("/documents/{document}"),
        )
        .await;
        assert_eq!(page.status(), status);
    }

    // Once it is over there is nothing left to be alerted of.
    support_ends(a, access, admin.id).await?;
    assert!(!app::support::emergency_now().await?);
    Ok(())
}

/// Each side's page lists what was asked: the company's with the Folders its
/// admin can give, ours with every company that can be asked.
#[laravel::test(app = turned_on)]
async fn both_pages_list_what_was_asked(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let sam = sam().await?;
    let ben = fixtures::staff("Ben Ang", "ben@recordant.test").await?;
    let (a, b, admin) = (
        office.pair.a.company,
        office.pair.b.company,
        &office.pair.both,
    );
    // On the list of the Confidential folder to look, not to manage.
    fixtures::grant_person(a, office.personnel, admin.id, "view").await?;
    let open =
        fixtures::support(a, sam.id, Some((&[office.contracts, office.payroll], 60))).await?;
    let waits = fixtures::support(a, ben.id, None).await?;
    let theirs = fixtures::support(b, sam.id, None).await?;

    let page = app
        .get(PAGE)
        .acting_as(admin)
        .with_session(session(&office, None))
        .await;
    page.assert_ok();
    let props = page.assert_inertia();
    let ids = |list: &str, key: &str| -> Vec<String> {
        let list = props.prop(list).and_then(Value::as_array).expect("a list");
        let mut ids: Vec<_> = list
            .iter()
            .map(|one| one[key].as_str().expect("text").to_owned())
            .collect();
        ids.sort();
        ids
    };
    let text = |ids: &[Ulid]| {
        let mut ids: Vec<_> = ids.iter().map(ToString::to_string).collect();
        ids.sort();
        ids
    };
    assert_eq!(ids("requests", "id"), text(&[open, waits]));
    // What an admin can give is what they manage.
    let managed = [office.general, office.contracts, office.payroll];
    assert_eq!(ids("folders", "id"), text(&managed));
    let list = props.prop("requests").and_then(Value::as_array);
    let given = list
        .expect("a list")
        .iter()
        .find(|one| one["id"] == json!(open));
    // Payroll is inside Contracts, which says it already.
    assert_eq!(
        given.expect("the open one")["folders"],
        json!(["Contracts"])
    );

    let page = app.get(CONSOLE).acting_as(&sam).await;
    page.assert_ok();
    let props = page.assert_inertia();
    let list = props.prop("requests").and_then(Value::as_array);
    let mut own: Vec<_> = list
        .expect("a list")
        .iter()
        .map(|one| {
            let of = one["company_id"].as_str().expect("an id").to_owned();
            (
                one["id"].as_str().expect("an id").to_owned(),
                of,
                one["own"] == json!(true),
            )
        })
        .collect();
    own.sort();
    let mut all = vec![
        (open.to_string(), a.to_string(), true),
        (waits.to_string(), a.to_string(), false),
        (theirs.to_string(), b.to_string(), true),
    ];
    all.sort();
    assert_eq!(own, all);
    // A company that leaves is not one to ask.
    for (left, companies) in [(false, vec![a, b]), (true, vec![b])] {
        leaving::set(a, left).await?;
        let page = app.get(CONSOLE).acting_as(&sam).await;
        let props = page.assert_inertia();
        let list = props.prop("companies").and_then(Value::as_array);
        let ids: Vec<_> = list
            .expect("a list")
            .iter()
            .map(|one| one["id"].as_str().expect("an id").to_owned())
            .collect();
        assert_eq!(ids.len(), companies.len());
        assert!(companies.iter().all(|one| ids.contains(&one.to_string())));
    }
    Ok(())
}

/// The database holds the rules of its own, against the app's login.
#[laravel::test(app = turned_on)]
async fn the_database_refuses_what_the_app_would_not_do(_app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let sam = sam().await?;
    let (a, admin, jose) = (office.pair.a.company, office.pair.both.id, office.jose.id);
    let contracts = [office.contracts];
    let waits = fixtures::support(a, sam.id, None).await?;
    let open = fixtures::support(a, sam.id, Some((&contracts, 60))).await?;
    let ended = fixtures::support(a, sam.id, Some((&contracts, 60))).await?;
    support_ends(a, ended, admin).await?;
    let id = laravel::str::ulid();
    let tries: [(&str, String); 9] = [
        ("only our staff ask", format!(
            "INSERT INTO support_accesses (company_id, id, kind, staff_id, ticket, reason, hours)
             VALUES ('{a}', '{id}', 'asked', {jose}, 'T', 'Why', 1)")),
        ("only an admin of the company decides", format!(
            "UPDATE support_accesses SET state = 'open', decided_by = {}, ends_at = now() + interval '1 hour' WHERE id = '{waits}'", sam.id)),
        ("only an admin of the company decides", format!(
            "UPDATE support_accesses SET state = 'refused', decided_by = {jose} WHERE id = '{waits}'")),
        ("no more than was asked for", format!(
            "UPDATE support_accesses SET state = 'open', decided_by = {admin}, ends_at = now() + interval '5 hours' WHERE id = '{waits}'")),
        ("stays over", format!(
            "UPDATE support_accesses SET ends_at = now() + interval '3 hours' WHERE id = '{open}'")),
        ("stays over", format!(
            "UPDATE support_accesses SET state = 'open', ended_by = NULL WHERE id = '{ended}'")),
        ("what was decided", format!(
            "UPDATE support_accesses SET state = 'ended', ended_by = {admin}, downloads = NOT downloads WHERE id = '{open}'")),
        ("Folders are opened when", format!(
            "INSERT INTO support_access_folders (company_id, access_id, folder_id, acl_folder_id, confidential)
             VALUES ('{a}', '{open}', '{}', '{}', false)", office.general, office.general)),
        ("permission denied", format!("DELETE FROM support_accesses WHERE id = '{open}'")),
    ];
    for (reason, sql) in tries {
        let tried = tenancy::within(a, async |tx| {
            tx.query(db::AssertSqlSafe(sql.clone())).statement().await
        });
        let error = tried.await.expect_err(&sql);
        assert!(
            format!("{error:?}").contains(reason),
            "{sql}\nrefused for another reason: {error:?}"
        );
    }
    Ok(())
}

#[laravel::test(app = turned_on)]
async fn the_log_names_our_staff_and_nobody_elses(_app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let sam = sam().await?;
    let a = office.pair.a.company;
    // One who was never let in here has no name in the company's log.
    let ben = fixtures::staff("Ben Ang", "ben@recordant.test").await?;
    fixtures::support(a, sam.id, None).await?;
    tenancy::within(a, async |tx| {
        let event = Event::SupportOpened {
            page: "folders",
            about: None,
        };
        activity::record(tx, a, Some(ben.id), &event).await
    })
    .await?;
    let names = tenancy::within(a, async |tx| {
        let row = db::query!(
            tx,
            "SELECT our_staff({sam.id}) AS sam, our_staff({office.jose.id}) AS jose"
        )
        .select_one()
        .await?
        .expect("a row");
        Ok((
            row.try_get::<Option<String>>("sam")?,
            row.try_get::<Option<String>>("jose")?,
        ))
    })
    .await?;
    assert_eq!(names, (Some("Sam Cruz".to_owned()), None));
    Ok(())
}
