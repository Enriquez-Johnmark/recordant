//! Facts (W14.12, W14.19, D-130, D-222): what a Document says of a Contact or
//! a Project, on which days, and on which page. The database keeps a Fact as
//! it was recorded; only whoever can open a source of one learns of it; and
//! its words go when its last source does.

mod support;

use std::collections::BTreeSet;

use app::abilities::Abilities;
use app::facts::{self, NOT_OFFICIAL, NOT_YOURS, ONE_AT_A_TIME, SAID_ALREADY};
use app::jobs::ClearExports;
use app::models::User;
use app::testing::{fixtures, reentered};
use app::trash::{self, Category};
use app::{abilities, chain, ledger, personal_data, tenancy};
use laravel::db;
use laravel::queue;
use laravel::str::{self, Ulid};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::folders::{Office, in_a, logged, office, refused};
use support::trash::{lease, trash_document};

async fn get(app: &Application, office: &Office, user: &User, uri: &str) -> TestResponse {
    app.get(uri)
        .acting_as(user)
        .with_session(in_a(office))
        .await
}

async fn send(
    app: &Application,
    office: &Office,
    user: &User,
    uri: &str,
    body: &Value,
) -> TestResponse {
    app.post(uri)
        .acting_as(user)
        .with_session(in_a(office))
        .json(body)
        .await
}

fn prop(page: &TestResponse, name: &str) -> Value {
    page.assert_ok();
    page.assert_inertia()
        .prop(name)
        .cloned()
        .unwrap_or(Value::Null)
}

/// "Monthly rent" of `record`, from the first of these days to the last.
fn rent(record: Ulid, amount: &str, from: &str, until: &str) -> Value {
    json!({
        "to": "contact", "id": record, "name": "Monthly rent", "kind": "amount", "value": amount,
        "from": from, "until": until, "page": "1",
    })
}

fn and(mut body: Value, name: &str, value: impl Into<Value>) -> Value {
    body[name] = value.into();
    body
}

/// A Fact as one line: its words, and where it stands.
fn line(fact: &Value) -> String {
    let mut line = format!(
        "{} {}",
        fact["name"].as_str().unwrap_or_default(),
        fact["value"].as_str().unwrap_or_default()
    );
    for (word, name) in [
        ("", "currency"),
        ("", "unit"),
        ("from ", "from"),
        ("until ", "until"),
        ("held no more: ", "closed_as"),
    ] {
        if let Some(said) = fact[name].as_str() {
            line = format!("{line} {word}{said}");
        }
    }
    line
}

fn lines(facts: &Value) -> Vec<String> {
    facts.as_array().expect("a list").iter().map(line).collect()
}

/// What the page of `document` says it says.
async fn on_page(app: &Application, office: &Office, user: &User, document: Ulid) -> Vec<String> {
    let page = get(app, office, user, &format!("/documents/{document}")).await;
    lines(&prop(&page, "facts")["facts"])
}

/// The Facts of a Contact at `address`: those of the day, then the others.
async fn of(
    app: &Application,
    office: &Office,
    user: &User,
    address: &str,
) -> (Vec<String>, Vec<String>) {
    let page = get(app, office, user, address).await;
    let named = prop(&page, "facts");
    let all = |which: &str| {
        named
            .as_array()
            .expect("a list")
            .iter()
            .flat_map(|one| lines(&one[which]))
            .collect()
    };
    (all("then"), all("others"))
}

/// The key of the Fact held with this value.
async fn key(company: Ulid, value: &str) -> laravel::Result<Ulid> {
    let id: Option<Ulid> = db::query!(
        "SELECT id FROM facts WHERE company_id = {company} AND held_until IS NULL
           AND coalesce(text_value, amount_value::text, number_value::text, date_value::text) = {value}"
    )
    .scalar()
    .await?;
    Ok(id.expect("the Fact"))
}

/// A Document of one page in `folder`, with an Official Version.
async fn official(
    company: Ulid,
    folder: Ulid,
    title: &str,
    by: i64,
) -> laravel::Result<(Ulid, Ulid)> {
    let document = fixtures::document(company, title, by).await?;
    fixtures::file(company, document, folder).await?;
    let version = fixtures::version(company, document, by).await?;
    fixtures::state(company, version, "official").await?;
    Ok((document, version))
}

/// Run one statement as the app's role in `company`, and what is only looked
/// at when a transaction ends.
async fn as_app(company: Ulid, sql: &str) -> laravel::Result<()> {
    let sql: &'static str =
        format!("{sql}; SET CONSTRAINTS ALL IMMEDIATE; SET CONSTRAINTS ALL DEFERRED").leak();
    tenancy::within(company, async |tx| {
        tx.query(sql).unprepared().await.map(|_| ())
    })
    .await
}

#[laravel::test]
async fn what_a_lease_says_is_answered_for_any_day(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, jose) = (office.pair.a.company, &office.jose);
    let (lease, ..) = lease(&office);
    let (amendment, _) = official(a, office.contracts, "Amendment 1", jose.id).await?;
    let ang = fixtures::contact(a, "Ang Realty", None, jose.id).await?;
    let to = |document: Ulid| format!("/documents/{document}/facts");

    let first = rent(ang, "50,000", "2024-06-01", "");
    send(&app, &office, jose, &to(lease), &first)
        .await
        .assert_redirect_to(format!("/documents/{lease}"));
    // The amendment says another value for some of the same days, so what
    // became of the first is asked.
    let second = rent(ang, "55000.00", "2026-01-01", "");
    send(&app, &office, jose, &to(amendment), &second)
        .await
        .assert_invalid_messages(&[(
            "earlier",
            "It says already: PHP 50,000.00 from Jun 1, 2024. Say what is right.",
        )]);
    assert_eq!(
        on_page(&app, &office, jose, amendment).await,
        Vec::<String>::new()
    );
    send(
        &app,
        &office,
        jose,
        &to(amendment),
        &and(second, "earlier", "changed"),
    )
    .await
    .assert_redirect_to(format!("/documents/{amendment}"));

    let page = format!("/contacts/{ang}/facts");
    let (old, new) = (
        "Monthly rent 50000.00 PHP from 2024-06-01 until 2025-12-31",
        "Monthly rent 55000.00 PHP from 2026-01-01",
    );
    for (on, then, other) in [
        // The example in FEATURES.md.
        ("2025-06-01", vec![old], vec![new]),
        ("2025-12-31", vec![old], vec![new]),
        ("2026-01-01", vec![new], vec![old]),
        ("2024-05-31", vec![], vec![old, new]),
        // Today, as when nothing is asked.
        ("", vec![new], vec![old]),
        ("someday", vec![new], vec![old]),
    ] {
        assert_eq!(
            of(&app, &office, jose, &format!("{page}?on={on}")).await,
            (
                then.into_iter().map(str::to_owned).collect(),
                other.into_iter().map(str::to_owned).collect()
            ),
            "{on}"
        );
    }
    // Each with the page that says it: the ended one still with the lease.
    let shown = prop(&get(&app, &office, jose, &page).await, "facts");
    assert_eq!(shown[0]["then"][0]["sources"][0]["title"], "Amendment 1");
    assert_eq!(shown[0]["then"][0]["sources"][0]["page"], 1);
    assert_eq!(
        shown[0]["others"][0]["sources"][0]["document"],
        json!(lease)
    );
    // No Version's key (D-158).
    assert!(shown[0]["then"][0]["sources"][0].get("version").is_none());

    let recorded = logged(a, "version.fact_recorded").await?;
    assert_eq!(recorded.len(), 2);
    assert_eq!(recorded[0].1, jose.id);
    assert_eq!(
        recorded[0].2["value"],
        json!({ "amount": "50000.00", "currency": "PHP" })
    );
    let ended = logged(a, "version.fact_ended").await?;
    assert_eq!(ended.len(), 1);
    assert_eq!(ended[0].2["until"], "2025-12-31");
    // In the lease's own history, in words.
    let history = prop(
        &get(&app, &office, jose, &format!("/documents/{lease}")).await,
        "activity",
    );
    let told: Vec<&str> = history["entries"]
        .as_array()
        .expect("entries")
        .iter()
        .filter_map(|entry| entry["did"].as_str())
        .filter(|did| did.contains("Fact"))
        .collect();
    assert_eq!(
        told,
        [
            "ended the Fact “Monthly rent” of Ang Realty, PHP 50,000.00 from Jun 1, 2024 until Dec 31, 2025, on page 1 of v1",
            "recorded the Fact “Monthly rent” of Ang Realty, PHP 50,000.00 from Jun 1, 2024, on page 1 of v1",
        ]
    );
    assert!(chain::check(a, &BTreeSet::new()).await?.broken.is_none());
    Ok(())
}

