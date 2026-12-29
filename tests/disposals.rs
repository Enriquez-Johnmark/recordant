//! W11.3 (D-033, D-041, D-237, F11.3): disposing of what is past its
//! retention, through the app's routes, in a look-alike pair of companies.
//! One admin prepares it and another approves it, what may not go stays, the
//! certificate says what went, and who may not know of all of it is told of
//! none. That a restore does not bring it back is in tests/restore.rs.

mod support;

use app::disposals::{CHOOSE, DECIDED, NOT_ANY_MORE, NOTHING_IS_OVER, NOTHING_LEFT, TOO_MANY};
use app::jobs::{ClearExports, RemoveFiles};
use app::models::User;
use app::tenancy;
use app::testing::{fixtures, reentered};
use laravel::db;
use laravel::queue;
use laravel::str::{self, Ulid};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::civil::Date;
use laravel::time::{Timestamp, ToSpan};
use serde_json::{Value, json};
use support::folders::{Office, in_a, office};
use support::trash::{filed, trash_document};

const LAW: &str = "Our adviser’s letter of March 3";

/// The office with a type of five years, and a second admin.
struct Archive {
    office: Office,
    ana: User,
    kind: Ulid,
}

impl Archive {
    const fn company(&self) -> Ulid {
        self.office.pair.a.company
    }

    /// The admin who prepares.
    const fn maria(&self) -> &User {
        &self.office.pair.both
    }
}

async fn archive(app: &Application) -> laravel::Result<Archive> {
    app.travel_to("2031-06-15T02:00:00Z".parse::<Timestamp>()?);
    let office = office().await?;
    let a = office.pair.a.company;
    let ana = fixtures::user("Ana Lim", "ana.lim@delacruz.test").await?;
    fixtures::member(a, ana.id, "Admin").await?;
    let kind = fixtures::custom_type(a, "Lease", "Unit").await?.0;
    db::query!(
        "UPDATE document_types SET keep_years = 5, keep_from = 'document_date', keep_source = {LAW} WHERE id = {kind}"
    )
    .update()
    .await?;
    Ok(Archive { office, ana, kind })
}

fn ago(years: i32) -> Date {
    let today = app::details::today().expect("a day");
    today.checked_sub(years.years()).expect("a day")
}

/// A filed Document of that type, dated so many years ago.
async fn dated(
    archive: &Archive,
    (folder, title): (Ulid, &str),
    years: i32,
) -> laravel::Result<Ulid> {
    let id = filed(archive.company(), folder, title, archive.office.jose.id).await?;
    let (kind, day) = (archive.kind, ago(years));
    db::query!(
        "UPDATE documents SET document_type_id = {kind}, document_date = {day} WHERE id = {id}"
    )
    .update()
    .await?;
    Ok(id)
}

/// Signed in as of company A, with the password typed again just now.
fn typed(archive: &Archive) -> Value {
    json!({
        "company_id": archive.company().to_string(),
        "reentry.confirmed_at": laravel::now().timestamp().as_second(),
    })
}

async fn send(
    app: &Application,
    archive: &Archive,
    by: &User,
    uri: &str,
    body: &Value,
) -> TestResponse {
    app.post(uri)
        .acting_as(by)
        .with_session(in_a(&archive.office))
        .json(body)
        .await
}

async fn approve(app: &Application, archive: &Archive, by: &User, disposal: Ulid) -> TestResponse {
    app.post(format!("/disposals/{disposal}/approve"))
        .acting_as(by)
        .with_session(typed(archive))
        .json(json!({}))
        .await
}

async fn get(app: &Application, archive: &Archive, by: &User, uri: &str) -> TestResponse {
    app.get(uri)
        .acting_as(by)
        .with_session(in_a(&archive.office))
        .await
}

async fn remove(app: &Application, archive: &Archive, by: &User, uri: &str) -> TestResponse {
    app.delete(uri)
        .acting_as(by)
        .with_session(in_a(&archive.office))
        .await
}

