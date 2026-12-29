//! Search of Facts by words and by meaning (W14.18, D-246): what is found,
//! by whom, for which day, with the model and without it, and that what the
//! model said of a Fact goes when its words change or go. A stand-in is the
//! model here; `tests/meaning.rs` asks the real one.

mod support;

use std::time::Duration;

use app::abilities::{Abilities, Ability};
use app::activity::Reader;
use app::models::User;
use app::tenancy;
use app::testing::{fixtures, reentered};
use laravel::db;
use laravel::str::Ulid;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::folders::{Office, in_a, logged, office};
use support::meaning::{beside, heard, stand_in};

fn app_with_a_model() -> Application {
    app::testing::configure()
        .with_env("MEANING_SOCKET", stand_in())
        .create()
}

fn app_with_a_model_that_is_gone() -> Application {
    app::testing::configure()
        .with_env("MEANING_SOCKET", "/nowhere/meaning.sock")
        .create()
}

/// Search as `user` does on the page.
async fn search(app: &Application, office: &Office, user: &User, form: &Value) -> TestResponse {
    app.post("/search")
        .acting_as(user)
        .with_session(in_a(office))
        .json(form)
        .await
}

/// What the page shows of the Facts, a line each; none when it shows no list.
fn shown(page: &TestResponse) -> Option<Vec<String>> {
    page.assert_ok();
    let facts = page.assert_inertia().prop("facts")?.clone();
    let facts = facts.get("facts")?.as_array()?;
    let part = |fact: &Value, name: &str| fact[name].as_str().unwrap_or_default().to_owned();
    let line = |fact: &Value| {
        let about = part(&fact["about"], "name");
        format!("{about}: {} {}", part(fact, "name"), part(fact, "value"))
    };
    Some(facts.iter().map(line).collect())
}

async fn found(app: &Application, office: &Office, user: &User, text: &str) -> Vec<String> {
    shown(&search(app, office, user, &json!({ "text": text })).await).expect("a list")
}

/// A filed Document of `company` with an Official Version.
async fn official(company: Ulid, folder: Ulid, title: &str, by: i64) -> laravel::Result<Ulid> {
    let document = fixtures::document(company, title, by).await?;
    fixtures::file(company, document, folder).await?;
    let version = fixtures::version(company, document, by).await?;
    fixtures::state(company, version, "official").await?;
    Ok(document)
}

/// Record what `document` says, as `user` does on its page.
async fn say(app: &Application, office: &Office, user: &User, document: Ulid, fact: &Value) {
    app.post(format!("/documents/{document}/facts"))
        .acting_as(user)
        .with_session(in_a(office))
        .json(fact)
        .await
        .assert_redirect()
        .assert_valid(&[]);
}

fn rent(contact: Ulid, amount: &str) -> Value {
    json!({ "to": "contact", "id": contact, "name": "Monthly rent", "kind": "amount", "value": amount, "page": "1" })
}

fn text(contact: Ulid, name: &str, value: &str) -> Value {
    json!({ "to": "contact", "id": contact, "name": name, "kind": "text", "value": value, "page": "1" })
}

/// The rows the database keeps of `company`: how many, and how many of them
/// the model has read.
async fn kept(company: Ulid) -> laravel::Result<(i64, i64)> {
    let row = db::query!(
        "SELECT count(*) AS rows, count(numbers) AS read FROM fact_meanings WHERE company_id = {company}"
    )
    .select_one_as::<(i64, i64)>()
    .await?;
    Ok(row.unwrap_or_default())
}

/// The first criterion's shape: the question has no word of the Fact but the
/// name, and finds it once the model has read it.
#[laravel::test(app = app_with_a_model)]
async fn a_question_finds_what_it_does_not_name(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, jose) = (office.pair.a.company, &office.jose);
    let santos = fixtures::contact(a, "Santos Bakery", None, jose.id).await?;
    let lease = official(a, office.contracts, "Lease", jose.id).await?;
    say(&app, &office, jose, lease, &rent(santos, "45000")).await;
    let owner = text(santos, "Lot number", "12");
    say(&app, &office, jose, lease, &owner).await;
    let question = "magkano ang puwesto ng Santos";

    // By words alone "Santos" is not enough: every Fact here has it.
    assert_eq!(kept(a).await?, (2, 0));
    assert!(found(&app, &office, jose, question).await.is_empty());
    app.command("facts:read").await.assert_successful();
    assert_eq!(kept(a).await?, (2, 2));
    assert_eq!(
        found(&app, &office, jose, question).await,
        ["Santos Bakery: Monthly rent 45000.00"]
    );
    // The model is told what they say, and what was asked, as they stand.
    assert_eq!(
        heard()
            .into_iter()
            .filter(|text| !text.starts_with("magkano"))
            .collect::<Vec<_>>(),
        [
            "Santos Bakery: Monthly rent: ₱45,000.00",
            "Santos Bakery: Lot number: 12"
        ]
    );
    // Something else is near nothing, and says so.
    assert!(
        found(&app, &office, jose, "Christmas raffle")
            .await
            .is_empty()
    );
    // What it read once it does not read again.
    let before = heard().len();
    app.command("facts:read").await.assert_successful();
    assert_eq!(heard().len(), before);
    Ok(())
}