#[laravel::test]
async fn each_kind_of_value_is_kept_as_what_it_is(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, jose) = (office.pair.a.company, &office.jose);
    let (lease, version, _) = lease(&office);
    let lot = fixtures::project(a, "Lot 12", Some("L-12"), None, jose.id).await?;
    let ang = fixtures::contact(a, "Ang Realty", None, jose.id).await?;
    db::query!(
        "INSERT INTO version_texts (company_id, version_id, state, pages, pages_done) VALUES ({a}, {version}, 'read', 3, 3)"
    )
    .insert()
    .await?;
    let to = format!("/documents/{lease}/facts");
    let body = |name: &str, kind: &str, value: &str| json!({ "to": "project", "id": lot, "name": name, "kind": kind, "value": value });
    for good in [
        body("  Lot   area ", "number", "0,120.50"),
        and(body("Floor area", "number", "85"), "unit", " sq m "),
        body("Permit number", "text", " BP-2026-0117 "),
        and(body("Lease ends", "date", "2027-05-31"), "page", "3"),
        and(body("Deposit", "amount", "-1.5"), "currency", "USD"),
    ] {
        send(&app, &office, jose, &to, &good)
            .await
            .assert_redirect();
    }
    assert_eq!(
        on_page(&app, &office, jose, lease).await,
        [
            "Deposit -1.50 USD",
            "Floor area 85 sq m",
            "Lease ends 2027-05-31",
            "Lot area 120.5",
            "Permit number BP-2026-0117",
        ]
    );
    send(
        &app,
        &office,
        jose,
        &to,
        &and(body("Floor area", "number", "90"), "unit", "sq m"),
    )
    .await
    .assert_invalid_messages(&[("earlier", "It says already: 85 sq m.")]);
    let page = get(&app, &office, jose, &format!("/projects/{lot}/facts")).await;
    page.assert_inertia().component("facts/Index");
    assert_eq!(prop(&page, "record")["name"], "Lot 12");
    assert_eq!(prop(&page, "facts")[2]["then"][0]["sources"][0]["page"], 3);

    for (bad, field, message) in [
        (
            body(" ", "text", "x"),
            "name",
            "Enter what it is, such as Monthly rent.",
        ),
        (
            body(&"n".repeat(101), "text", "x"),
            "name",
            "Use 100 characters or fewer.",
        ),
        (
            body("Rent", "text", " "),
            "value",
            "Enter what the Document says.",
        ),
        (
            body("Rent", "text", &"v".repeat(501)),
            "value",
            "Use 500 characters or fewer.",
        ),
        (
            body("Rent", "amount", "a lot"),
            "value",
            "Enter the amount as a number, such as 1,234.50.",
        ),
        (
            and(body("Rent", "amount", "5"), "currency", "XYZ"),
            "currency",
            "Choose the currency from the list.",
        ),
        (
            body("Rent", "number", "1.2345678"),
            "value",
            "Enter a number, such as 1,234.5.",
        ),
        (
            and(body("Rent", "number", "5"), "unit", "u".repeat(31)),
            "unit",
            "Use 30 characters or fewer.",
        ),
        (
            body("Ends", "date", "31/05/2027"),
            "value",
            "Enter the date as YYYY-MM-DD, from 1900 to 2100.",
        ),
        (
            and(body("Rent", "number", "5"), "from", "soon"),
            "from",
            "Enter the first day as YYYY-MM-DD, from 1900 to 2100.",
        ),
        (
            and(
                and(body("Rent", "number", "5"), "from", "2026-01-02"),
                "until",
                "2026-01-01",
            ),
            "until",
            "The last day is before the first.",
        ),
        (
            and(body("Rent", "number", "5"), "page", "4"),
            "page",
            "Enter a page from 1 to 3.",
        ),
        (
            and(body("Rent", "number", "5"), "page", "0"),
            "page",
            "Enter a page from 1 to 3.",
        ),
        (
            and(body("Rent", "number", "5"), "id", "Lot 12"),
            "id",
            "Choose one from the list.",
        ),
        // A Contact's key is not a Project's.
        (
            and(body("Rent", "number", "5"), "id", json!(ang)),
            "id",
            "Choose one from the list.",
        ),
    ] {
        send(&app, &office, jose, &to, &bad)
            .await
            .assert_invalid_messages(&[(field, message)]);
    }
    db::query!("UPDATE projects SET deleted_at = now(), deleted_by = {jose.id} WHERE id = {lot}")
        .update()
        .await?;
    send(&app, &office, jose, &to, &body("Rent", "number", "5"))
        .await
        .assert_invalid(&["id"]);
    // What is said of it stays on the Document, and says so.
    let page = get(&app, &office, jose, &format!("/documents/{lease}")).await;
    assert_eq!(prop(&page, "facts")["facts"][0]["about"]["deleted"], true);
    get(&app, &office, jose, &format!("/projects/{lot}/facts"))
        .await
        .assert_not_found();

    // Where nobody counted the pages, any page will do.
    let (scan, _) = official(a, office.contracts, "Scan", jose.id).await?;
    let body = json!({ "to": "contact", "id": ang, "name": "Owner", "kind": "text", "value": "R. Ang", "page": "412" });
    send(
        &app,
        &office,
        jose,
        &format!("/documents/{scan}/facts"),
        &body,
    )
    .await
    .assert_redirect();
    send(
        &app,
        &office,
        jose,
        &format!("/documents/{scan}/facts"),
        &and(body, "page", "100001"),
    )
    .await
    .assert_invalid_messages(&[("page", "Enter the number of a page.")]);
    Ok(())
}