/// What a page shows `by`.
async fn shown(app: &Application, archive: &Archive, by: &User, uri: &str) -> Value {
    let page = get(app, archive, by, uri).await;
    page.assert_ok()
        .assert_inertia()
        .prop("shown")
        .cloned()
        .expect("shown")
}

/// Have Maria prepare one of `documents`, and give its id.
async fn prepared(
    app: &Application,
    archive: &Archive,
    documents: &[Ulid],
) -> laravel::Result<Ulid> {
    let chosen = json!({ "documents": documents });
    let answer = send(app, archive, archive.maria(), "/disposals", &chosen).await;
    let a = archive.company();
    let id: Option<Ulid> = db::query!(
        "SELECT id FROM disposals WHERE company_id = {a} ORDER BY prepared_at DESC, id DESC LIMIT 1"
    )
    .scalar()
    .await?;
    let id = id.expect("a disposal");
    answer.assert_redirect_to(format!("/disposals/{id}"));
    Ok(id)
}

async fn there(documents: &[Ulid]) -> laravel::Result<Vec<bool>> {
    let mut there = Vec::new();
    for id in documents {
        let one: Option<bool> = db::query!(
            "SELECT EXISTS (SELECT 1 FROM documents WHERE id = {id} AND trashed_at IS NULL)"
        )
        .scalar()
        .await?;
        there.push(one == Some(true));
    }
    Ok(there)
}

fn titles(shown: &Value) -> Vec<&str> {
    let lines = shown["lines"].as_array().expect("lines");
    let title = |line: &Value| line["title"].is_string();
    assert!(lines.iter().all(title), "{lines:?}");
    lines
        .iter()
        .filter_map(|line| line["title"].as_str())
        .collect()
}

/// The entries of company A for these actions, with what each says.
async fn entries(company: Ulid, like: &str) -> laravel::Result<Vec<(String, Option<i64>, Value)>> {
    let rows = db::query!(
        "SELECT l.action, l.actor_id, coalesce(p.payload::text, '{{}}')
         FROM activity_log l
         LEFT JOIN activity_payloads p ON p.company_id = l.company_id AND p.entry_id = l.id
         JOIN activity_chain c ON c.company_id = l.company_id AND c.entry_id = l.id
         WHERE l.company_id = {company} AND l.action LIKE {like} ORDER BY c.position"
    )
    .select_as::<(String, Option<i64>, String)>()
    .await?;
    rows.into_iter()
        .map(|(action, by, payload)| Ok((action, by, serde_json::from_str(&payload)?)))
        .collect()
}

