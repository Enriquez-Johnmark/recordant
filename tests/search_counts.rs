//! W4.7 (D-064, D-067, D-205): how search does, in counts alone. What was
//! searched for is in no table, no log and no count.

mod support;

use std::time::Duration;

use app::search::watch;
use app::tenancy;
use app::testing::{fixtures, look_alike};
use laravel::db;
use laravel::str::Ulid;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde_json::Value;
use support::folders::{Office, in_a, office};
use support::logs::Logs;
use support::search::{document, find, says, words};

async fn search(app: &Application, office: &Office, form: &[(&str, &str)]) {
    app.post("/search")
        .acting_as(&office.pia)
        .with_session(in_a(office))
        .form(form)
        .await
        .assert_ok();
}

/// Every company's rows, as numbers.
async fn counted() -> laravel::Result<Vec<(Ulid, i64, i64, i64, i64)>> {
    db::query!(
        "SELECT company_id, searches, found_nothing, over_500_ms, over_1500_ms
         FROM search_counts ORDER BY company_id, day"
    )
    .select_as()
    .await
}

#[laravel::test]
async fn each_search_is_counted_once(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, office.pair.both.id);
    for number in 1..=21 {
        document(a, office.contracts, &format!("Basalt {number}"), maria).await?;
    }

    // Opening the page is no search, and neither is asking for nothing.
    app.get("/search")
        .acting_as(&office.pia)
        .with_session(in_a(&office))
        .await
        .assert_ok();
    search(&app, &office, &[("text", " ")]).await;
    assert_eq!(counted().await?, []);

    search(&app, &office, &[("text", "basalt")]).await;
    // The next page is the same search.
    search(&app, &office, &[("text", "basalt"), ("page", "2")]).await;
    search(&app, &office, &[("text", "gneiss")]).await;
    search(&app, &office, &[("text", "basalt"), ("sort", "title")]).await;
    search(&app, &office, &[("text", "basalt"), ("page", "1")]).await;
    let all: Vec<_> = counted()
        .await?
        .into_iter()
        .map(|(company, searches, nothing, ..)| (company, searches, nothing))
        .collect();
    assert_eq!(all, [(a, 4, 1)]);

    Ok(())
}

#[laravel::test]
async fn a_day_ends_at_midnight_in_manila(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    app.travel_to("2027-03-01T15:59:00Z".parse::<Timestamp>()?);
    search(&app, &office, &[("text", "basalt")]).await;
    app.travel_to("2027-03-01T16:01:00Z".parse::<Timestamp>()?);
    search(&app, &office, &[("text", "basalt")]).await;
    let days: Vec<(String,)> = db::query!("SELECT day::text FROM search_counts ORDER BY day")
        .select_as()
        .await?;
    assert_eq!(
        days,
        [("2027-03-01".to_owned(),), ("2027-03-02".to_owned(),)]
    );
    app.travel_back();
    Ok(())
}

#[laravel::test]
async fn how_long_a_search_took_is_counted(_app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, office.pair.both.id);
    document(a, office.contracts, "Basalt", maria).await?;
    let answer = find(&app::search::Postgres, a, maria, words("basalt"))
        .await?
        .expect("an answer");
    for ms in [3, 500, 501, 1500, 1501, 90_000] {
        tenancy::within(a, async |tx| {
            watch::count(tx, &answer, Duration::from_millis(ms)).await
        })
        .await?;
    }
    assert_eq!(counted().await?, [(a, 6, 0, 4, 2)]);
    Ok(())
}