#[laravel::test]
async fn said_again_it_has_one_more_source(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, jose) = (office.pair.a.company, &office.jose);
    let (lease, ..) = lease(&office);
    let (annex, _) = official(a, office.contracts, "Annex", jose.id).await?;
    let ang = fixtures::contact(a, "Ang Realty", None, jose.id).await?;
    let said = rent(ang, "50000", "2024-06-01", "2025-05-31");
    let again = and(said.clone(), "name", "monthly RENT");
    let to = |document: Ulid| format!("/documents/{document}/facts");
    send(&app, &office, jose, &to(lease), &said)
        .await
        .assert_redirect();
    send(&app, &office, jose, &to(annex), &again)
        .await
        .assert_redirect();
    send(&app, &office, jose, &to(annex), &again)
        .await
        .assert_invalid_messages(&[("name", SAID_ALREADY)]);
    let page = get(
        &app,
        &office,
        jose,
        &format!("/contacts/{ang}/facts?on=2025-01-01"),
    )
    .await;
    let facts = prop(&page, "facts");
    assert_eq!(facts.as_array().map(Vec::len), Some(1));
    let sources: Vec<&Value> = facts[0]["then"][0]["sources"]
        .as_array()
        .expect("sources")
        .iter()
        .map(|source| &source["title"])
        .collect();
    assert_eq!(sources, ["Annex", "Lease contract"]);
    assert_eq!(logged(a, "version.fact_recorded").await?.len(), 1);
    assert_eq!(logged(a, "version.fact_restated").await?.len(), 1);
    // Another value for the very same days is not the same.
    send(
        &app,
        &office,
        jose,
        &to(annex),
        &and(again.clone(), "value", "51000"),
    )
    .await
    .assert_invalid(&["earlier"]);
    // The next year is another Fact, as no day is in both.
    let next = rent(ang, "50000", "2025-06-01", "2026-05-31");
    send(&app, &office, jose, &to(lease), &next)
        .await
        .assert_redirect();
    assert_eq!(on_page(&app, &office, jose, lease).await.len(), 2);
    // One day in both is enough to be asked, and a Fact may be true of one day.
    let last_day = rent(ang, "52000", "2026-05-31", "2026-05-31");
    send(&app, &office, jose, &to(lease), &last_day)
        .await
        .assert_invalid(&["earlier"]);
    let day_after = rent(ang, "52000", "2026-06-01", "2026-06-01");
    send(&app, &office, jose, &to(lease), &day_after)
        .await
        .assert_redirect();
    assert_eq!(on_page(&app, &office, jose, lease).await.len(), 3);
    // A number is the same however it is written.
    let number = |name: &str, value: &str| json!({ "to": "contact", "id": ang, "name": name, "kind": "number", "value": value });
    for (name, first, second) in [("Area", "120.5", "0,120.50"), ("Arrears", "0", "-0.0")] {
        for (document, value) in [(lease, first), (annex, second)] {
            send(&app, &office, jose, &to(document), &number(name, value))
                .await
                .assert_redirect();
        }
    }
    assert_eq!(logged(a, "version.fact_restated").await?.len(), 3);

    // Nothing is said of a Contact that was deleted.
    db::query!("UPDATE contacts SET deleted_at = now(), deleted_by = {jose.id} WHERE id = {ang}")
        .update()
        .await?;
    send(&app, &office, jose, &to(lease), &number("Doors", "4"))
        .await
        .assert_invalid_messages(&[("id", "Choose one from the list.")]);
    Ok(())
}

#[laravel::test]
async fn what_became_of_an_earlier_value_is_said_by_a_person(
    app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let (a, jose) = (office.pair.a.company, &office.jose);
    let (lease, ..) = lease(&office);
    let lot = fixtures::contact(a, "Lot 12 Owners", None, jose.id).await?;
    let to = format!("/documents/{lease}/facts");
    let owner = |name: &str, from: &str| json!({ "to": "contact", "id": lot, "name": "Owner", "kind": "text", "value": name, "from": from });
    let answered = |body: Value, answer: &str| and(body, "earlier", answer);
    let post = async |body: &Value| send(&app, &office, jose, &to, body).await;
    post(&owner("R. Ang", "2020-01-01")).await.assert_redirect();
    // Two owners at once.
    post(&answered(owner("L. Ang", "2021-01-01"), "beside"))
        .await
        .assert_redirect();
    assert_eq!(on_page(&app, &office, jose, lease).await.len(), 2);

    // A third in place of both, from a day.
    post(&answered(owner("Cruz", ""), "changed"))
        .await
        .assert_invalid_messages(&[("from", app::facts::FROM_WHICH_DAY)]);
    post(&answered(owner("Cruz", "2020-06-01"), "changed"))
        .await
        .assert_invalid_messages(&[(
            "earlier",
            "It says L. Ang from Jan 1, 2021, which does not begin before the new value. Correct that instead.",
        )]);
    // Nor from the very day one of them began.
    post(&answered(owner("Cruz", "2021-01-01"), "changed"))
        .await
        .assert_invalid(&["earlier"]);
    // Nothing of a refused change stays.
    assert_eq!(on_page(&app, &office, jose, lease).await.len(), 2);
    post(&answered(owner("Cruz", "2022-01-01"), "wrong"))
        .await
        .assert_invalid_messages(&[("earlier", ONE_AT_A_TIME)]);
    post(&answered(owner("Cruz", "2022-01-01"), "changed"))
        .await
        .assert_redirect();
    assert_eq!(
        on_page(&app, &office, jose, lease).await,
        [
            "Owner R. Ang from 2020-01-01 until 2021-12-31",
            "Owner L. Ang from 2021-01-01 until 2021-12-31",
            "Owner Cruz from 2022-01-01",
        ]
    );
    // The last was wrong from the start.
    post(&answered(owner("Delos Santos", "2022-02-01"), "wrong"))
        .await
        .assert_redirect();
    assert_eq!(
        on_page(&app, &office, jose, lease).await[2],
        "Owner Delos Santos from 2022-02-01"
    );
    let corrected = logged(a, "version.fact_corrected").await?;
    assert_eq!(corrected.len(), 1);
    assert_eq!(corrected[0].2["value"], "Cruz");
    db::query!("SET CONSTRAINTS ALL IMMEDIATE")
        .statement()
        .await?;
    Ok(())
}