#[laravel::test]
async fn one_admin_prepares_and_another_approves(app: Application) -> laravel::Result<()> {
    let sent = queue::fake();
    let archive = archive(&app).await?;
    let (a, maria, ana) = (archive.company(), archive.maria(), &archive.ana);
    let contracts = archive.office.contracts;
    let old = dated(&archive, (contracts, "Lease of Unit 3B"), 9).await?;
    let older = dated(&archive, (contracts, "Lease of Unit 4"), 12).await?;
    let second = fixtures::version(a, old, maria.id).await?;

    let disposal = prepared(&app, &archive, &[old, older]).await?;
    assert_eq!(
        there(&[old, older]).await?,
        [true, true],
        "nothing is deleted yet"
    );
    let uri = format!("/disposals/{disposal}");
    let hers = shown(&app, &archive, maria, &uri).await;
    assert_eq!(titles(&hers), ["Lease of Unit 4", "Lease of Unit 3B"]);
    assert_eq!(hers["may_approve"], false);
    assert_eq!(hers["approvers"], json!(["Ana Lim"]));
    assert_eq!(
        hers["lines"][0]["allowed"],
        json!({
            "type_name": "Lease",
            "rule": { "years": 5, "from": "document_date", "source": LAW },
            "counted_from": ago(12),
            "until": ago(7),
        })
    );
    assert_eq!(hers["lines"][0]["folder"], "Contracts");
    get(&app, &archive, maria, &format!("{uri}/certificate"))
        .await
        .assert_not_found();

    // Not by whoever prepared it, and not without the password.
    approve(&app, &archive, maria, disposal)
        .await
        .assert_invalid_messages(&[(
            "disposal",
            "You prepared it, so another admin has to approve it: Ana Lim.",
        )]);
    send(&app, &archive, ana, &format!("{uri}/approve"), &json!({}))
        .await
        .assert_invalid(&["reentry"]);
    assert_eq!(there(&[old, older]).await?, [true, true]);
    sent.assert_nothing_pushed();

    assert_eq!(shown(&app, &archive, ana, &uri).await["may_approve"], true);
    approve(&app, &archive, ana, disposal)
        .await
        .assert_redirect_to(uri.clone());
    assert_eq!(there(&[old, older]).await?, [false, false]);
    let left: Option<i64> =
        db::query!("SELECT count(*) FROM documents WHERE id IN ({old}, {older})")
            .scalar()
            .await?;
    assert_eq!(left, Some(0), "nor are they in Trash");
    // Every copy of the files goes, and each is in the ledger.
    sent.assert_pushed_times::<RemoveFiles>(2);
    sent.assert_pushed_where::<RemoveFiles>(|job| {
        job.company_id == a
            && job.every_copy
            && job.erased_document == Some(old)
            && job.keys.len() == 2
    });
    sent.assert_pushed_where::<ClearExports>(|job| job.company_id == a);
    let noted: Option<i64> = db::query!(
        "SELECT count(*) FROM deletions_due
         WHERE company_id = {a} AND kind = 'document' AND category = 'disposal' AND item_id IN ({old}, {older})"
    )
    .scalar()
    .await?;
    assert_eq!(noted, Some(2));

    let said = entries(a, "dispos%").await?;
    assert_eq!(
        said,
        [
            ("disposal.prepared".to_owned(), Some(maria.id), json!({})),
            (
                "disposal.done".to_owned(),
                Some(ana.id),
                json!({ "documents": 2, "alone": false })
            ),
        ]
    );
    let deleted = entries(a, "document.permanently_deleted").await?;
    assert_eq!(deleted.len(), 2);
    let (_, by, values) = &deleted[0];
    assert_eq!(*by, Some(ana.id));
    assert_eq!(values["title"], "Lease of Unit 4");
    assert_eq!(values["category"], "disposal");
    assert_eq!(
        values["reason"],
        format!("It was kept for 5 years from the document date, as its type says: {LAW}")
    );

    // What it was is there for both, and on the certificate.
    let done = shown(&app, &archive, maria, &uri).await;
    assert_eq!(titles(&done), ["Lease of Unit 4", "Lease of Unit 3B"]);
    assert_eq!(done["state"], "done");
    assert_eq!(done["may_approve"], false);
    assert_eq!(
        done["lines"][1]["versions"].as_array().map(Vec::len),
        Some(2)
    );
    let list = shown(&app, &archive, ana, "/disposals").await;
    assert_eq!(list["prepared"], json!([]));
    assert_eq!(list["done"][0]["id"], json!(disposal));
    assert_eq!(list["done"][0]["documents"], 2);
    let certificate = get(&app, &archive, ana, &format!("{uri}/certificate")).await;
    let certificate = certificate.assert_ok();
    let at = done["decided_at"].as_str().expect("a time");
    let at: Timestamp = at.parse()?;
    let on = app::mail::manila(at.as_second());
    let expires = app::mail::manila((at + 2880.hours()).as_second());
    for line in [
        "Company:          Dela Cruz Trading",
        &format!("Our number:       {disposal}"),
        &format!("Prepared:         {on} by Maria"),
        &format!("Approved:         {on} by Ana Lim"),
        "Disposed of:      2 Documents",
        "One admin prepared it and another approved it.",
        "1. Lease of Unit 4",
        &format!("   Number:      {older}"),
        "   Kept until:  June 15, 2024 (5 years from the document date, June 15, 2019)",
        &format!("   Required by: {LAW}"),
        "2. Lease of Unit 3B",
        "   Version 2:   SHA-256 ",
        &format!("  {expires}, which is 120 days after they were deleted."),
    ] {
        certificate.assert_see(line);
    }
    assert!(
        certificate
            .header("content-type")
            .is_some_and(|kind| kind.starts_with("text/plain"))
    );
    let gone: Option<bool> =
        db::query!("SELECT EXISTS (SELECT 1 FROM versions WHERE id = {second})")
            .scalar()
            .await?;
    assert_eq!(gone, Some(false));

    // It is decided once.
    approve(&app, &archive, ana, disposal)
        .await
        .assert_invalid_messages(&[("disposal", DECIDED)]);
    remove(&app, &archive, ana, &uri)
        .await
        .assert_invalid_messages(&[("disposal", DECIDED)]);
    remove(&app, &archive, ana, &format!("{uri}/documents/{old}"))
        .await
        .assert_invalid_messages(&[("disposal", DECIDED)]);
    Ok(())
}