/// Without the model, and with one that does not answer, words are enough.
#[laravel::test(app = app_with_a_model_that_is_gone)]
async fn words_find_one_when_the_model_does_not_answer(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, jose) = (office.pair.a.company, &office.jose);
    let santos = fixtures::contact(a, "Santos Bakery", None, jose.id).await?;
    let lease = official(a, office.contracts, "Lease", jose.id).await?;
    say(&app, &office, jose, lease, &rent(santos, "45000")).await;
    let plate = json!({ "to": "contact", "id": santos, "name": "Weight", "kind": "number", "value": "12.50", "unit": "tons", "page": "1" });
    say(&app, &office, jose, lease, &plate).await;
    let all = ["Santos Bakery: Monthly rent 45000.00"];

    assert_eq!(found(&app, &office, jose, "rent of Santos").await, all);
    // In the other language, and with a word that nothing has.
    assert_eq!(
        found(&app, &office, jose, "magkano ang upa ng Santos Bakery").await,
        all
    );
    assert_eq!(
        found(&app, &office, jose, "tons").await,
        ["Santos Bakery: Weight 12.5"]
    );
    assert!(
        found(&app, &office, jose, "deposit of Reyes")
            .await
            .is_empty()
    );
    // The command says that nothing was read.
    app.command("facts:read").await.assert_failed();
    assert_eq!(kept(a).await?, (2, 0));
    Ok(())
}

#[laravel::test]
async fn without_a_model_nothing_is_read_and_nothing_fails(
    app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let (a, jose) = (office.pair.a.company, &office.jose);
    let santos = fixtures::contact(a, "Santos Bakery", None, jose.id).await?;
    let lease = official(a, office.contracts, "Lease", jose.id).await?;
    say(&app, &office, jose, lease, &rent(santos, "45000")).await;
    app.command("facts:read").await.assert_successful();
    assert_eq!(kept(a).await?, (1, 0));
    assert_eq!(found(&app, &office, jose, "monthly rent").await.len(), 1);
    Ok(())
}

/// Only what was true on the day asked about, which is today when none is.
#[laravel::test(app = app_with_a_model)]
async fn a_day_has_its_own_answer(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, jose) = (office.pair.a.company, &office.jose);
    let santos = fixtures::contact(a, "Santos Bakery", None, jose.id).await?;
    let lease = official(a, office.contracts, "Lease", jose.id).await?;
    for (amount, from, until) in [
        ("30000", "2020-01-01", "2020-12-31"),
        ("45000", "2021-01-01", ""),
    ] {
        let mut fact = rent(santos, amount);
        fact["from"] = json!(from);
        fact["until"] = json!(until);
        say(&app, &office, jose, lease, &fact).await;
    }
    app.command("facts:read").await.assert_successful();
    let on = async |day: &str| {
        let form = json!({ "text": "Santos rent", "true_on": day });
        let page = search(&app, &office, jose, &form).await;
        let asked = page.assert_inertia().prop("answer").expect("an answer")["asked"].clone();
        (shown(&page).expect("a list"), asked["true_on"].clone())
    };
    let (old, new) = (
        "Santos Bakery: Monthly rent 30000.00",
        "Santos Bakery: Monthly rent 45000.00",
    );
    assert_eq!(found(&app, &office, jose, "Santos rent").await, [new]);
    assert_eq!(
        on("2020-01-01").await,
        (vec![old.to_owned()], json!("2020-01-01"))
    );
    assert_eq!(on("2020-12-31").await.0, [old]);
    assert_eq!(on("2021-01-01").await.0, [new]);
    assert!(on("2019-12-31").await.0.is_empty());
    // What is no day is as none.
    assert_eq!(on("yesterday").await, (vec![new.to_owned()], Value::Null));
    assert_eq!(on("0001-01-01").await, (vec![new.to_owned()], Value::Null));
    Ok(())
}