#[laravel::test]
async fn one_is_ended_corrected_and_taken_back(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, jose, maria) = (office.pair.a.company, &office.jose, &office.pair.both);
    let (lease, ..) = lease(&office);
    let ang = fixtures::contact(a, "Ang Realty", None, jose.id).await?;
    let to = format!("/documents/{lease}/facts");
    let post = async |uri: &str, body: &Value| send(&app, &office, jose, uri, body).await;
    post(&to, &rent(ang, "50000", "2024-06-01", ""))
        .await
        .assert_redirect();
    let id = key(a, "50000.00").await?;

    // Ended.
    let end = format!("{to}/{id}/end");
    for (until, message) in [
        ("", "Enter the last day it was true."),
        (
            "someday",
            "Enter the last day as YYYY-MM-DD, from 1900 to 2100.",
        ),
        ("2024-05-31", "The last day is before the first."),
    ] {
        post(&end, &json!({ "until": until }))
            .await
            .assert_invalid_messages(&[("until", message)]);
    }
    post(&end, &json!({ "until": "2025-05-31" }))
        .await
        .assert_redirect();
    // The one that was ended is held no more, so it is not there to change.
    post(&end, &json!({ "until": "2025-04-30" }))
        .await
        .assert_not_found();
    let id = key(a, "50000.00").await?;
    for until in ["2025-05-31", "2025-06-30"] {
        post(&format!("{to}/{id}/end"), &json!({ "until": until }))
            .await
            .assert_invalid_messages(&[(
                "until",
                "It ends on May 31, 2025 already. Correct it if that is wrong.",
            )]);
    }

    // It may end on the day it began.
    let shop = fixtures::contact(a, "Santos Hardware", None, jose.id).await?;
    post(&to, &rent(shop, "900", "2024-06-01", ""))
        .await
        .assert_redirect();
    let fee = key(a, "900.00").await?;
    post(
        &format!("{to}/{fee}/end"),
        &json!({ "until": "2024-06-01" }),
    )
    .await
    .assert_redirect();
    let fee = key(a, "900.00").await?;
    app.delete(format!("{to}/{fee}"))
        .acting_as(jose)
        .with_session(in_a(&office))
        .await
        .assert_redirect();

    // Corrected, but not into the days of another.
    post(&to, &rent(ang, "60000", "2025-06-01", ""))
        .await
        .assert_redirect();
    let correct = format!("{to}/{id}");
    post(&correct, &rent(ang, "50000", "2024-06-01", "2025-05-31"))
        .await
        .assert_invalid_messages(&[("value", "This is what it says already.")]);
    post(&correct, &rent(ang, "51000", "2024-06-01", "2025-06-30"))
        .await
        .assert_invalid_messages(&[(
            "value",
            "It says already: PHP 60,000.00 from Jun 1, 2025. Correct or end that first.",
        )]);
    post(&correct, &rent(ang, "51000", "2024-06-15", "2025-05-31"))
        .await
        .assert_redirect();
    // Another took its place, so it is not there to correct again.
    post(&correct, &rent(ang, "52000", "2024-06-15", "2025-05-31"))
        .await
        .assert_not_found();
    let second = key(a, "60000.00").await?;
    app.delete(format!("{to}/{second}"))
        .acting_as(jose)
        .with_session(in_a(&office))
        .await
        .assert_redirect_to(format!("/documents/{lease}"));
    let left = "Monthly rent 51000.00 PHP from 2024-06-15 until 2025-05-31";
    assert_eq!(on_page(&app, &office, jose, lease).await, [left]);

    // What is held no more is for whoever may look back (PD-03).
    let page = format!("/contacts/{ang}/facts?on=2025-01-01");
    assert_eq!(
        of(&app, &office, jose, &page).await,
        (vec![left.to_owned()], vec![])
    );
    assert_eq!(
        of(&app, &office, maria, &page).await,
        (
            vec![left.to_owned()],
            vec![
                "Monthly rent 50000.00 PHP from 2024-06-01 held no more: ended".to_owned(),
                "Monthly rent 50000.00 PHP from 2024-06-01 until 2025-05-31 held no more: corrected".to_owned(),
                "Monthly rent 60000.00 PHP from 2025-06-01 held no more: retracted".to_owned(),
            ]
        )
    );
    assert_eq!(logged(a, "version.fact_retracted").await?.len(), 2);
    db::query!("SET CONSTRAINTS ALL IMMEDIATE")
        .statement()
        .await?;
    Ok(())
}

/// Set when these Facts were recorded and closed, as nothing in the app can.
async fn held(id: Ulid, from: &str, until: Option<&str>) -> laravel::Result<()> {
    db::query!("SET CONSTRAINTS ALL IMMEDIATE")
        .statement()
        .await?;
    for role in ["replica", "origin"] {
        db::query!("SELECT set_config('session_replication_role', {role}, true)")
            .select()
            .await?;
        if role == "replica" {
            db::query!(
                "UPDATE facts SET recorded_at = {from}::timestamptz, held_until = {until}::timestamptz WHERE id = {id}"
            )
            .update()
            .await?;
            db::query!(
                "UPDATE fact_sources SET added_at = {from}::timestamptz WHERE fact_id = {id}"
            )
            .update()
            .await?;
        }
    }
    db::query!("SET CONSTRAINTS ALL DEFERRED")
        .statement()
        .await?;
    Ok(())
}

#[laravel::test]
async fn what_the_records_said_on_a_day_is_for_those_who_look_back(
    app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let (a, jose, maria) = (office.pair.a.company, &office.jose, &office.pair.both);
    let (lease, ..) = lease(&office);
    let ang = fixtures::contact(a, "Ang Realty", None, jose.id).await?;
    let to = format!("/documents/{lease}/facts");
    send(
        &app,
        &office,
        jose,
        &to,
        &rent(ang, "50000", "2024-06-01", ""),
    )
    .await
    .assert_redirect();
    let wrong = key(a, "50000.00").await?;
    send(
        &app,
        &office,
        jose,
        &format!("{to}/{wrong}"),
        &rent(ang, "52000", "2024-06-01", ""),
    )
    .await
    .assert_redirect();
    let right = key(a, "52000.00").await?;
    // Recorded on 1 March and corrected on 10 March, both just after midnight
    // in Manila, when it is still the day before in UTC.
    held(
        wrong,
        "2026-03-01T00:30:00+08:00",
        Some("2026-03-10T00:30:00+08:00"),
    )
    .await?;
    held(right, "2026-03-10T00:30:00+08:00", None).await?;

    let page = format!("/contacts/{ang}/facts");
    let (before, after) = (
        vec!["Monthly rent 50000.00 PHP from 2024-06-01".to_owned()],
        vec!["Monthly rent 52000.00 PHP from 2024-06-01".to_owned()],
    );
    for (known, then) in [
        ("2026-02-28", &vec![]),
        ("2026-03-01", &before),
        ("2026-03-09", &before),
        ("2026-03-10", &after),
    ] {
        let known = format!("{page}?known={known}");
        assert_eq!(
            of(&app, &office, maria, &known).await,
            (then.clone(), vec![]),
            "{known}"
        );
        get(&app, &office, jose, &known).await.assert_forbidden();
    }
    assert_eq!(refused("ability:export").await?.len(), 4);
    // Another Document says it since today: it was no source back then.
    let (annex, _) = official(a, office.contracts, "Annex", jose.id).await?;
    let to = format!("/documents/{annex}/facts");
    send(
        &app,
        &office,
        jose,
        &to,
        &rent(ang, "52000", "2024-06-01", ""),
    )
    .await
    .assert_redirect();
    for (known, sources) in [("", 2), ("?known=2026-03-10", 1)] {
        let shown = get(&app, &office, maria, &format!("{page}{known}")).await;
        let then = &prop(&shown, "facts")[0]["then"][0]["sources"];
        assert_eq!(then.as_array().map(Vec::len), Some(sources), "{known}");
    }
    // Whoever has `export`, admin or not.
    let pia = &office.pia;
    fixtures::role(a, "Auditor", &["use", "export"]).await?;
    db::query!(
        "UPDATE memberships SET role_id = (SELECT id FROM roles WHERE company_id = {a} AND name = 'Auditor')
         WHERE company_id = {a} AND user_id = {pia.id}"
    )
    .update()
    .await?;
    fixtures::grant_person(a, office.contracts, pia.id, "view").await?;
    let known = format!("{page}?known=2026-03-09");
    assert_eq!(of(&app, &office, pia, &known).await, (before, vec![]));
    // Today, or a day to come, is what is held now.
    let known = format!("{page}?known=2999-01-01");
    assert_eq!(
        of(&app, &office, jose, &known).await,
        (after.clone(), vec![])
    );
    // So is a day before every calendar of ours, which no database counts to.
    let known = format!("{page}?known=-009999-01-01&on=-009999-01-01");
    assert_eq!(of(&app, &office, jose, &known).await, (after, vec![]));
    Ok(())
}