/// Whoever prepared it approves it only when nobody else could, and the
/// certificate says so.
#[laravel::test]
async fn an_admin_alone_is_said_to_be_alone(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let archive = archive(&app).await?;
    let (a, maria, ana) = (archive.company(), archive.maria(), &archive.ana);
    let personnel = archive.office.personnel;
    fixtures::grant_person(a, personnel, maria.id, "manage").await?;
    let secret = dated(&archive, (personnel, "File of R. Cruz"), 9).await?;
    let disposal = prepared(&app, &archive, &[secret]).await?;
    let uri = format!("/disposals/{disposal}");

    // Ana, once she manages that Folder, could; one who left the company or
    // is no admin could not.
    fixtures::grant_person(a, personnel, ana.id, "manage").await?;
    approve(&app, &archive, maria, disposal)
        .await
        .assert_invalid(&["disposal"]);
    for no_more in [
        "UPDATE memberships SET deactivated_at = now(), deactivated_by = user_id",
        "UPDATE memberships SET deactivated_at = NULL, deactivated_by = NULL, role_id = (SELECT id FROM roles r WHERE r.company_id = memberships.company_id AND r.name = 'Staff')",
    ] {
        let sql = format!(
            "{no_more} WHERE company_id = '{a}' AND user_id = {}",
            ana.id
        );
        db::transaction(async |tx| {
            tx.query(db::AssertSqlSafe(sql)).unprepared().await?;
            Ok(())
        })
        .await?;
        let hers = shown(&app, &archive, maria, &uri).await;
        assert_eq!(hers["approvers"], json!([]), "{no_more}");
        assert_eq!(hers["may_approve"], true);
    }
    approve(&app, &archive, maria, disposal)
        .await
        .assert_redirect_to(uri.clone());
    assert_eq!(there(&[secret]).await?, [false]);
    get(&app, &archive, maria, &format!("{uri}/certificate"))
        .await
        .assert_ok()
        .assert_see("The same person prepared and approved it: no other admin managed all of its\nFolders at that time.");
    let said = entries(a, "disposal.done").await?;
    assert_eq!(said[0].2, json!({ "documents": 1, "alone": true }));
    Ok(())
}