/// A search is counted with neither its words nor who asked.
#[laravel::test]
async fn what_was_typed_is_in_no_table_and_no_log(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, office.pair.both.id);
    let lease = document(a, office.contracts, "Lease of Unit 9", maria).await?;
    says(a, lease, maria, ("official", &["Rent is due monthly"])).await?;
    let word = "kalamansi";

    let logs = Logs::start();
    search(&app, &office, &[("text", word)]).await;
    search(
        &app,
        &office,
        &[("text", "rent"), ("page", "7"), ("contact", word)],
    )
    .await;
    app.post("/search")
        .acting_as(&office.pia)
        .with_session(in_a(&office))
        .from("/search")
        .form([("text", word), ("page[a]", word)])
        .await;
    // The database fails in the middle of a search: that is in the log.
    db::query!("ALTER FUNCTION words_are_in(tsquery[], integer) RENAME TO gone")
        .select()
        .await?;
    app.post("/search")
        .acting_as(&office.pia)
        .with_session(in_a(&office))
        .form([("text", word)])
        .await
        .assert_internal_server_error();
    let text = logs.text();
    assert!(
        text.contains("words_are_in"),
        "the failure is logged: {text}"
    );
    assert!(!text.to_lowercase().contains(word), "{text}");
    drop(logs);

    let holding: Vec<(String,)> = db::query!(
        "SELECT c.relname::text FROM pg_class c
         WHERE c.relkind = 'r' AND c.relnamespace = 'public'::regnamespace
           AND query_to_xml(format('SELECT 1 FROM %I t WHERE t::text ILIKE %L LIMIT 1', c.relname, '%' || {word} || '%'),
                            true, true, '')::text LIKE '%<row%'"
    )
    .select_as()
    .await?;
    assert_eq!(holding, []);
    let columns: Vec<(String,)> = db::query!(
        "SELECT column_name || ' ' || data_type FROM information_schema.columns
         WHERE table_name = 'search_counts' ORDER BY ordinal_position"
    )
    .select_as()
    .await?;
    let columns: Vec<_> = columns.iter().map(|(column,)| column.as_str()).collect();
    assert_eq!(
        columns,
        [
            "company_id character varying",
            "day date",
            "searches bigint",
            "found_nothing bigint",
            "over_500_ms bigint",
            "over_1500_ms bigint",
            "text_bytes bigint",
        ]
    );
    Ok(())
}

#[laravel::test]
async fn the_text_is_measured_every_night(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, b) = (office.pair.a.company, office.pair.b.company);
    let maria = office.pair.both.id;
    let lease = document(a, office.contracts, "Lease", maria).await?;
    says(a, lease, maria, ("official", &["Año", "Two"])).await?;
    says(a, lease, maria, ("draft", &["12345"])).await?;
    let sizes = async || -> laravel::Result<Vec<(Ulid, Option<i64>)>> {
        db::query!("SELECT company_id, text_bytes FROM search_counts ORDER BY company_id, day")
            .select_as()
            .await
    };
    let mut expected = vec![(a, Some(4 + 3 + 5)), (b, Some(0))];
    expected.sort_unstable();

    app.command("search:measure").await.assert_successful();
    assert_eq!(sizes().await?, expected);
    // A second time the same day it takes the place of the first.
    says(a, lease, maria, ("draft", &["678"])).await?;
    app.command("search:measure").await.assert_successful();
    for (company, size) in &mut expected {
        if *company == a {
            *size = Some(15);
        }
    }
    assert_eq!(sizes().await?, expected);
    app.command("schedule:list")
        .await
        .assert_successful()
        .assert_output_contains("search:measure");
    Ok(())
}

/// The counts are ours: the app adds to them for the open company, and reads
/// them for the staff console alone.
#[laravel::test]
async fn the_counts_are_written_one_way(_app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let (a, b) = (pair.a.company, pair.b.company);
    for sql in [
        "SELECT * FROM search_counts",
        "DELETE FROM search_counts",
        "UPDATE search_counts SET searches = 0",
        "INSERT INTO search_counts (company_id, day) VALUES ('x', '2027-01-01')",
    ] {
        let why = tenancy::within(a, async |tx| tx.query(sql).select().await)
            .await
            .expect_err(sql)
            .to_string();
        assert!(
            why.contains("permission denied for table search_counts"),
            "{sql}: {why}"
        );
    }
    tenancy::within(a, async |tx| {
        db::query!(tx, "SELECT count_search('2027-01-01', true, 10)")
            .select()
            .await?;
        watch::measure_text(tx).await
    })
    .await?;
    let others = db::query!("SELECT 1 FROM search_counts WHERE company_id = {b}")
        .select()
        .await?;
    assert!(others.is_empty());
    Ok(())
}

/// Counts for one day of a company, `ago` days before today.
async fn day(company: Ulid, ago: i32, counts: [i64; 4], text: Option<i64>) -> laravel::Result<()> {
    let [searches, nothing, half, long] = counts;
    db::query!(
        "INSERT INTO search_counts (company_id, day, searches, found_nothing, over_500_ms, over_1500_ms, text_bytes)
         VALUES ({company}, '2027-03-20'::date - {ago}::integer, {searches}, {nothing}, {half}, {long}, {text})"
    )
    .insert()
    .await?;
    Ok(())
}