#[laravel::test]
async fn a_fact_is_known_to_whoever_can_open_a_source_and_to_nobody_else(
    app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let (a, jose, pia, vera) = (
        office.pair.a.company,
        &office.jose,
        &office.pia,
        &office.vera,
    );
    let maria = &office.pair.both;
    let ang = fixtures::contact(a, "Ang Realty", None, jose.id).await?;
    let (secret, _) = official(a, office.personnel, "Side letter", jose.id).await?;
    let (lease, version, _) = lease(&office);
    let page = format!("/contacts/{ang}/facts");
    let nothing = same(&get(&app, &office, pia, &page).await);

    // In a Confidential folder that Jose alone can open.
    let hidden = rent(ang, "10000", "2024-01-01", "");
    send(
        &app,
        &office,
        jose,
        &format!("/documents/{secret}/facts"),
        &hidden,
    )
    .await
    .assert_redirect();
    // The page is the very same to everyone else, an admin included.
    assert_eq!(same(&get(&app, &office, pia, &page).await), nothing);
    for user in [maria, vera] {
        let shown = get(&app, &office, user, &page).await;
        shown
            .assert_dont_see("10000")
            .assert_dont_see("Side letter")
            .assert_dont_see("Monthly rent");
        assert_eq!(prop(&shown, "facts"), json!([]));
    }

    // Pia records another value for the same days. Nothing says there is one.
    let said = rent(ang, "50000", "2024-06-01", "");
    send(
        &app,
        &office,
        pia,
        &format!("/documents/{lease}/facts"),
        &said,
    )
    .await
    .assert_redirect();
    let open = vec!["Monthly rent 50000.00 PHP from 2024-06-01".to_owned()];
    assert_eq!(of(&app, &office, pia, &page).await.0, open);
    assert_eq!(of(&app, &office, jose, &page).await.0.len(), 2);

    // The same said in both: each reader is told of the pages they can open.
    let same_again = rent(ang, "50000", "2024-06-01", "");
    send(
        &app,
        &office,
        jose,
        &format!("/documents/{secret}/facts"),
        &same_again,
    )
    .await
    .assert_redirect();
    let shown = get(&app, &office, pia, &page).await;
    shown
        .assert_dont_see("Side letter")
        .assert_dont_see(&secret.to_string());
    assert_eq!(
        prop(&shown, "facts")[0]["then"][0]["sources"]
            .as_array()
            .map(Vec::len),
        Some(1)
    );

    // A page of a Version that is no longer Official is for Contribute.
    fixtures::grant_person(a, office.contracts, vera.id, "view").await?;
    assert_eq!(of(&app, &office, vera, &page).await.0, open);
    let shown = get(&app, &office, vera, &format!("/documents/{lease}")).await;
    assert_eq!(prop(&shown, "facts")["source"], Value::Null);
    assert_eq!(prop(&shown, "facts")["facts"][0]["can_change"], false);
    fixtures::state(a, version, "withdrawn").await?;
    assert_eq!(of(&app, &office, vera, &page).await.0, Vec::<String>::new());
    // Said by another Document that stands, it is that one's, and the page
    // of this one says nothing of it to someone with View.
    let (annex, _) = official(a, office.contracts, "Annex", jose.id).await?;
    let to = format!("/documents/{annex}/facts");
    send(&app, &office, jose, &to, &said)
        .await
        .assert_redirect();
    assert_eq!(on_page(&app, &office, vera, annex).await, open);
    assert_eq!(
        on_page(&app, &office, vera, lease).await,
        Vec::<String>::new()
    );
    trash_document(a, annex, maria.id).await?;
    // Nothing of it changed: whoever can look at it again is told that its
    // source stands no more (F14.25).
    let shown = prop(&get(&app, &office, pia, &page).await, "facts");
    assert_eq!(lines(&shown[0]["then"]), open);
    assert_eq!(shown[0]["then"][0]["stands"], false);

    // Nor of one in Trash.
    trash_document(a, lease, maria.id).await?;
    assert_eq!(of(&app, &office, pia, &page).await.0, Vec::<String>::new());
    Ok(())
}

/// A page's data without what differs between two openings of it.
fn same(page: &TestResponse) -> String {
    page.assert_ok();
    let mut props = page.assert_inertia().prop("facts").cloned();
    let more = page.assert_inertia().prop("more").cloned();
    format!("{:?} {more:?}", props.take())
}

/// Make it so that `many` more Facts say what `first` says.
async fn up_to(company: Ulid, first: Ulid, many: i32) -> laravel::Result<()> {
    db::query!(
        "INSERT INTO facts (company_id, id, contact_id, name, kind, text_value, recorded_by, source_version_id, source_page, beside_others)
         SELECT company_id, '01JZ' || lpad(n::text, 22, '0'), contact_id, name, kind, text_value, recorded_by, source_version_id, source_page, true
         FROM facts, generate_series(1, {many}) n
         WHERE id = {first} AND NOT EXISTS (SELECT FROM facts WHERE id = '01JZ' || lpad(n::text, 22, '0'))"
    )
    .insert()
    .await?;
    db::query!(
        "INSERT INTO fact_sources (company_id, fact_id, version_id, page, added_by)
         SELECT company_id, id, source_version_id, source_page, recorded_by FROM facts
         WHERE company_id = {company} AND id LIKE '01JZ%' AND id <> {first}
         ON CONFLICT DO NOTHING"
    )
    .insert()
    .await?;
    Ok(())
}

/// A page shows a thousand of them, and says when there are more.
#[laravel::test]
async fn a_contact_with_very_many_says_so(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, jose) = (office.pair.a.company, &office.jose);
    let (lease, ..) = lease(&office);
    let ang = fixtures::contact(a, "Ang Realty", None, jose.id).await?;
    let first = fixtures::fact(a, lease, ang, "R. Ang", jose.id).await?;
    for (many, more) in [(999, false), (1000, true)] {
        up_to(a, first, many).await?;
        let page = get(&app, &office, jose, &format!("/contacts/{ang}/facts")).await;
        assert_eq!(prop(&page, "more"), more, "{many}");
        let named = prop(&page, "facts");
        assert_eq!(named[0]["then"].as_array().map(Vec::len), Some(1000));
        assert_eq!(on_page(&app, &office, jose, lease).await.len(), 1000);
    }
    Ok(())
}

/// Two people never change what is said of one Contact at once: each takes
/// its turn before looking. That others really wait is shown by
/// `scripts/large/at-once.cjs`: a test is one transaction.
#[laravel::test]
async fn changes_to_what_is_said_of_one_take_turns(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, jose) = (office.pair.a.company, &office.jose);
    let (lease, ..) = lease(&office);
    let turn_taken = async |of: Ulid| -> laravel::Result<Option<bool>> {
        db::query!(
            "SELECT EXISTS (
                 SELECT FROM pg_locks
                 WHERE locktype = 'advisory' AND pid = pg_backend_pid() AND objsubid = 1
                   AND (classid::bigint << 32) + objid::bigint
                       = hashtextextended('the Facts of ' || {of}::text, 0))"
        )
        .scalar()
        .await
    };
    let [ang, shop] = [
        fixtures::contact(a, "Ang Realty", None, jose.id).await?,
        fixtures::contact(a, "Santos Hardware", None, jose.id).await?,
    ];
    let to = format!("/documents/{lease}/facts");
    let owner = fixtures::fact(a, lease, ang, "R. Ang", jose.id).await?;
    for (of, uri, body) in [
        (shop, to.clone(), rent(shop, "50000", "2024-06-01", "")),
        (
            ang,
            format!("{to}/{owner}/end"),
            json!({ "until": "2026-01-31" }),
        ),
    ] {
        assert_eq!(turn_taken(of).await?, Some(false), "{uri}");
        send(&app, &office, jose, &uri, &body)
            .await
            .assert_redirect();
        assert_eq!(turn_taken(of).await?, Some(true), "{uri}");
    }
    Ok(())
}

