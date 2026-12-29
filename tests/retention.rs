//! W11.1 (D-014, D-236, F11.1): how long Documents are kept, through the
//! app's routes, in a look-alike pair of companies. An admin's rule for a
//! type, from which day it counts and when it is over, the list of what is
//! past it, keeping one longer, and who learns what of all that. Nothing
//! here deletes anything.

mod support;

use app::models::User;
use app::retention::{
    CountFrom, DAY_NEEDED, DAY_PASSED, FROM_NEEDED, REASON_NEEDED, SOURCE_NEEDED, YEARS_WRONG,
};
use app::tenancy;
use app::testing::fixtures;
use laravel::db;
use laravel::str::{self, Ulid};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::civil::Date;
use laravel::time::{Timestamp, ToSpan};
use serde_json::{Value, json};
use support::folders::{Office, in_a, logged, office, refused};
use support::trash::{filed, trash_document};

const LAW: &str = "Our adviser’s letter of March 3";
const WHY: &str = "The Cruz audit is not finished";

/// The office, on a day whose years are not a matter of leap days.
async fn on_a_day(app: &Application) -> laravel::Result<Office> {
    app.travel_to("2031-06-15T02:00:00Z".parse::<Timestamp>()?);
    let office = office().await?;
    // So that a Viewer opens what is in it.
    let (a, contracts, vera) = (office.pair.a.company, office.contracts, office.vera.id);
    fixtures::grant_person(a, contracts, vera, "view").await?;
    Ok(office)
}

fn today() -> Date {
    app::details::today().expect("a day")
}

/// So many years ago today, and then so many days.
fn ago(years: i32, days: i32) -> Date {
    let then = today().checked_sub(years.years()).expect("a day");
    then.checked_add(days.days()).expect("a day")
}

async fn send(
    app: &Application,
    office: &Office,
    by: &User,
    uri: &str,
    body: &Value,
) -> TestResponse {
    app.post(uri)
        .acting_as(by)
        .with_session(in_a(office))
        .json(body)
        .await
}

async fn remove(app: &Application, office: &Office, by: &User, uri: &str) -> TestResponse {
    app.delete(uri)
        .acting_as(by)
        .with_session(in_a(office))
        .await
}

/// Have the admin keep Documents of `document_type` for five years.
async fn rule(app: &Application, office: &Office, document_type: Ulid, from: &str) {
    let typed = json!({ "years": "5", "from": from, "source": LAW });
    let uri = format!("/document-types/{document_type}/retention");
    send(app, office, &office.pair.both, &uri, &typed)
        .await
        .assert_redirect_to(format!("/document-types?type={document_type}"));
}

/// A filed Document of `document_type`, its `day` (a column) on `on`.
async fn document(
    office: &Office,
    (folder, title): (Ulid, &str),
    document_type: Ulid,
    (day, on): (&str, Option<Date>),
) -> laravel::Result<Ulid> {
    let id = filed(office.pair.a.company, folder, title, office.jose.id).await?;
    db::query!(
        "UPDATE documents SET document_type_id = {document_type},
                document_date = CASE WHEN {day} = 'document_date' THEN {on}::date END,
                event_date = CASE WHEN {day} = 'event_date' THEN {on}::date END,
                expiry_date = CASE WHEN {day} = 'expiry_date' THEN {on}::date END
         WHERE id = {id}"
    )
    .update()
    .await?;
    Ok(id)
}

/// Link `document` to a new Project with this status and end.
async fn of_project(
    office: &Office,
    document: Ulid,
    name: &str,
    (status, ends_on): (&str, Option<Date>),
) -> laravel::Result<Ulid> {
    let (a, by, id) = (office.pair.a.company, office.jose.id, str::ulid());
    let project = fixtures::project(a, name, None, None, by).await?;
    db::query!("UPDATE projects SET status = {status}, ends_on = {ends_on} WHERE id = {project}")
        .update()
        .await?;
    db::query!(
        "INSERT INTO document_links (company_id, id, document_id, type_id, project_id, created_by)
         SELECT {a}, {id}, {document}, id, {project}, {by} FROM link_types WHERE company_id = {a} AND name = 'About'"
    )
    .insert()
    .await?;
    Ok(project)
}

/// The page, for the company's admin.
async fn page(app: &Application, office: &Office, query: &str) -> Value {
    app.get(format!("/retention{query}"))
        .acting_as(&office.pair.both)
        .with_session(in_a(office))
        .await
        .assert_ok()
        .assert_inertia()
        .component("retention/Index")
        .prop("shown")
        .cloned()
        .expect("what is shown")
}