/// Whoever can open no source gets the very answer of a company without it.
#[laravel::test(app = app_with_a_model)]
async fn one_is_found_by_whoever_can_open_a_source_and_by_nobody_else(
    app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let (a, b) = (office.pair.a.company, office.pair.b.company);
    let (jose, pia, vera) = (&office.jose, &office.pia, &office.vera);
    let maria = &office.pair.both;
    let santos = fixtures::contact(a, "Santos Bakery", None, jose.id).await?;
    let form = json!({ "text": "how much is the space of Santos" });
    let facts = |page: &TestResponse| page.assert_inertia().prop("facts").cloned();
    let nothing = facts(&search(&app, &office, pia, &form).await);
    assert_eq!(
        nothing.as_ref().map(|found| &found["facts"]),
        Some(&json!([]))
    );

    // In a Confidential Folder that Jose alone can open, and in another
    // company, where Maria works too.
    let secret = official(a, office.personnel, "Side letter", jose.id).await?;
    say(&app, &office, jose, secret, &rent(santos, "10000")).await;
    let theirs = official(b, fixtures::general(b).await?, "Lease", maria.id).await?;
    let santos_of_b = fixtures::contact(b, "Santos Bakery", None, maria.id).await?;
    fixtures::fact(
        b,
        theirs,
        santos_of_b,
        "rent of the space of Santos",
        maria.id,
    )
    .await?;
    app.command("facts:read").await.assert_successful();
    assert_eq!((kept(a).await?, kept(b).await?), ((1, 1), (1, 1)));
    for user in [pia, maria, vera] {
        assert_eq!(facts(&search(&app, &office, user, &form).await), nothing);
    }
    assert_eq!(logged(a, "facts.viewed").await?, []);
    assert_eq!(
        shown(&search(&app, &office, jose, &form).await).expect("a list"),
        ["Santos Bakery: Monthly rent 10000.00"]
    );
    // What a Fact says was read, and the log has by whom (F14.23); never what
    // was asked for (D-067).
    let seen = logged(a, "facts.viewed").await?;
    assert_eq!(seen.len(), 1);
    assert_eq!((seen[0].0, seen[0].1), (santos, jose.id));
    assert!(!seen[0].2.to_string().contains("space"));

    // A page of a Version that is no longer Official is for Contribute.
    let lease = official(a, office.contracts, "Lease", jose.id).await?;
    say(
        &app,
        &office,
        jose,
        lease,
        &text(santos, "Rent review", "Every May"),
    )
    .await;
    app.command("facts:read").await.assert_successful();
    fixtures::grant_person(a, office.contracts, vera.id, "view").await?;
    let review = ["Santos Bakery: Rent review Every May"];
    for user in [pia, vera] {
        assert_eq!(
            shown(&search(&app, &office, user, &form).await).expect("a list"),
            review
        );
    }
    db::query!("UPDATE version_states SET state = 'withdrawn', reason = 'Wrong' WHERE document_id = {lease}")
        .update()
        .await?;
    assert_eq!(
        shown(&search(&app, &office, pia, &form).await).expect("a list"),
        review
    );
    assert_eq!(facts(&search(&app, &office, vera, &form).await), nothing);
    // One in Trash is found by nobody.
    db::query!(
        "UPDATE documents SET trashed_at = now(), trashed_by = {jose.id} WHERE id = {lease}"
    )
    .update()
    .await?;
    assert_eq!(facts(&search(&app, &office, pia, &form).await), nothing);
    Ok(())
}