#[laravel::test]
async fn it_takes_contribute_where_a_source_is(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, jose, pia, vera) = (
        office.pair.a.company,
        &office.jose,
        &office.pia,
        &office.vera,
    );
    let (lease, version, draft) = lease(&office);
    let ang = fixtures::contact(a, "Ang Realty", None, jose.id).await?;
    fixtures::grant_person(a, office.contracts, vera.id, "view").await?;
    let to = format!("/documents/{lease}/facts");
    let said = rent(ang, "50000", "2024-06-01", "");
    send(&app, &office, vera, &to, &said)
        .await
        .assert_forbidden();
    send(&app, &office, pia, &to, &said).await.assert_redirect();
    let id = key(a, "50000.00").await?;
    let one = format!("{to}/{id}");
    for (uri, body) in [
        (one.clone(), said.clone()),
        (format!("{one}/end"), json!({ "until": "2025-01-01" })),
    ] {
        send(&app, &office, vera, &uri, &body)
            .await
            .assert_forbidden();
    }
    app.delete(&one)
        .acting_as(vera)
        .with_session(in_a(&office))
        .await
        .assert_forbidden();
    assert_eq!(refused("folder:contribute").await?.len(), 4);

    // Not through a Document that does not say it.
    let (other, _) = official(a, office.contracts, "Another", jose.id).await?;
    app.delete(format!("/documents/{other}/facts/{id}"))
        .acting_as(pia)
        .with_session(in_a(&office))
        .await
        .assert_not_found();

    // Someone who can read what it says, and not change it, can only say
    // that both are true.
    let (folder, _) = (fixtures::folder(a, None, "Amendments", false).await?, ());
    fixtures::grant_person(a, folder, vera.id, "contribute").await?;
    let (amendment, _) = official(a, folder, "Amendment", vera.id).await?;
    let to = format!("/documents/{amendment}/facts");
    let new = rent(ang, "55000", "2025-06-01", "");
    for answer in ["changed", "wrong"] {
        send(
            &app,
            &office,
            vera,
            &to,
            &and(new.clone(), "earlier", answer),
        )
        .await
        .assert_invalid_messages(&[("earlier", NOT_YOURS)]);
    }
    send(&app, &office, vera, &to, &and(new, "earlier", "beside"))
        .await
        .assert_redirect();
    // Once their own Document says it too, they can change it, and the entry
    // stands with that one, although another comes before it.
    let (renewal, renewed) = official(a, folder, "Renewal", vera.id).await?;
    let to = format!("/documents/{renewal}/facts");
    let both = and(rent(ang, "900", "2010-01-01", ""), "name", "Fee");
    send(
        &app,
        &office,
        pia,
        &format!("/documents/{lease}/facts"),
        &both,
    )
    .await
    .assert_redirect();
    send(&app, &office, vera, &to, &both)
        .await
        .assert_redirect();
    let fee = key(a, "900.00").await?;
    send(
        &app,
        &office,
        vera,
        &format!("{to}/{fee}/end"),
        &json!({ "until": "2011-12-31" }),
    )
    .await
    .assert_redirect();
    assert_eq!(logged(a, "version.fact_ended").await?[0].0, renewed);

    // A Draft is no source.
    fixtures::state(a, version, "withdrawn").await?;
    let again = rent(ang, "1", "2030-01-01", "");
    send(
        &app,
        &office,
        pia,
        &format!("/documents/{lease}/facts"),
        &again,
    )
    .await
    .assert_invalid_messages(&[("page", NOT_OFFICIAL)]);
    send(&app, &office, pia, &one, &again)
        .await
        .assert_invalid_messages(&[("page", NOT_OFFICIAL)]);
    // But what it said can still be ended.
    send(
        &app,
        &office,
        pia,
        &format!("{one}/end"),
        &json!({ "until": "2025-01-01" }),
    )
    .await
    .assert_redirect();
    fixtures::state(a, draft, "official").await?;
    send(
        &app,
        &office,
        pia,
        &format!("/documents/{lease}/facts"),
        &again,
    )
    .await
    .assert_redirect();
    Ok(())
}

/// The database keeps a Fact whatever the code does.
#[laravel::test]
async fn the_database_keeps_a_fact_as_it_was_recorded(_app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, b, jose) = (office.pair.a.company, office.pair.b.company, office.jose.id);
    let (document, version, draft) = lease(&office);
    let ang = fixtures::contact(a, "Ang Realty", None, jose).await?;
    let cruz = fixtures::contact(a, "Cruz", None, jose).await?;
    let theirs = fixtures::contact(b, "Ang Realty", None, jose).await?;
    let fact = |company: Ulid, id: Ulid, contact: Ulid, more: (&str, &str)| {
        format!(
            "INSERT INTO facts (company_id, id, contact_id, name, kind, text_value, recorded_by, source_version_id, source_page{}) \
             VALUES ('{company}', '{id}', '{contact}', 'Owner', 'text', 'R. Ang', {jose}, '{version}', 1{})",
            more.0, more.1
        )
    };
    let source = |id: Ulid, version: Ulid, page: i32| {
        format!(
            "INSERT INTO fact_sources (company_id, fact_id, version_id, page, added_by)
             VALUES ('{a}', '{id}', '{version}', {page}, {jose})"
        )
    };
    let whole = |id: Ulid, contact: Ulid, more: (&str, &str)| {
        format!("{}; {}", fact(a, id, contact, more), source(id, version, 1))
    };
    let next = str::ulid;
    let first = next();
    let none = ("", "");
    as_app(a, &whole(first, ang, none)).await?;
    let close = |id: Ulid, by: Option<Ulid>, how: &str| {
        let by = by.map_or("NULL".to_owned(), |by| format!("'{by}'"));
        format!(
            "UPDATE facts SET held_until = now(), closed_as = '{how}', closed_by = {jose}, replaced_by = {by} WHERE id = '{id}'"
        )
    };
    let of_cruz = next();
    as_app(a, &whole(of_cruz, cruz, none)).await?;
    let also = next();
    as_app(a, &whole(also, ang, (", beside_others", ", true"))).await?;
    let period = |from: &str, to: &str| {
        (
            ", valid_from, valid_to".to_owned(),
            format!(", {from}, {to}"),
        )
    };
    let backwards = period("'2025-01-02'", "'2025-01-02'");
    let beside = (", beside_others", ", true");
    for (sql, reason) in [
        // Without a source, or with one that is no source.
        (fact(a, next(), cruz, beside), "facts_source"),
        (
            whole(next(), cruz, beside).replacen(&format!("'{version}', 1"), "NULL, NULL", 1),
            "facts_have_a_source",
        ),
        (
            {
                let id = next();
                format!("{}; {}", fact(a, id, cruz, beside), source(id, draft, 1))
            },
            "only an Official Version is a source",
        ),
        (source(first, version, 0), "fact_sources_page_check"),
        // About nobody of this company, or as another company.
        (whole(next(), theirs, none), "facts_contact"),
        (fact(b, next(), theirs, none), "row-level security"),
        // Two values for the same days, unless someone says that both are true.
        (whole(next(), ang, none), "facts_one_value_at_a_time"),
        (
            whole(next(), ang, (&backwards.0, &backwards.1)),
            "facts_begin_before_they_end",
        ),
        // More than one value, or none of its kind.
        (
            whole(
                next(),
                cruz,
                (", beside_others, date_value", ", true, '2025-01-01'"),
            ),
            "facts_say_one_thing",
        ),
        (
            whole(next(), cruz, (", beside_others, unit", ", true, 'sq m'")),
            "facts_unit_is_of_a_number",
        ),
        // Its words, its days and what it is about never change.
        (
            "UPDATE facts SET text_value = 'L. Ang'".to_owned(),
            "permission denied",
        ),
        (
            "UPDATE facts SET valid_from = '2025-01-01'".to_owned(),
            "permission denied",
        ),
        (
            "UPDATE facts SET emptied_at = now()".to_owned(),
            "permission denied",
        ),
        ("DELETE FROM facts".to_owned(), "permission denied"),
        ("DELETE FROM fact_sources".to_owned(), "permission denied"),
        (
            "UPDATE fact_sources SET page = 2".to_owned(),
            "permission denied",
        ),
        // Closed as what it is, and replaced by something of the same kind.
        (close(first, None, "corrected"), "facts_closed_whole"),
        (close(first, Some(also), "retracted"), "facts_closed_whole"),
        (
            close(first, Some(of_cruz), "corrected"),
            "about the same Contact or Project",
        ),
        (
            close(first, Some(first), "corrected"),
            "about the same Contact or Project",
        ),
        (close(first, None, "forgotten"), "facts_closed_as_check"),
    ] {
        let error = as_app(a, &sql).await.expect_err(&sql);
        assert!(format!("{error:#}").contains(reason), "{reason}: {error:#}");
    }

    // The superuser, whom no grant holds back, is refused too.
    for sql in [
        "UPDATE facts SET text_value = 'L. Ang'",
        "UPDATE facts SET valid_from = '2025-01-01'",
        "UPDATE facts SET recorded_at = now() - interval '1 day'",
        "UPDATE facts SET source_page = 2",
        "UPDATE facts SET name = 'Owner 2', held_until = now(), closed_as = 'retracted', closed_by = recorded_by",
        "UPDATE facts SET emptied_at = now(), name = 'Removed Fact', text_value = NULL, valid_from = '2025-01-01'",
    ] {
        let error = tenancy::within(a, async |tx| {
            tx.query("RESET ROLE").unprepared().await?;
            tx.query(sql).unprepared().await.map(|_| ())
        })
        .await
        .expect_err(sql);
        assert!(
            format!("{error:#}").contains("never edited"),
            "{sql}: {error:#}"
        );
    }

    // Closed once, at the database's own time, and never again.
    let retract = format!(
        "UPDATE facts SET held_until = '2020-01-01', closed_as = 'retracted', closed_by = {jose} WHERE id = '{first}'"
    );
    as_app(a, &retract).await?;
    let now: Option<bool> = db::query!("SELECT held_until = now() FROM facts WHERE id = {first}")
        .scalar()
        .await?;
    assert_eq!(now, Some(true));
    let error = as_app(a, &retract).await.expect_err("closed twice");
    assert!(format!("{error:#}").contains("never edited"), "{error:#}");

    // Another company neither sees nor closes one.
    as_app(b, &close(of_cruz, None, "retracted")).await?;
    let held: Option<bool> =
        db::query!("SELECT held_until IS NULL FROM facts WHERE id = {of_cruz}")
            .scalar()
            .await?;
    assert_eq!(held, Some(true));

    // Nor is what is in Trash a source.
    let santos = fixtures::contact(a, "Santos", None, jose).await?;
    trash_document(a, document, jose).await?;
    let error = as_app(a, &whole(next(), santos, none))
        .await
        .expect_err("in Trash");
    assert!(
        format!("{error:#}").contains("only an Official Version"),
        "{error:#}"
    );
    Ok(())
}