fn titles(shown: &Value) -> Vec<&str> {
    let lines = shown["lines"].as_array().expect("lines");
    assert_eq!(shown["total"], lines.len());
    lines
        .iter()
        .map(|line| line["title"].as_str().expect("a title"))
        .collect()
}

/// What the page of `document` says of it, for `reader`.
async fn told(app: &Application, office: &Office, reader: &User, document: Ulid) -> Value {
    app.get(format!("/documents/{document}"))
        .acting_as(reader)
        .with_session(in_a(office))
        .await
        .assert_ok()
        .assert_inertia()
        .prop("retention")
        .cloned()
        .expect("retention")
}

#[laravel::test]
async fn an_admin_says_how_long_a_type_is_kept(app: Application) -> laravel::Result<()> {
    let office = on_a_day(&app).await?;
    let (a, b) = (office.pair.a.company, office.pair.b.company);
    let maria = &office.pair.both;
    let lease = fixtures::preset_type(a, "contract").await?;
    let uri = format!("/document-types/{lease}/retention");
    let shown = async || {
        let page = app
            .get("/document-types")
            .acting_as(maria)
            .with_session(in_a(&office))
            .await;
        page.assert_ok().assert_inertia().prop("retention").cloned()
    };

    assert_eq!(shown().await, Some(json!({})), "none is ours");
    let typed = json!({ "years": " 10 ", "from": "expiry_date", "source": format!("  {LAW} ") });
    send(&app, &office, maria, &uri, &typed)
        .await
        .assert_redirect_to(format!("/document-types?type={lease}"));
    let ten = json!({ "years": 10, "from": "expiry_date", "source": LAW });
    assert_eq!(shown().await, Some(json!({ lease.to_string(): ten })));
    // The same again is not a change.
    send(&app, &office, maria, &uri, &typed).await;
    let one = json!({ "years": "1", "from": "project_closed", "source": LAW });
    send(&app, &office, maria, &uri, &one).await;
    remove(&app, &office, maria, &uri)
        .await
        .assert_redirect_to(format!("/document-types?type={lease}"));
    remove(&app, &office, maria, &uri).await;
    assert_eq!(shown().await, Some(json!({})));
    let one = json!({ "years": 1, "from": "project_closed", "source": LAW });
    assert_eq!(
        logged(a, "document_type.retention_changed").await?,
        [
            (lease, maria.id, json!({ "old": null, "new": ten })),
            (lease, maria.id, json!({ "old": ten, "new": one })),
            (lease, maria.id, json!({ "old": one, "new": null })),
        ]
    );

    let wrong = |years: &str, from: Value, source: &str| {
        let typed = json!({ "years": years, "from": from, "source": source });
        let (app, office, uri) = (&app, &office, &uri);
        async move { send(app, office, maria, uri, &typed).await }
    };
    for years in ["", "0", "101", "ten", "2.5", "-1"] {
        wrong(years, json!("event_date"), LAW)
            .await
            .assert_invalid_messages(&[("years", YEARS_WRONG)]);
    }
    wrong("5", Value::Null, "  ")
        .await
        .assert_invalid_messages(&[("from", FROM_NEEDED), ("source", SOURCE_NEEDED)]);
    wrong("5", json!("yesterday"), LAW)
        .await
        .assert_invalid(&["from"]);
    wrong("5", json!("event_date"), &"x".repeat(501))
        .await
        .assert_invalid_messages(&[("source", "Use 500 characters or fewer.")]);
    for years in ["1", "100"] {
        wrong(years, json!("event_date"), LAW)
            .await
            .assert_valid(&[]);
    }

    // Nobody else's, and by nobody else.
    let theirs = fixtures::preset_type(b, "contract").await?;
    let there = format!("/document-types/{theirs}/retention");
    send(&app, &office, maria, &there, &typed)
        .await
        .assert_not_found();
    remove(&app, &office, maria, &there)
        .await
        .assert_not_found();
    send(&app, &office, &office.jose, &uri, &typed)
        .await
        .assert_forbidden();
    remove(&app, &office, &office.jose, &uri)
        .await
        .assert_forbidden();
    assert_eq!(refused("ability:admin").await?.len(), 2);

    // As the app's role, for whatever the app would let through.
    for (set, constraint) in [
        ("keep_source = NULL", "document_types_retention_is_whole"),
        ("keep_years = NULL", "document_types_retention_is_whole"),
        ("keep_years = 101", "document_types_keep_years_make_sense"),
        (
            "keep_from = 'review_date'",
            "document_types_keep_from_is_known",
        ),
        ("keep_source = ' '", "document_types_keep_source_is_tidy"),
    ] {
        let sql = format!("UPDATE document_types SET {set} WHERE id = '{lease}'");
        let error = tenancy::within(a, async |tx| {
            tx.query(db::AssertSqlSafe(sql)).unprepared().await?;
            Ok(())
        })
        .await
        .expect_err(set);
        assert!(format!("{error:#}").contains(constraint), "{error:#}");
    }
    Ok(())
}