#[laravel::test]
async fn what_may_not_go_any_more_stays(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let archive = archive(&app).await?;
    let (a, maria, ana) = (archive.company(), archive.maria(), &archive.ana);
    let contracts = archive.office.contracts;
    let mut all = Vec::new();
    for title in ["Goes", "Held", "Longer", "In Trash", "Redated"] {
        all.push(dated(&archive, (contracts, title), 9).await?);
    }
    let disposal = prepared(&app, &archive, &all).await?;
    let uri = format!("/disposals/{disposal}");
    let [goes, held, longer, trashed, redated] = all[..] else {
        panic!("five")
    };
    fixtures::hold(a, "Cruz case", "document", held, maria.id).await?;
    db::query!(
        "INSERT INTO kept_longer (company_id, document_id, keep_until, reason, kept_by)
         VALUES ({a}, {longer}, '2040-01-01', 'An audit', {maria.id})"
    )
    .insert()
    .await?;
    trash_document(a, trashed, maria.id).await?;
    let day = ago(1);
    db::query!("UPDATE documents SET document_date = {day} WHERE id = {redated}")
        .update()
        .await?;

    let hers = shown(&app, &archive, ana, &uri).await;
    let can: Vec<_> = hers["lines"]
        .as_array()
        .expect("lines")
        .iter()
        .map(|line| {
            (
                line["title"].as_str().expect("a title"),
                !line["allowed"].is_null(),
            )
        })
        .collect();
    assert_eq!(
        can,
        [
            ("Goes", true),
            ("Held", false),
            ("Longer", false),
            ("In Trash", false),
            ("Redated", false)
        ]
    );
    // Every Document of it is locked before it is judged, so that whoever puts
    // one on hold at that moment waits, or is seen. (A test is one
    // transaction: nobody waits here.)
    let last_lock = async || {
        db::query!("SELECT xmax::text FROM documents WHERE id = {redated}")
            .scalar::<String>()
            .await
    };
    let before = last_lock().await?;
    let answer = approve(&app, &archive, ana, disposal).await;
    answer.assert_redirect_to(uri.clone());
    assert_ne!(last_lock().await?, before, "it was locked");
    app.get(&uri)
        .acting_as(ana)
        .with_cookies_from(&answer)
        .await
        .assert_inertia()
        .flash(
            "status",
            "1 Document deleted for good. 4 Documents stay: they can’t be disposed of any more.",
        );
    assert_eq!(
        there(&[goes, held, longer, trashed, redated]).await?,
        [false, true, true, false, true]
    );
    let in_trash: Option<bool> =
        db::query!("SELECT EXISTS (SELECT 1 FROM documents WHERE id = {trashed})")
            .scalar()
            .await?;
    assert_eq!(in_trash, Some(true), "what is in Trash stays there");
    // The certificate names what went and nothing else.
    assert_eq!(titles(&shown(&app, &archive, ana, &uri).await), ["Goes"]);

    // One with nothing that may go is not approved, and can be cancelled.
    let again = dated(&archive, (contracts, "Again"), 9).await?;
    let disposal = prepared(&app, &archive, &[again]).await?;
    fixtures::hold(a, "Another", "document", again, maria.id).await?;
    let uri = format!("/disposals/{disposal}");
    assert_eq!(shown(&app, &archive, ana, &uri).await["may_approve"], false);
    approve(&app, &archive, ana, disposal)
        .await
        .assert_invalid_messages(&[("disposal", NOTHING_LEFT)]);
    remove(&app, &archive, ana, &uri)
        .await
        .assert_redirect_to("/disposals");
    assert_eq!(there(&[again]).await?, [true]);
    let cancelled = shown(&app, &archive, ana, &uri).await;
    assert_eq!(
        (&cancelled["state"], &cancelled["may_approve"]),
        (&json!("cancelled"), &json!(false))
    );
    let list = shown(&app, &archive, ana, "/disposals").await;
    assert_eq!((&list["prepared"], &list["total"]), (&json!([]), &json!(1)));
    let said = entries(a, "disposal.cancelled").await?;
    assert_eq!(
        said,
        [("disposal.cancelled".to_owned(), Some(ana.id), json!({}))]
    );
    get(&app, &archive, ana, &format!("{uri}/certificate"))
        .await
        .assert_not_found();
    Ok(())
}