/// What is left of every Fact of a company, by when it was recorded.
async fn left(company: Ulid) -> laravel::Result<Vec<(String, Option<String>, bool)>> {
    db::query!(
        "SELECT name, coalesce(text_value, amount_value::text), emptied_at IS NOT NULL FROM facts
         WHERE company_id = {company} ORDER BY id"
    )
    .select_as::<(String, Option<String>, bool)>()
    .await
}

#[laravel::test]
async fn facts_leave_with_their_last_document(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, jose, maria) = (office.pair.a.company, &office.jose, &office.pair.both);
    let _queue = queue::fake();
    let ang = fixtures::contact(a, "Ang Realty", None, jose.id).await?;
    let (one, version) = official(a, office.contracts, "Deed", jose.id).await?;
    let (two, _) = official(a, office.contracts, "Annex", jose.id).await?;
    let owner = |name: &str, value: &str| json!({ "to": "contact", "id": ang, "name": name, "kind": "text", "value": value });
    for (document, body) in [
        (one, owner("Owner", "R. Ang")),
        (one, owner("Witness", "J. Cruz")),
        (two, owner("Owner", "R. Ang")),
    ] {
        send(
            &app,
            &office,
            jose,
            &format!("/documents/{document}/facts"),
            &body,
        )
        .await
        .assert_redirect();
    }
    let rights = abilities::of(a, maria.id).await?;
    trash_document(a, one, maria.id).await?;
    trash::delete_document(
        &reentered(),
        a,
        maria.id,
        rights,
        one,
        Category::Erasure,
        "Asked",
    )
    .await?;
    // The one both said stays, with the source it has left.
    assert_eq!(
        left(a).await?,
        [
            ("Owner".to_owned(), Some("R. Ang".to_owned()), false),
            ("Removed Fact".to_owned(), None, true),
        ]
    );
    let shown = get(&app, &office, jose, &format!("/contacts/{ang}/facts")).await;
    shown
        .assert_dont_see("J. Cruz")
        .assert_dont_see("Removed Fact");
    assert_eq!(
        prop(&shown, "facts")[0]["then"][0]["sources"]
            .as_array()
            .map(Vec::len),
        Some(1)
    );
    // What the log said of it went with the Document that was erased.
    assert_eq!(holding(a, "J. Cruz").await?, 0);
    assert!(chain::check(a, &BTreeSet::new()).await?.broken.is_none());
    let _ = version;
    Ok(())
}

/// How many entries of the log hold `text`.
async fn holding(company: Ulid, text: &str) -> laravel::Result<i64> {
    let pattern = format!("%{text}%");
    let many: Option<i64> = db::query!(
        "SELECT count(*) FROM activity_payloads WHERE company_id = {company} AND payload::text LIKE {pattern}"
    )
    .scalar()
    .await?;
    Ok(many.unwrap_or_default())
}