/// Over from the day after so many years, whichever day it counts from.
#[laravel::test]
async fn a_document_is_past_its_retention_from_the_day_after(
    app: Application,
) -> laravel::Result<()> {
    let office = on_a_day(&app).await?;
    let a = office.pair.a.company;
    for (day, name) in [
        ("document_date", "Letter"),
        ("event_date", "Minutes"),
        ("expiry_date", "Permit"),
    ] {
        let kind = fixtures::custom_type(a, name, "Number").await?.0;
        rule(&app, &office, kind, day).await;
        let last = ago(5, 0);
        let over = ago(5, -1);
        let there = (office.contracts, format!("{name} over"));
        let past = document(&office, (there.0, &there.1), kind, (day, Some(over))).await?;
        let today_is_last = format!("{name} on its last day");
        let still = document(
            &office,
            (office.contracts, &today_is_last),
            kind,
            (day, Some(last)),
        )
        .await?;
        // The two other days say nothing.
        let other = if day == "event_date" {
            "document_date"
        } else {
            "event_date"
        };
        let without = format!("{name} without");
        let lacks = document(
            &office,
            (office.contracts, &without),
            kind,
            (other, Some(ago(50, 0))),
        )
        .await?;

        let shown = page(&app, &office, "").await;
        assert_eq!(titles(&shown), [there.1.as_str()]);
        assert_eq!(
            shown["lines"][0],
            json!({
                "id": past, "title": there.1, "type_name": name, "folder": "Contracts",
                "rule": { "years": 5, "from": day, "source": LAW },
                "counted_from": over, "until": over.checked_add(5.years())?,
                "longer": null, "holds": [],
            })
        );
        assert_eq!(
            titles(&page(&app, &office, "?which=no_day").await),
            [without.as_str()]
        );
        // Whoever can open it reads the same on its page.
        for reader in [&office.vera, &office.jose, &office.pair.both] {
            let said = |counted_from: Option<Date>, until: Option<Date>, over: bool| {
                json!({
                    "rule": { "years": 5, "from": day, "source": LAW, "counted_from": counted_from,
                              "still_open": false },
                    "longer": null, "until": until, "over": over,
                })
            };
            assert_eq!(
                told(&app, &office, reader, past).await,
                said(Some(over), Some(over.checked_add(5.years())?), true)
            );
            assert_eq!(
                told(&app, &office, reader, still).await,
                said(Some(last), Some(last.checked_add(5.years())?), false)
            );
            assert_eq!(
                told(&app, &office, reader, lacks).await,
                said(None, None, false)
            );
        }
        // Out of the way of the next kind.
        for one in [past, still, lacks] {
            trash_document(a, one, office.jose.id).await?;
        }
        assert!(
            titles(&page(&app, &office, "").await).is_empty(),
            "in Trash"
        );
        assert!(titles(&page(&app, &office, "?which=no_day").await).is_empty());
    }
    // Of a leap day, the last day is the one before March.
    let kind = fixtures::custom_type(a, "Leap", "Number").await?.0;
    rule(&app, &office, kind, "event_date").await;
    let leap = Some("2024-02-29".parse::<Date>()?);
    let leap = document(
        &office,
        (office.contracts, "Leap"),
        kind,
        ("event_date", leap),
    )
    .await?;
    let said = told(&app, &office, &office.vera, leap).await;
    assert_eq!(said["until"], "2029-02-28");
    // One whose type has no rule is kept for as long as nobody deletes it.
    let old = filed(a, office.contracts, "Old", office.jose.id).await?;
    assert_eq!(
        told(&app, &office, &office.vera, old).await,
        json!({ "rule": null, "longer": null, "until": null, "over": false })
    );
    Ok(())
}