#[laravel::test]
async fn only_what_is_over_goes_in_one(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let archive = archive(&app).await?;
    let (a, maria) = (archive.company(), archive.maria());
    let office = &archive.office;
    let none = json!({ "longest": true });
    send(&app, &archive, maria, "/disposals", &none)
        .await
        .assert_invalid_messages(&[("documents", NOTHING_IS_OVER)]);
    let over = dated(&archive, (office.contracts, "Over"), 9).await?;
    let not_yet = dated(&archive, (office.contracts, "Not yet"), 5).await?;
    let closed = dated(&archive, (office.personnel, "Closed"), 20).await?;
    let held = dated(&archive, (office.contracts, "Held"), 20).await?;
    fixtures::hold(a, "Cruz case", "document", held, maria.id).await?;
    let trashed = dated(&archive, (office.contracts, "In Trash"), 20).await?;
    trash_document(a, trashed, maria.id).await?;
    let theirs = *office.pair.b.documents.last().expect("B's Lease");

    // The same words, whatever keeps one out.
    for wrong in [not_yet, closed, held, trashed, theirs, str::ulid()] {
        for chosen in [vec![wrong], vec![over, wrong]] {
            send(
                &app,
                &archive,
                maria,
                "/disposals",
                &json!({ "documents": chosen }),
            )
            .await
            .assert_invalid_messages(&[("documents", NOT_ANY_MORE)]);
        }
    }
    for (chosen, why) in [
        (json!({ "documents": [] }), CHOOSE),
        (json!({}), CHOOSE),
        (json!({ "documents": ["x"] }), NOT_ANY_MORE),
        (
            json!({ "documents": (0..101).map(|_| str::ulid()).collect::<Vec<_>>() }),
            TOO_MANY,
        ),
    ] {
        send(&app, &archive, maria, "/disposals", &chosen)
            .await
            .assert_invalid_messages(&[("documents", why)]);
    }
    let made: Option<i64> = db::query!("SELECT count(*) FROM disposals")
        .scalar()
        .await?;
    assert_eq!(made, Some(0));

    // The hundred that are over the longest, and one chosen twice is one.
    let mut old = Vec::new();
    for at in 0..100 {
        old.push(dated(&archive, (office.payroll, &format!("Old {at}")), 10).await?);
    }
    send(&app, &archive, maria, "/disposals", &none)
        .await
        .assert_redirect();
    let list = shown(&app, &archive, maria, "/disposals").await;
    assert_eq!(list["prepared"][0]["documents"], 100);
    let id = list["prepared"][0]["id"].as_str().expect("an id");
    let it = shown(&app, &archive, maria, &format!("/disposals/{id}")).await;
    assert!(titles(&it).iter().all(|title| title.starts_with("Old ")));
    let twice = prepared(&app, &archive, &[over, over]).await?;
    let uri = format!("/disposals/{twice}");
    assert_eq!(titles(&shown(&app, &archive, maria, &uri).await), ["Over"]);

    // A hundred chosen one by one are not too many either.
    let chosen = prepared(&app, &archive, &old).await?;
    let uri_of_all = format!("/disposals/{chosen}");
    let it = shown(&app, &archive, maria, &uri_of_all).await;
    assert_eq!(titles(&it).len(), 100);

    // Taken out, it stays.
    for wrong in [not_yet, theirs] {
        remove(&app, &archive, maria, &format!("{uri}/documents/{wrong}"))
            .await
            .assert_not_found();
    }
    remove(&app, &archive, maria, &format!("{uri}/documents/{over}"))
        .await
        .assert_redirect_to(uri.clone());
    assert_eq!(shown(&app, &archive, maria, &uri).await["lines"], json!([]));
    assert_eq!(there(&[over]).await?, [true]);
    Ok(())
}

#[laravel::test]
async fn a_page_holds_fifty_that_are_done(app: Application) -> laravel::Result<()> {
    let archive = archive(&app).await?;
    let (a, maria, ana) = (archive.company(), archive.maria(), &archive.ana);
    db::query!(
        "INSERT INTO disposals (company_id, id, prepared_by)
         SELECT {a}, '01K' || lpad(n::text, 23, '0'), {maria.id} FROM generate_series(1, 351) AS n"
    )
    .insert()
    .await?;
    db::query!("UPDATE disposals SET state = 'done', decided_by = {ana.id} WHERE company_id = {a}")
        .update()
        .await?;
    // The latest first, and one past the last page is the first.
    for (asked, at, first, many) in [
        ("", 1, 351, 50),
        ("?page=2", 2, 301, 50),
        ("?page=8", 8, 1, 1),
        ("?page=9", 1, 351, 50),
    ] {
        let list = shown(&app, &archive, ana, &format!("/disposals{asked}")).await;
        let done = list["done"].as_array().expect("those that are done");
        assert_eq!((&list["page"], &list["total"]), (&json!(at), &json!(351)));
        assert_eq!(done.len(), many, "{asked}");
        assert_eq!(done[0]["id"], format!("01K{first:023}"), "{asked}");
    }
    Ok(())
}