#[laravel::test]
async fn one_that_names_a_person_is_found_and_erased(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, jose, maria) = (office.pair.a.company, &office.jose, &office.pair.both);
    let queue = queue::fake();
    let lot = fixtures::project(a, "Lot 12", None, None, jose.id).await?;
    let (deed, _) = official(a, office.contracts, "Deed", jose.id).await?;
    let (letter, _) = official(a, office.personnel, "Letter", jose.id).await?;
    let owner = |name: &str, value: &str| json!({ "to": "project", "id": lot, "name": name, "kind": "text", "value": value });
    for (document, body) in [
        (deed, owner("Owner", "Juan dela Cruz")),
        (deed, owner("Permit", "BP-1")),
        (letter, owner("Buyer", "Juan dela Cruz")),
    ] {
        send(
            &app,
            &office,
            jose,
            &format!("/documents/{document}/facts"),
            &body,
        )
        .await
        .assert_redirect();
    }
    let found = async |user: &User| {
        let page = send(
            &app,
            &office,
            user,
            "/personal-data",
            &json!({ "names": "dela Cruz, Juan" }),
        )
        .await;
        lines(&prop(&page, "found")["facts"])
    };
    // Not the one in the Confidential folder the admin cannot open.
    assert_eq!(found(maria).await, ["Owner Juan dela Cruz"]);
    let hidden: Option<Ulid> =
        db::query!("SELECT id FROM facts WHERE company_id = {a} AND name = 'Buyer'")
            .scalar()
            .await?;
    let hidden = hidden.expect("the Fact");
    let id = key_named(a, "Owner").await?;
    let erase = async |user: &User, id: Ulid, session: Value| {
        app.post(format!("/personal-data/facts/{id}/erase"))
            .acting_as(user)
            .with_session(session)
            .await
    };
    let again = json!({ "company_id": a.to_string(), "reentry.confirmed_at": laravel::now().timestamp().as_second() });
    erase(jose, id, again.clone()).await.assert_forbidden();
    erase(maria, id, in_a(&office))
        .await
        .assert_invalid(&["reentry"]);
    erase(maria, hidden, again.clone()).await.assert_not_found();
    // The file says it too.
    let file = app
        .post("/personal-data/download")
        .acting_as(maria)
        .with_session(again.clone())
        .json(json!({ "names": "Juan dela Cruz" }))
        .await;
    file.assert_ok();
    assert!(
        file.text().contains(
            r#""Fact","Owner: Juan dela Cruz","Page 1 of v1 of Deed","About Lot 12","","""#
        ),
        "{}",
        file.text()
    );
    // An export made before holds it, so nobody gets that any more.
    let export = str::ulid();
    db::query!(
        "INSERT INTO company_exports (company_id, id, asked_by, asked_at) VALUES ({a}, {export}, {maria.id}, now())"
    )
    .insert()
    .await?;
    erase(maria, id, again.clone())
        .await
        .assert_redirect_to("/personal-data");
    let export: Option<String> =
        db::query!("SELECT state FROM company_exports WHERE company_id = {a}")
            .scalar()
            .await?;
    assert_eq!(export.as_deref(), Some("withdrawn"));
    let logged: Option<i64> = db::query!(
        "SELECT count(*) FROM activity_log
         WHERE company_id = {a} AND action = 'activity.details_erased' AND actor_id = {maria.id}"
    )
    .scalar()
    .await?;
    assert_eq!(logged, Some(1));
    erase(maria, id, again).await.assert_not_found();
    assert_eq!(found(maria).await, Vec::<String>::new());
    // Only the one in the closed Folder names him still.
    assert_eq!(holding(a, "Juan dela Cruz").await?, 1);
    queue.assert_pushed::<ClearExports>();
    let kept: Option<i64> = db::query!(
        "SELECT count(*) FROM deletions_due WHERE company_id = {a} AND kind = 'fact' AND item_id = {id} AND category = 'erasure'"
    )
    .scalar()
    .await?;
    assert_eq!(kept, Some(1));
    // Never without the ledger.
    let error = as_app(a, &format!("SELECT erase_fact('{hidden}')"))
        .await
        .expect_err("no ledger");
    assert!(
        format!("{error:#}").contains("kept outside the database"),
        "{error:#}"
    );

    // A restore from backup brought the other back.
    let item = ledger::Item::Fact(hidden);
    assert_eq!(
        personal_data::erase_again(a, item).await?,
        trash::Again::Deleted
    );
    assert_eq!(
        personal_data::erase_again(a, item).await?,
        trash::Again::Gone
    );
    assert_eq!(holding(a, "Juan dela Cruz").await?, 0);
    assert!(chain::check(a, &BTreeSet::new()).await?.broken.is_none());

    // As many as one report holds, and one more, which the file says.
    let shop = fixtures::contact(a, "Santos Hardware", None, jose.id).await?;
    let first = fixtures::fact(a, deed, shop, "Juan dela Cruz", jose.id).await?;
    for (many, more) in [(1999, false), (2000, true)] {
        up_to(a, first, many).await?;
        let file = app
            .post("/personal-data/download")
            .acting_as(maria)
            .with_session(json!({ "company_id": a.to_string(), "reentry.confirmed_at": laravel::now().timestamp().as_second() }))
            .json(json!({ "names": "Juan dela Cruz" }))
            .await;
        file.assert_ok();
        let text = file.text();
        assert_eq!(text.matches("Santos Hardware").count(), 2000, "{many}");
        assert_eq!(text.contains("There is more"), more, "{many}");
    }
    Ok(())
}

async fn key_named(company: Ulid, name: &str) -> laravel::Result<Ulid> {
    let id: Option<Ulid> =
        db::query!("SELECT id FROM facts WHERE company_id = {company} AND name = {name}")
            .scalar()
            .await?;
    Ok(id.expect("the Fact"))
}

#[laravel::test]
async fn an_erased_contact_takes_what_is_said_of_it_along(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, jose, maria) = (office.pair.a.company, &office.jose, &office.pair.both);
    let queue = queue::fake();
    let (deed, _) = official(a, office.contracts, "Deed", jose.id).await?;
    let ang = fixtures::contact(a, "R. Ang", None, jose.id).await?;
    let cruz = fixtures::contact(a, "Cruz", None, jose.id).await?;
    for (contact, value) in [(ang, "Makati"), (cruz, "Pasig")] {
        let body = json!({ "to": "contact", "id": contact, "name": "Lives in", "kind": "text", "value": value });
        send(
            &app,
            &office,
            jose,
            &format!("/documents/{deed}/facts"),
            &body,
        )
        .await
        .assert_redirect();
    }
    // What is about a person of that name is in the report on them.
    let page = send(
        &app,
        &office,
        maria,
        "/personal-data",
        &json!({ "names": "R. Ang" }),
    )
    .await;
    assert_eq!(lines(&prop(&page, "found")["facts"]), ["Lives in Makati"]);
    db::query!("UPDATE contacts SET deleted_at = now(), deleted_by = {maria.id} WHERE id = {ang}")
        .update()
        .await?;
    personal_data::erase_contact(&reentered(), a, maria.id, ang).await?;
    queue.assert_pushed::<ClearExports>();
    assert_eq!(
        left(a).await?,
        [
            ("Removed Fact".to_owned(), None, true),
            ("Lives in".to_owned(), Some("Pasig".to_owned()), false),
        ]
    );
    assert_eq!(on_page(&app, &office, jose, deed).await, ["Lives in Pasig"]);
    assert_eq!(holding(a, "Makati").await?, 0);
    assert_eq!(holding(a, "Pasig").await?, 1);
    Ok(())
}

#[laravel::test]
async fn looking_at_them_is_in_the_log_for_admins(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, jose, maria) = (office.pair.a.company, &office.jose, &office.pair.both);
    let ang = fixtures::contact(a, "Ang Realty", None, jose.id).await?;
    // Also when there is nothing: an entry says nothing of what there is.
    get(&app, &office, jose, &format!("/contacts/{ang}/facts"))
        .await
        .assert_ok();
    assert_eq!(
        logged(a, "facts.viewed").await?,
        [(ang, jose.id, json!({}))]
    );
    let page = get(&app, &office, maria, &format!("/contacts/{ang}")).await;
    assert_eq!(prop(&page, "activity")["entries"], json!([]));
    get(&app, &office, maria, "/activity")
        .await
        .assert_see("looked at its Facts");
    // One that is deleted has no such page, and nothing is logged.
    db::query!("UPDATE contacts SET deleted_at = now(), deleted_by = {maria.id} WHERE id = {ang}")
        .update()
        .await?;
    get(&app, &office, maria, &format!("/contacts/{ang}/facts"))
        .await
        .assert_not_found();
    assert_eq!(logged(a, "facts.viewed").await?.len(), 1);
    Ok(())
}

/// Whoever may take the records away may look back in them too, admin or not
/// (PD-03).
#[test]
fn an_admin_and_whoever_may_export_look_back() {
    for (names, may) in [
        (&["use", "admin"][..], true),
        (&["use", "export"], true),
        (&["use", "download", "inbox_review"], false),
    ] {
        let abilities = Abilities::from_names(names.iter().copied()).expect("abilities there are");
        assert_eq!(facts::may_look_back(abilities), may, "{names:?}");
    }
}