/// Every Project it is linked to must be closed, and the last one counts.
#[laravel::test]
async fn a_project_counts_from_the_day_the_last_one_closed(
    app: Application,
) -> laravel::Result<()> {
    let office = on_a_day(&app).await?;
    let a = office.pair.a.company;
    let kind = fixtures::custom_type(a, "Case file", "Number").await?.0;
    rule(&app, &office, kind, "project_closed").await;
    let new = async |title: &str| {
        let day = ("document_date", Some(ago(50, 0)));
        document(&office, (office.contracts, title), kind, day).await
    };
    let closed = |on: Date| ("closed", Some(on));

    let one = new("One").await?;
    of_project(&office, one, "Closed", closed(ago(9, 0))).await?;
    of_project(&office, one, "Closed later", closed(ago(6, 0))).await?;
    let recent = new("Recent").await?;
    of_project(&office, recent, "Long ago", closed(ago(20, 0))).await?;
    of_project(&office, recent, "Last year", closed(ago(1, 0))).await?;
    let open = new("Open").await?;
    of_project(&office, open, "Over", closed(ago(20, 0))).await?;
    of_project(&office, open, "Going on", ("on_hold", Some(ago(10, 0)))).await?;
    let no_end = new("No end").await?;
    of_project(&office, no_end, "Ended", closed(ago(20, 0))).await?;
    of_project(&office, no_end, "Nobody knows", ("closed", None)).await?;
    let alone = new("Alone").await?;

    let shown = page(&app, &office, "").await;
    assert_eq!(titles(&shown), ["One"]);
    assert_eq!(shown["lines"][0]["counted_from"], json!(ago(6, 0)));
    // One whose Project goes on lacks nothing, so nobody is asked for a day.
    assert_eq!(
        titles(&page(&app, &office, "?which=no_day").await),
        ["No end", "Alone"]
    );
    for (document, still_open) in [
        (open, true),
        (no_end, false),
        (alone, false),
        (recent, false),
    ] {
        let said = told(&app, &office, &office.vera, document).await;
        assert_eq!(said["rule"]["still_open"], still_open);
        assert_eq!(said["over"], false);
    }

    // A deleted one is not asked, and a merged one is the one it became.
    let gone = db::query!(
        "UPDATE projects SET deleted_at = now(), deleted_by = {office.jose.id}
         WHERE company_id = {a} AND name IN ('Going on', 'Nobody knows')"
    )
    .update()
    .await?;
    assert_eq!(gone, 2);
    assert_eq!(
        titles(&page(&app, &office, "").await),
        ["Open", "No end", "One"]
    );
    let kept: Option<Ulid> =
        db::query!("SELECT id FROM projects WHERE company_id = {a} AND name = 'Last year'")
            .scalar()
            .await?;
    db::query!(
        "UPDATE projects SET deleted_at = now(), deleted_by = {office.jose.id}, merged_into = {kept}
         WHERE company_id = {a} AND name = 'Closed later'"
    )
    .update()
    .await?;
    assert_eq!(titles(&page(&app, &office, "").await), ["Open", "No end"]);
    Ok(())
}