/// An admin who may not know of one Document in it learns of no disposal,
/// before and after, also once the Folder is gone.
#[laravel::test]
async fn who_may_not_know_of_all_is_told_of_none(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let archive = archive(&app).await?;
    let (a, maria, ana) = (archive.company(), archive.maria(), &archive.ana);
    let office = &archive.office;
    let vault = fixtures::folder(a, None, "Vault", true).await?;
    fixtures::grant_person(a, vault, maria.id, "manage").await?;
    fixtures::confidential(a, vault).await?;
    let open = dated(&archive, (office.contracts, "Open"), 9).await?;
    let secret = dated(&archive, (vault, "File of R. Cruz"), 9).await?;
    let disposal = prepared(&app, &archive, &[open, secret]).await?;
    let uri = format!("/disposals/{disposal}");
    let learns_nothing = async |when: &str| {
        let list = shown(&app, &archive, ana, "/disposals").await;
        assert_eq!(list["prepared"], json!([]), "{when}");
        assert_eq!(
            (&list["done"], &list["total"]),
            (&json!([]), &json!(0)),
            "{when}"
        );
        for uri in [uri.clone(), format!("{uri}/certificate")] {
            get(&app, &archive, ana, &uri).await.assert_not_found();
        }
        approve(&app, &archive, ana, disposal)
            .await
            .assert_not_found();
        remove(&app, &archive, ana, &uri).await.assert_not_found();
        remove(&app, &archive, ana, &format!("{uri}/documents/{open}"))
            .await
            .assert_not_found();
        get(&app, &archive, ana, "/activity")
            .await
            .assert_ok()
            .assert_dont_see("disposal.");
    };
    learns_nothing("while it waits").await;
    assert_eq!(
        shown(&app, &archive, maria, &uri).await["approvers"],
        json!([])
    );
    approve(&app, &archive, maria, disposal)
        .await
        .assert_redirect_to(uri.clone());
    learns_nothing("once it is done").await;
    get(&app, &archive, maria, "/activity")
        .await
        .assert_see("approved the disposal of 2 Documents, with no other admin who could");

    // The Folder goes, and nobody can say who managed it.
    app.delete(format!("/folders/{vault}"))
        .acting_as(maria)
        .with_session(typed(&archive))
        .await
        .assert_redirect();
    learns_nothing("once the Folder is gone").await;

    // One of an open Folder that is gone is for every admin, as before.
    let shelf = fixtures::folder(a, None, "Shelf", false).await?;
    let plain = dated(&archive, (shelf, "Plain"), 9).await?;
    let another = prepared(&app, &archive, &[plain]).await?;
    approve(&app, &archive, ana, another)
        .await
        .assert_redirect();
    app.delete(format!("/folders/{shelf}"))
        .acting_as(maria)
        .with_session(typed(&archive))
        .await
        .assert_redirect();
    let list = shown(&app, &archive, ana, "/disposals").await;
    assert_eq!(list["done"].as_array().map(Vec::len), Some(1));
    assert_eq!(list["done"][0]["id"], json!(another));
    Ok(())
}