/// The filters of the page: what only a Document has leaves no Facts, and a
/// Contact or a Project leaves its own.
#[laravel::test]
async fn the_filters_leave_what_they_say(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, jose) = (office.pair.a.company, &office.jose);
    let santos = fixtures::contact(a, "Santos Bakery", None, jose.id).await?;
    let reyes = fixtures::contact(a, "Reyes Hardware", None, jose.id).await?;
    let tower = fixtures::project(a, "Tower B", Some("TB-7"), None, jose.id).await?;
    let lease = official(a, office.contracts, "Lease", jose.id).await?;
    say(&app, &office, jose, lease, &rent(santos, "45000")).await;
    say(&app, &office, jose, lease, &rent(reyes, "28000")).await;
    let mut of_tower = rent(tower, "90000");
    of_tower["to"] = json!("project");
    say(&app, &office, jose, lease, &of_tower).await;

    let with = async |name: &str, value: Value| {
        let mut form = json!({ "text": "monthly rent" });
        form[name] = value;
        let mut lines = shown(&search(&app, &office, jose, &form).await);
        if let Some(lines) = &mut lines {
            lines.sort();
        }
        lines
    };
    let one = |line: &str| Some(vec![line.to_owned()]);
    let all = with("page", json!("1")).await.expect("a list");
    assert_eq!(all.len(), 3);
    assert_eq!(
        with("contact", json!(santos)).await,
        one("Santos Bakery: Monthly rent 45000.00")
    );
    assert_eq!(
        with("project", json!(tower)).await,
        one("Tower B: Monthly rent 90000.00")
    );
    for (name, value) in [
        ("page", json!("2")),
        ("folder", json!(office.contracts)),
        ("type", json!(fixtures::preset_type(a, "contract").await?)),
        ("status", json!("official")),
        ("dated_from", json!("2020-01-01")),
        ("dated_to", json!("2030-01-01")),
        ("currency", json!("PHP")),
        ("amount_from", json!("1")),
        ("amount_to", json!("100000")),
        ("text", json!("  ")),
    ] {
        assert_eq!(with(name, value).await, None, "{name}");
    }
    let both = json!({ "text": "monthly rent", "contact": santos, "project": tower });
    assert_eq!(shown(&search(&app, &office, jose, &both).await), None);
    // By the code of a Project, and by nothing a Contact keeps for itself.
    assert_eq!(
        found(&app, &office, jose, "TB-7 rent").await,
        ["Tower B: Monthly rent 90000.00"]
    );
    db::query!("UPDATE contacts SET address = 'Mabini Street' WHERE id = {reyes}")
        .update()
        .await?;
    assert!(found(&app, &office, jose, "Mabini").await.is_empty());
    Ok(())
}

/// What the model said of a Fact is of one wording: with another name of what
/// it is about it is read again, and it goes when the Fact is held no more.
#[laravel::test(app = app_with_a_model)]
async fn what_it_means_goes_with_what_it_says(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, jose, maria) = (office.pair.a.company, &office.jose, &office.pair.both);
    let santos = fixtures::contact(a, "Santos Bakery", None, jose.id).await?;
    let twin = fixtures::contact(a, "Panaderya", None, jose.id).await?;
    let tower = fixtures::project(a, "Tower B", None, None, jose.id).await?;
    let lease = official(a, office.contracts, "Lease", jose.id).await?;
    say(&app, &office, jose, lease, &rent(santos, "45000")).await;
    say(
        &app,
        &office,
        jose,
        lease,
        &text(twin, "Deposit", "Two months"),
    )
    .await;
    let mut of_tower = rent(tower, "90000");
    of_tower["to"] = json!("project");
    say(&app, &office, jose, lease, &of_tower).await;
    let read = async || {
        app.command("facts:read").await.assert_successful();
        kept(a).await
    };
    assert_eq!(read().await?, (3, 3));

    // Another address is no other name.
    db::query!("UPDATE contacts SET address = 'Mabini Street' WHERE id = {santos}")
        .update()
        .await?;
    assert_eq!(kept(a).await?, (3, 3));
    db::query!("UPDATE contacts SET name = 'Cruz Cafe' WHERE id = {santos}")
        .update()
        .await?;
    assert_eq!(kept(a).await?, (3, 2));
    // Found by its new name at once, by its words, and by the old one no more.
    assert_eq!(
        found(&app, &office, jose, "rent of Cruz").await[0],
        "Cruz Cafe: Monthly rent 45000.00"
    );
    read().await?;
    assert_eq!(
        heard().last().map(String::as_str),
        Some("Cruz Cafe: Monthly rent: ₱45,000.00")
    );
    db::query!("UPDATE projects SET code = 'TB-7' WHERE id = {tower}")
        .update()
        .await?;
    assert_eq!(kept(a).await?, (3, 2));
    assert_eq!(read().await?, (3, 3));

    // A duplicate is read under the name of the one that was kept.
    let merge = json!({ "duplicate": twin.to_string() });
    app.post(format!("/contacts/{santos}/merge"))
        .acting_as(maria)
        .with_session(in_a(&office))
        .json(&merge)
        .await
        .assert_redirect()
        .assert_valid(&[]);
    assert_eq!(kept(a).await?, (3, 2));
    assert_eq!(read().await?, (3, 3));
    assert_eq!(
        heard().last().map(String::as_str),
        Some("Cruz Cafe: Deposit: Two months")
    );
    assert_eq!(
        found(&app, &office, jose, "bond of Cruz").await,
        ["Cruz Cafe: Deposit Two months"]
    );
    db::query!("UPDATE contacts SET name = 'Cruz and Sons' WHERE id = {santos}")
        .update()
        .await?;
    assert_eq!(kept(a).await?, (3, 1));
    // A deleted one is found nowhere, with what was merged into it.
    db::query!(
        "UPDATE contacts SET deleted_at = now(), deleted_by = {maria.id} WHERE id = {santos}"
    )
    .update()
    .await?;
    assert!(
        found(&app, &office, jose, "deposit of Cruz")
            .await
            .is_empty()
    );
    db::query!("UPDATE contacts SET deleted_at = NULL, deleted_by = NULL WHERE id = {santos}")
        .update()
        .await?;

    // Taken back, and erased.
    let fact: Option<Ulid> =
        db::query!("SELECT id FROM facts WHERE company_id = {a} AND contact_id = {santos}")
            .scalar()
            .await?;
    let fact = fact.expect("the rent");
    app.delete(format!("/documents/{lease}/facts/{fact}"))
        .acting_as(jose)
        .with_session(in_a(&office))
        .await
        .assert_redirect()
        .assert_valid(&[]);
    assert_eq!(kept(a).await?.0, 2);
    let fact: Option<Ulid> =
        db::query!("SELECT id FROM facts WHERE company_id = {a} AND contact_id = {twin}")
            .scalar()
            .await?;
    let reader = Reader {
        user: maria.id,
        abilities: Abilities::NONE.with(Ability::Admin),
    };
    app::facts::erase(&reentered(), a, reader, fact.expect("the deposit")).await?;
    assert_eq!(kept(a).await?.0, 1);
    Ok(())
}