/// The list is of the Folders the admin manages, and says nothing of others.
#[laravel::test]
async fn the_list_is_of_what_the_admin_manages(app: Application) -> laravel::Result<()> {
    let office = on_a_day(&app).await?;
    let (a, maria) = (office.pair.a.company, &office.pair.both);
    let kind = fixtures::custom_type(a, "Letter", "Number").await?.0;
    rule(&app, &office, kind, "document_date").await;
    let old = |days: i32| ("document_date", Some(ago(9, days)));
    let empty = page(&app, &office, "").await;
    let closed = document(&office, (office.personnel, "Closed"), kind, old(0)).await?;
    document(
        &office,
        (office.personnel, "Closed too"),
        kind,
        ("document_date", None),
    )
    .await?;
    assert_eq!(
        page(&app, &office, "").await,
        empty,
        "not even that it is there"
    );
    assert_eq!(titles(&page(&app, &office, "?which=no_day").await), [""; 0]);
    assert_eq!(empty["rules"], true);

    // To open it is not to manage it.
    fixtures::grant_person(a, office.personnel, maria.id, "contribute").await?;
    assert_eq!(page(&app, &office, "").await, empty);
    let uri = format!("/documents/{closed}/keep-longer");
    let typed = json!({ "until": ago(-2, 0), "reason": WHY });
    send(&app, &office, maria, &uri, &typed)
        .await
        .assert_forbidden();

    // The one that is over the longest comes first, and each with its holds.
    let second = document(&office, (office.contracts, "B second"), kind, old(5)).await?;
    document(&office, (office.payroll, "A third"), kind, old(9)).await?;
    document(&office, (office.general, "C first"), kind, old(1)).await?;
    let hold = fixtures::hold(a, "Cruz case", "document", second, maria.id).await?;
    let shown = page(&app, &office, "").await;
    assert_eq!(titles(&shown), ["C first", "B second", "A third"]);
    let lines = &shown["lines"];
    assert_eq!(
        lines[1]["holds"],
        json!([{ "id": hold, "name": "Cruz case" }])
    );
    assert_eq!(lines[2]["holds"], json!([]));
    assert_eq!(lines[2]["folder"], "Contracts › Payroll");
    // One past the last page is the first.
    assert_eq!(page(&app, &office, "?page=7").await, shown);

    for person in [&office.jose, &office.vera] {
        app.get("/retention")
            .acting_as(person)
            .with_session(in_a(&office))
            .await
            .assert_forbidden();
    }
    // In company B there is no rule, and nothing of A.
    let there = app
        .get("/retention")
        .acting_as(maria)
        .with_session(json!({ "company_id": office.pair.b.company.to_string() }))
        .await;
    there
        .assert_inertia()
        .equals("shown.rules", false)
        .equals("shown.lines", json!([]))
        .equals("shown.total", 0);
    Ok(())
}

#[laravel::test]
async fn a_page_holds_fifty(app: Application) -> laravel::Result<()> {
    let office = on_a_day(&app).await?;
    let kind = fixtures::custom_type(office.pair.a.company, "Letter", "Number")
        .await?
        .0;
    rule(&app, &office, kind, "document_date").await;
    for number in 0..351 {
        let title = format!("Letter {number:03}");
        let day = ("document_date", Some(ago(9, number)));
        document(&office, (office.contracts, &title), kind, day).await?;
    }
    let first = page(&app, &office, "").await;
    assert_eq!(first["lines"].as_array().map(Vec::len), Some(50));
    assert_eq!((&first["total"], &first["page"]), (&json!(351), &json!(1)));
    let second = page(&app, &office, "?page=2").await;
    assert_eq!(second["lines"][0]["title"], "Letter 050");
    assert_eq!(
        (&second["total"], &second["page"]),
        (&json!(351), &json!(2))
    );
    let last = page(&app, &office, "?page=8").await;
    assert_eq!(last["lines"].as_array().map(Vec::len), Some(1));
    assert_eq!(last["lines"][0]["title"], "Letter 350");
    assert_eq!(last["page"], 8);
    Ok(())
}

#[test]
fn each_day_is_read_back_and_said() {
    for from in CountFrom::ALL {
        assert_eq!(CountFrom::from_name(from.name()), Some(from));
    }
    assert_eq!(CountFrom::from_name("today"), None);
    assert_eq!(
        CountFrom::ALL.map(|from| from.said("Matter")),
        [
            "the document date",
            "the event date",
            "the expiry date",
            "the day its Matter closed"
        ]
    );
}