/// Erasing a person's details takes a title off the certificate too.
#[laravel::test]
async fn an_erased_title_is_on_no_certificate(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let archive = archive(&app).await?;
    let (a, ana) = (archive.company(), &archive.ana);
    let file = dated(&archive, (archive.office.contracts, "File of R. Cruz"), 9).await?;
    let disposal = prepared(&app, &archive, &[file]).await?;
    approve(&app, &archive, ana, disposal)
        .await
        .assert_redirect();
    let entry: Option<Ulid> = db::query!(
        "SELECT id FROM activity_log WHERE subject_id = {file} AND action = 'document.permanently_deleted'"
    )
    .scalar()
    .await?;
    let entry = entry.expect("the entry");
    let reader = app::activity::Reader {
        user: ana.id,
        abilities: app::abilities::of(a, ana.id).await?,
    };
    app::personal_data::erase_details(&reentered(), a, reader, &[entry]).await?;
    let uri = format!("/disposals/{disposal}");
    let it = shown(&app, &archive, ana, &uri).await;
    assert_eq!(it["lines"][0]["title"], Value::Null);
    let certificate = get(&app, &archive, ana, &format!("{uri}/certificate")).await;
    certificate
        .assert_ok()
        .assert_see("1. (its title was erased)")
        .assert_dont_see("Cruz\n");
    Ok(())
}

/// Had the app forgotten, the database holds the order.
#[laravel::test]
async fn the_database_keeps_a_disposal_in_order(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let archive = archive(&app).await?;
    let (a, maria, ana, vera) = (
        archive.company(),
        archive.maria().id,
        archive.ana.id,
        archive.office.vera.id,
    );
    let one = dated(&archive, (archive.office.contracts, "One"), 9).await?;
    let disposal = prepared(&app, &archive, &[one]).await?;
    let folder = archive.office.contracts;
    let refused = async |sql: String, why: &str| {
        let done = tenancy::within(a, async |tx| {
            tx.query(db::AssertSqlSafe(sql.clone()))
                .unprepared()
                .await?;
            Ok(())
        })
        .await;
        let error = format!("{:#}", done.expect_err(&sql));
        assert!(error.contains(why), "{sql}: {error}");
    };
    let decide = |state: &str, by: i64, alone: bool| {
        format!(
            "UPDATE disposals SET state = '{state}', decided_by = {by}, alone = {alone} WHERE id = '{disposal}'"
        )
    };
    let new = str::ulid();
    for (sql, why) in [
        (
            decide("done", ana, false),
            "once all that is in it is deleted",
        ),
        (decide("cancelled", vera, false), "only an admin"),
        (
            format!(
                "DELETE FROM disposal_items; {}",
                decide("done", maria, false)
            ),
            "disposals_need_a_second_admin",
        ),
        (
            format!("DELETE FROM disposal_items; {}", decide("done", ana, true)),
            "disposals_need_a_second_admin",
        ),
        (
            format!(
                "INSERT INTO disposals (company_id, id, prepared_by) VALUES ('{a}', '{new}', {vera})"
            ),
            "only an admin",
        ),
        ("DELETE FROM disposals".to_owned(), "permission denied"),
        (
            format!("UPDATE disposals SET prepared_by = {ana}"),
            "permission denied",
        ),
        (
            format!("UPDATE disposal_items SET document_id = '{new}'"),
            "permission denied",
        ),
        (
            "UPDATE disposal_items SET type_name = 'Lease'".to_owned(),
            "disposal_items_say_all_or_nothing",
        ),
        (
            format!(
                "INSERT INTO disposal_items (company_id, disposal_id, document_id, folder_id)
                 SELECT '{a}', '{disposal}', '01K' || lpad(n::text, 23, '0'), '{folder}' FROM generate_series(1, 100) AS n"
            ),
            "100 Documents at most",
        ),
    ] {
        refused(sql, why).await;
    }
    approve(&app, &archive, &archive.ana, disposal)
        .await
        .assert_redirect();
    for (sql, why) in [
        (decide("cancelled", ana, false), "decided once"),
        (
            "DELETE FROM disposal_items".to_owned(),
            "not changed once it is decided",
        ),
        (
            "UPDATE disposal_items SET keep_source = 'Another law'".to_owned(),
            "not changed once it is decided",
        ),
        (
            format!(
                "INSERT INTO disposal_items (company_id, disposal_id, document_id, folder_id)
                 VALUES ('{a}', '{disposal}', '{new}', '{folder}')"
            ),
            "not changed once it is decided",
        ),
    ] {
        refused(sql, why).await;
    }
    Ok(())
}