/// The model read one wording while someone gave the Contact another name:
/// what it said is not kept for the new one.
#[laravel::test(app = app_with_a_model)]
async fn what_changed_while_the_model_read_is_read_again(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, jose) = (office.pair.a.company, &office.jose);
    let santos = fixtures::contact(a, "Santos Bakery", None, jose.id).await?;
    let lease = official(a, office.contracts, "Lease", jose.id).await?;
    say(&app, &office, jose, lease, &rent(santos, "45000")).await;
    let wait = beside().join("wait");
    std::fs::write(&wait, "")?;
    let renamed = async {
        while heard().is_empty() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        db::query!("UPDATE contacts SET name = 'Cruz Cafe' WHERE id = {santos}")
            .update()
            .await?;
        assert_eq!(kept(a).await?, (1, 0));
        std::fs::remove_file(&wait)?;
        Ok::<_, laravel::Error>(())
    };
    let (read, renamed) = tokio::join!(async { app.command("facts:read").await }, renamed);
    read.assert_successful();
    renamed?;
    assert_eq!(kept(a).await?, (1, 0));
    app.command("facts:read").await.assert_successful();
    assert_eq!(kept(a).await?, (1, 1));
    assert_eq!(
        heard(),
        [
            "Santos Bakery: Monthly rent: ₱45,000.00",
            "Cruz Cafe: Monthly rent: ₱45,000.00"
        ]
    );
    Ok(())
}

/// More than the model reads at once, each read one time.
#[laravel::test(app = app_with_a_model)]
async fn all_that_wait_are_read_once(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, jose) = (office.pair.a.company, office.jose.id);
    let santos = fixtures::contact(a, "Santos Bakery", None, jose).await?;
    let document = official(a, office.contracts, "Lease", jose).await?;
    let version: Option<Ulid> =
        db::query!("SELECT id FROM versions WHERE document_id = {document}")
            .scalar()
            .await?;
    db::query!(
        "WITH said AS (
             INSERT INTO facts (company_id, id, contact_id, name, kind, text_value, recorded_by, source_version_id, source_page)
             SELECT {a}, new_ulid(), {santos}, 'Unit ' || n, 'text', 'Taken', {jose}, {version}, 1
             FROM generate_series(1, 70) n RETURNING id)
         INSERT INTO fact_sources (company_id, fact_id, version_id, page, added_by)
         SELECT {a}, id, {version}, 1, {jose} FROM said"
    )
    .insert()
    .await?;
    app.command("facts:read").await.assert_successful();
    assert_eq!(kept(a).await?, (70, 70));
    let mut read = heard();
    assert_eq!(read.len(), 70);
    read.sort();
    read.dedup();
    assert_eq!(read.len(), 70);
    app.command("facts:read").await.assert_successful();
    assert_eq!(heard().len(), 70);
    Ok(())
}