#[laravel::test]
async fn an_admin_keeps_one_longer(app: Application) -> laravel::Result<()> {
    let office = on_a_day(&app).await?;
    let (a, maria) = (office.pair.a.company, &office.pair.both);
    let kind = fixtures::custom_type(a, "Letter", "Number").await?.0;
    rule(&app, &office, kind, "document_date").await;
    let day = |on: Date| ("document_date", Some(on));
    let a_year_ago = ago(1, 0);
    let letter = document(&office, (office.contracts, "Letter"), kind, day(ago(9, 0))).await?;
    let recent = document(&office, (office.contracts, "Recent"), kind, day(a_year_ago)).await?;
    let uri = format!("/documents/{letter}/keep-longer");
    let keep = |uri: String, until: Value, reason: &str| {
        let typed = json!({ "until": until, "reason": reason });
        let (app, office) = (&app, &office);
        async move { send(app, office, maria, &uri, &typed).await }
    };
    let (soon, later) = (ago(0, 1), ago(-2, 0));

    keep(uri.clone(), json!(later), &format!(" {WHY} "))
        .await
        .assert_redirect();
    assert_eq!(titles(&page(&app, &office, "").await), [""; 0]);
    let said = told(&app, &office, &office.vera, letter).await;
    assert_eq!(
        said["longer"],
        json!({ "until": later, "reason": WHY, "by": maria.name })
    );
    assert_eq!(
        (&said["until"], &said["over"]),
        (&json!(later), &json!(false))
    );
    // It can be changed, a shorter time too, and taken back.
    keep(uri.clone(), json!(soon), "Until tomorrow")
        .await
        .assert_valid(&[]);
    let said = told(&app, &office, maria, letter).await;
    assert_eq!(said["longer"]["until"], json!(soon));
    app.travel(3.days());
    let shown = page(&app, &office, "").await;
    assert_eq!(titles(&shown), ["Letter"], "that day has passed as well");
    assert_eq!(shown["lines"][0]["longer"], "Until tomorrow");
    assert_eq!(shown["lines"][0]["until"], json!(soon));
    remove(&app, &office, maria, &uri).await.assert_redirect();
    assert_eq!(
        told(&app, &office, maria, letter).await["longer"],
        Value::Null
    );
    remove(&app, &office, maria, &uri).await.assert_not_found();
    assert_eq!(
        logged(a, "document.kept_longer").await?,
        [
            (
                letter,
                maria.id,
                json!({ "old": null, "new": later, "reason": WHY })
            ),
            (
                letter,
                maria.id,
                json!({ "old": later, "new": soon, "reason": "Until tomorrow" })
            ),
        ]
    );
    assert_eq!(
        logged(a, "document.kept_as_usual").await?,
        [(letter, maria.id, json!({ "old": soon }))]
    );

    // What does not fit.
    keep(uri.clone(), Value::Null, " ")
        .await
        .assert_invalid_messages(&[("until", DAY_NEEDED), ("reason", REASON_NEEDED)]);
    keep(uri.clone(), json!(today()), WHY)
        .await
        .assert_invalid_messages(&[("until", DAY_PASSED)]);
    keep(uri.clone(), json!("2100-02-30"), WHY)
        .await
        .assert_invalid_messages(&[("until", "Enter the day as YYYY-MM-DD, from 1900 to 2100.")]);
    let of_type = a_year_ago.checked_add(5.years())?;
    let already = of_type.strftime("%b %-d, %Y");
    let there = format!("/documents/{recent}/keep-longer");
    let message = format!("Its type keeps it until {already} already. Choose a later day.");
    keep(there.clone(), json!(of_type), WHY)
        .await
        .assert_invalid_messages(&[("until", message.as_str())]);
    keep(there, json!(of_type.checked_add(1.day())?), WHY)
        .await
        .assert_valid(&[]);

    // Not by someone who manages the Folder and is no admin, and not in
    // another company or in Trash.
    let mine = document(&office, (office.payroll, "Mine"), kind, day(ago(9, 0))).await?;
    let typed = json!({ "until": later, "reason": WHY });
    let own = format!("/documents/{mine}/keep-longer");
    send(&app, &office, &office.jose, &own, &typed)
        .await
        .assert_forbidden();
    remove(&app, &office, &office.jose, &own)
        .await
        .assert_forbidden();
    let b = &office.pair.b;
    let theirs = filed(b.company, b.folders[1], "Letter", maria.id).await?;
    let secret = document(&office, (office.personnel, "Secret"), kind, day(ago(9, 0))).await?;
    trash_document(a, mine, maria.id).await?;
    for closed in [theirs, secret, mine] {
        let there = format!("/documents/{closed}/keep-longer");
        keep(there.clone(), json!(later), WHY)
            .await
            .assert_not_found();
        remove(&app, &office, maria, &there)
            .await
            .assert_not_found();
    }
    Ok(())
}