async fn watched(app: &Application) -> laravel::Result<Value> {
    let sam = db::query!("SELECT 1 FROM users WHERE email = 'sam@recordant.test'")
        .select()
        .await?;
    if sam.is_empty() {
        fixtures::staff("Sam Cruz", "sam@recordant.test").await?;
    }
    let sam = app::models::User::query()
        .filter(app::models::User::email.eq("sam@recordant.test"))
        .first()
        .await?
        .expect("Sam");
    let page = app.get("/console/search").acting_as(&sam).await;
    page.assert_ok();
    let page = page.assert_inertia();
    page.component("console/Search")
        .equals("enough", watch::ENOUGH);
    Ok(page.prop("watched").cloned().unwrap_or_default())
}

fn triggers(watched: &Value) -> [&str; 3] {
    ["slow", "nothing", "text"].map(|name| watched[name].as_str().unwrap_or_default())
}

#[laravel::test]
async fn our_staff_see_how_search_does(app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let (a, b) = (pair.a.company, pair.b.company);
    app.travel_to("2027-03-20T04:00:00Z".parse::<Timestamp>()?);
    let start = watched(&app).await?;
    assert_eq!(triggers(&start), ["too_early"; 3]);
    assert_eq!(start["companies"], json!([]));

    day(a, 0, [5, 5, 5, 5], None).await?;
    day(a, 1, [60, 4, 20, 2], Some(700)).await?;
    day(b, 7, [40, 6, 10, 3], Some(90)).await?;
    day(b, 8, [99, 10, 30, 5], Some(80)).await?;
    day(a, 14, [1, 0, 0, 0], Some(600)).await?;
    day(a, 15, [1000, 1000, 1000, 1000], None).await?;

    let shown = watched(&app).await?;
    assert_eq!(
        shown["last_week"],
        json!({ "searches": 100, "found_nothing": 10, "over_500_ms": 30, "over_1500_ms": 5 })
    );
    assert_eq!(
        shown["week_before"],
        json!({ "searches": 100, "found_nothing": 10, "over_500_ms": 30, "over_1500_ms": 5 })
    );
    // Exactly one in ten and one in twenty, twice, is not more than that;
    // nor do those over half a second say anything of the limit.
    assert_eq!(triggers(&shown), ["does_not"; 3]);
    assert_eq!(shown["text_bytes"], 790);
    let days = shown["days"].as_array().expect("days");
    assert_eq!(days.len(), 15);
    assert_eq!(
        (&days[0]["day"], &days[0]["searches"]),
        (&json!("2027-03-20"), &json!(5))
    );
    assert_eq!(
        (&days[14]["day"], &days[14]["searches"]),
        (&json!("2027-03-06"), &json!(1))
    );
    assert_eq!(days[2]["searches"], 0);
    let companies: Vec<_> = shown["companies"]
        .as_array()
        .expect("companies")
        .iter()
        .map(|one| {
            (
                one["id"].clone(),
                one["searches"].clone(),
                one["text_bytes"].clone(),
            )
        })
        .collect();
    assert_eq!(
        companies,
        [
            (json!(b.to_string()), json!(139), json!(90)),
            (json!(a.to_string()), json!(66), json!(700)),
        ]
    );

    // Over a limit in one week alone, then in both.
    db::query!("UPDATE search_counts SET found_nothing = 11, over_500_ms = 20, over_1500_ms = 6 WHERE company_id = {a} AND searches = 60")
        .update()
        .await?;
    assert_eq!(triggers(&watched(&app).await?), ["does_not"; 3]);
    db::query!("UPDATE search_counts SET found_nothing = 11, over_500_ms = 20, over_1500_ms = 6 WHERE searches = 99")
        .update()
        .await?;
    assert_eq!(
        triggers(&watched(&app).await?),
        ["holds", "holds", "does_not"]
    );
    // One search fewer in a week is too few to say.
    db::query!("UPDATE search_counts SET searches = 98 WHERE searches = 99")
        .update()
        .await?;
    assert_eq!(
        triggers(&watched(&app).await?),
        ["too_early", "too_early", "does_not"]
    );

    let most = watch::MOST_TEXT;
    db::query!("UPDATE search_counts SET text_bytes = {most} - 700 WHERE text_bytes = 90")
        .update()
        .await?;
    assert_eq!(watched(&app).await?["text"], "does_not");
    db::query!("UPDATE search_counts SET text_bytes = 701 WHERE text_bytes = 700")
        .update()
        .await?;
    assert_eq!(watched(&app).await?["text"], "holds");
    app.travel_back();
    Ok(())
}