/// What one model said is never compared with what another says.
#[laravel::test(app = app_with_a_model)]
async fn another_model_reads_everything_anew(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, jose) = (office.pair.a.company, &office.jose);
    let santos = fixtures::contact(a, "Santos Bakery", None, jose.id).await?;
    let lease = official(a, office.contracts, "Lease", jose.id).await?;
    say(&app, &office, jose, lease, &rent(santos, "45000")).await;
    app.command("facts:read").await.assert_successful();
    let question = "how much is the space";
    assert_eq!(found(&app, &office, jose, question).await.len(), 1);
    std::fs::write(beside().join("model"), "second")?;
    assert!(found(&app, &office, jose, question).await.is_empty());
    app.command("facts:read").await.assert_successful();
    assert_eq!(found(&app, &office, jose, question).await.len(), 1);
    Ok(())
}

/// Row-level security keeps the rows of each company apart, as the app's own
/// login has it, and the list for the command names companies alone.
#[laravel::test]
async fn what_facts_mean_is_the_companys_own(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, b, jose) = (office.pair.a.company, office.pair.b.company, &office.jose);
    let santos = fixtures::contact(a, "Santos Bakery", None, jose.id).await?;
    let lease = official(a, office.contracts, "Lease", jose.id).await?;
    say(&app, &office, jose, lease, &rent(santos, "45000")).await;
    let seen = async |company: Ulid| {
        tenancy::within(company, async |tx| {
            db::query!(tx, "SELECT count(*) FROM fact_meanings")
                .scalar::<i64>()
                .await
        })
        .await
    };
    assert_eq!((seen(a).await?, seen(b).await?), (Some(1), Some(0)));
    let changed = tenancy::within(b, async |tx| {
        db::query!(
            tx,
            "UPDATE fact_meanings SET model = 'x', numbers = '\\x01'"
        )
        .update()
        .await
    })
    .await?;
    assert_eq!(changed, 0);
    let waiting = async |model: &str| {
        db::query!("SELECT c AS id FROM companies_with_facts_to_read({model}) c")
            .select_as::<(Ulid,)>()
            .await
    };
    assert_eq!(waiting("b").await?, [(a,)]);
    db::query!("UPDATE fact_meanings SET model = 'b', numbers = '\\x01'")
        .update()
        .await?;
    assert_eq!(waiting("b").await?, []);
    assert_eq!(
        (waiting("a").await?, waiting("c").await?),
        (vec![(a,)], vec![(a,)])
    );
    Ok(())
}

/// Those that a person cannot read take no place among the five shown, or
/// what is missing would say that they are there.
#[laravel::test]
async fn closed_ones_take_no_place(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, jose, vera) = (office.pair.a.company, &office.jose, &office.vera);
    let santos = fixtures::contact(a, "Santos Bakery", None, jose.id).await?;
    let secret = official(a, office.personnel, "Side letter", jose.id).await?;
    let old = official(a, office.contracts, "Old lease", jose.id).await?;
    let gone = official(a, office.contracts, "Gone lease", jose.id).await?;
    let lease = official(a, office.contracts, "Lease", jose.id).await?;
    // Of those that are as near, the first recorded come first.
    for (document, name) in [(secret, "secret"), (old, "old"), (gone, "gone")] {
        for at in 1..=5 {
            let fact = text(santos, &format!("Rent of {name} {at}"), "5000");
            say(&app, &office, jose, document, &fact).await;
        }
    }
    say(
        &app,
        &office,
        jose,
        lease,
        &text(santos, "Rent of unit", "45000"),
    )
    .await;
    fixtures::grant_person(a, office.contracts, vera.id, "view").await?;
    db::query!(
        "UPDATE version_states SET state = 'withdrawn', reason = 'Wrong' WHERE document_id = {old}"
    )
    .update()
    .await?;
    db::query!("UPDATE documents SET trashed_at = now(), trashed_by = {jose.id} WHERE id = {gone}")
        .update()
        .await?;
    assert_eq!(
        found(&app, &office, vera, "rent").await,
        ["Santos Bakery: Rent of unit 45000"]
    );
    assert_eq!(found(&app, &office, jose, "rent").await.len(), 5);
    Ok(())
}