/// One whose type has no rule can be kept until a day too, and goes with the
/// Document when that is deleted for good.
#[laravel::test]
async fn trash_says_what_goes_before_its_time(app: Application) -> laravel::Result<()> {
    let office = on_a_day(&app).await?;
    let (a, maria) = (office.pair.a.company, &office.pair.both);
    let kind = fixtures::custom_type(a, "Letter", "Number").await?.0;
    rule(&app, &office, kind, "document_date").await;
    let day = |on: Option<Date>| ("document_date", on);
    let there = office.payroll;
    let over = document(&office, (there, "Over"), kind, day(Some(ago(9, 0)))).await?;
    let last = document(&office, (there, "Last day"), kind, day(Some(ago(5, 0)))).await?;
    let lacks = document(&office, (there, "Lacks"), kind, day(None)).await?;
    let free = filed(a, there, "Free", office.jose.id).await?;
    let until = ago(-2, 0);
    let longer = filed(a, there, "Longer", office.jose.id).await?;
    let typed = json!({ "until": until, "reason": WHY });
    let uri = format!("/documents/{longer}/keep-longer");
    send(&app, &office, maria, &uri, &typed)
        .await
        .assert_valid(&[]);
    assert_eq!(
        told(&app, &office, maria, longer).await,
        json!({ "rule": null, "longer": { "until": until, "reason": WHY, "by": maria.name },
                "until": until, "over": false })
    );
    for one in [over, last, lacks, free, longer] {
        trash_document(a, one, office.jose.id).await?;
    }
    let told = async |reader: &User| {
        let page = app
            .get("/trash")
            .acting_as(reader)
            .with_session(in_a(&office))
            .await;
        let items = page.assert_ok().assert_inertia().prop("items").cloned();
        let items = items.expect("items");
        let mut told: Vec<(String, Value)> = items
            .as_array()
            .expect("items")
            .iter()
            .map(|item| {
                let title = item["title"].as_str().expect("a title");
                (title.to_owned(), item["retention"].clone())
            })
            .collect();
        told.sort_by(|a, b| a.0.cmp(&b.0));
        told
    };
    let of = |lacks: Value, last: Value, longer: Value| {
        [
            ("Free".to_owned(), Value::Null),
            ("Lacks".to_owned(), lacks),
            ("Last day".to_owned(), last),
            ("Longer".to_owned(), longer),
            ("Over".to_owned(), Value::Null),
        ]
    };
    assert_eq!(
        told(maria).await,
        of(
            json!({ "until": null }),
            json!({ "until": today() }),
            json!({ "until": until })
        )
    );
    // Whoever cannot delete is not told, as of a hold.
    assert_eq!(
        told(&office.jose).await,
        of(Value::Null, Value::Null, Value::Null)
    );

    // It is not refused, and what was kept longer leaves nothing behind.
    let session = json!({
        "company_id": a.to_string(),
        "reentry.confirmed_at": laravel::now().timestamp().as_second(),
    });
    app.delete(format!("/trash/documents/{longer}"))
        .acting_as(maria)
        .with_session(session)
        .json(json!({ "category": "clean_up", "reason": "A wrong upload" }))
        .await
        .assert_redirect_to("/trash");
    let left: Option<i64> = db::query!("SELECT count(*) FROM kept_longer")
        .scalar()
        .await?;
    assert_eq!(left, Some(0));
    Ok(())
}

/// Why one is kept longer can name someone, so a report about a person has
/// it (W11.4), as far as the admin who asks can open the Document.
#[laravel::test]
async fn a_report_about_a_person_has_the_reasons(app: Application) -> laravel::Result<()> {
    let office = on_a_day(&app).await?;
    let (a, maria) = (office.pair.a.company, &office.pair.both);
    let mut ids = Vec::new();
    for (folder, title, reason) in [
        (office.contracts, "Letter", WHY),
        (office.contracts, "Other", "An audit"),
        (office.personnel, "Closed", WHY),
    ] {
        let id = filed(a, folder, title, office.jose.id).await?;
        db::query!(
            "INSERT INTO kept_longer (company_id, document_id, keep_until, reason, kept_by)
             VALUES ({a}, {id}, '2090-01-01', {reason}, {maria.id})"
        )
        .insert()
        .await?;
        ids.push(id);
    }
    let names = json!({ "names": "Cruz" });
    send(&app, &office, maria, "/personal-data", &names)
        .await
        .assert_ok()
        .assert_inertia()
        .equals(
            "found.kept_longer",
            json!([{ "document": ids[0], "title": "Letter", "reason": WHY }]),
        );
    let session = json!({
        "company_id": a.to_string(),
        "reentry.confirmed_at": laravel::now().timestamp().as_second(),
    });
    let file = app
        .post("/personal-data/download")
        .acting_as(maria)
        .with_session(session)
        .json(names)
        .await;
    file.assert_ok()
        .assert_see(&format!("\"Kept longer\",\"Letter\",\"\",\"{WHY}\""));
    Ok(())
}
