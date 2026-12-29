//! The model that says what texts mean (W14.18, D-246): the real one, in its
//! container (`scripts/meaning.sh model`, then `start`). With it the app finds
//! the right Fact for our questions (`scripts/meaning/questions.json`, R26)
//! as often as was agreed, and it reaches nothing but the socket it answers
//! through. What we do with its answers is in `tests/fact_search.rs`.

mod support;

use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::process::Command;
use std::time::Duration;

use app::fact_search::{self, Within};
use app::meaning::{self, Meaning, likeness};
use app::testing::fixtures;
use app::{access, details};
use laravel::db;
use laravel::str::{self, Ulid};
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::folders::{Office, office};

const SOCKET: &str = "/tmp/recordant-meaning/socket/meaning.sock";

/// Whether it answers. Where it must (`REQUIRE_MEANING=1`), a missing one
/// fails the test instead of passing it over.
fn model_ready() -> bool {
    let ready = UnixStream::connect(SOCKET).is_ok();
    if !ready {
        assert!(
            std::env::var_os("REQUIRE_MEANING").is_none(),
            "REQUIRE_MEANING is set, but no model answers: scripts/meaning.sh start"
        );
        eprintln!("Skipped: no model of meanings answers (scripts/meaning.sh start).");
    }
    ready
}

fn app_with_the_model() -> Application {
    app::testing::configure()
        .with_env("MEANING_SOCKET", SOCKET)
        .create()
}

fn settings() -> Meaning {
    Meaning {
        socket: Some(SOCKET.into()),
    }
}

/// A Fact of our questions: what it is about, its name and what it says.
type Said = (String, String, String);

fn string(value: &Value) -> String {
    value.as_str().expect("text").to_owned()
}

/// Every Fact in `data`, as `scripts/meaning/benchmark.py` has them.
fn facts(data: &Value) -> Vec<Said> {
    let said = |record: &str, facts: &Value| -> Vec<Said> {
        let facts = facts.as_object().expect("Facts");
        let one =
            |(name, value): (&String, &Value)| (record.to_owned(), name.clone(), string(value));
        facts.iter().map(one).collect()
    };
    let records = data["records"].as_object().expect("records");
    let mut all: Vec<Said> = records
        .iter()
        .flat_map(|(record, facts)| said(record, facts))
        .collect();
    let others = &data["others"];
    for name in others["names"].as_array().expect("names") {
        for kind in others["kinds"].as_array().expect("kinds") {
            let record = format!("{} {}", string(name), string(kind));
            all.extend(said(&record, &others["facts"]));
        }
    }
    all
}

/// Record them all, each about the Contact of that name.
async fn record(office: &Office, all: &[Said]) -> laravel::Result<()> {
    let (a, jose) = (office.pair.a.company, office.jose.id);
    let document = fixtures::document(a, "What we know", jose).await?;
    fixtures::file(a, document, office.contracts).await?;
    let version = fixtures::version(a, document, jose).await?;
    fixtures::state(a, version, "official").await?;
    let mut contact: Option<(String, Ulid)> = None;
    for (record, name, value) in all {
        let id = match &contact {
            Some((of, id)) if of == record => *id,
            _ => fixtures::contact(a, record, None, jose).await?,
        };
        contact = Some((record.clone(), id));
        let fact = str::ulid();
        db::query!(
            "INSERT INTO facts (company_id, id, contact_id, name, kind, text_value, recorded_by, source_version_id, source_page)
             VALUES ({a}, {fact}, {id}, {name}, 'text', {value}, {jose}, {version}, 1)"
        )
        .insert()
        .await?;
        db::query!(
            "INSERT INTO fact_sources (company_id, fact_id, version_id, page, added_by)
             VALUES ({a}, {fact}, {version}, 1, {jose})"
        )
        .insert()
        .await?;
    }
    Ok(())
}

/// The first criterion (D-246): of our questions in English, Filipino and
/// both at once, at least 80 % bring the right Fact first, and 95 % among the
/// five shown. What asks for no Fact mostly brings none.
#[laravel::test(app = app_with_the_model)]
async fn our_questions_find_the_right_fact_at_the_agreed_rate(
    app: Application,
) -> laravel::Result<()> {
    if !model_ready() {
        return Ok(());
    }
    let office = office().await?;
    let data: Value = serde_json::from_str(include_str!("../scripts/meaning/questions.json"))?;
    record(&office, &facts(&data)).await?;
    app.command("facts:read").await.assert_successful();

    let find = async |text: &str| {
        let question = fact_search::understood(&settings(), text).await;
        let within = Within {
            on: details::today()?,
            about: None,
        };
        let found = access::within(office.pair.a.company, office.pia.id, async |tx, gate| {
            fact_search::find(tx, gate, &question, within).await
        })
        .await?;
        let shown = serde_json::to_value(found)?["facts"].clone();
        let shown = shown.as_array().cloned().unwrap_or_default();
        Ok::<_, laravel::Error>(
            shown
                .iter()
                .map(|fact| (string(&fact["about"]["name"]), string(&fact["name"])))
                .collect::<Vec<_>>(),
        )
    };
    let questions = data["questions"].as_array().expect("questions");
    let (mut first, mut shown, mut missed) = (0, 0, Vec::new());
    for one in questions {
        let (text, right) = (string(&one[1]), (string(&one[2]), string(&one[3])));
        let found = find(&text).await?;
        first += usize::from(found.first() == Some(&right));
        if found.contains(&right) {
            shown += 1;
        } else {
            missed.push(text);
        }
    }
    let mut quiet = 0;
    let elsewhere = data["elsewhere"].as_array().expect("other questions");
    for text in elsewhere {
        quiet += usize::from(find(&string(text)).await?.is_empty());
    }
    let share = |part: usize, whole: usize| 100 * part / whole;
    let (first, shown) = (share(first, questions.len()), share(shown, questions.len()));
    let quiet = share(quiet, elsewhere.len());
    println!("first {first} %, shown {shown} %, quiet {quiet} %; missed: {missed:?}");
    assert!(first >= 80, "the right one first in {first} %");
    assert!(shown >= 95, "the right one shown in {shown} %");
    assert!(
        quiet >= 50,
        "nothing shown for {quiet} % of what asks for none"
    );
    Ok(())
}

#[tokio::test]
async fn it_reads_what_it_is_given_and_nothing_else() {
    if !model_ready() {
        return;
    }
    let ask = async |texts: &[&str]| {
        let texts: Vec<String> = texts.iter().map(|text| (*text).to_owned()).collect();
        meaning::of(&settings(), &texts, Duration::from_secs(20)).await
    };
    let rent = "Santos Bakery: Monthly rent: ₱45,000.00";
    let engine = "Delivery truck NCR 4521: Engine number: 4JJ1-889203";
    let read = ask(&[rent, "magkano ang upa ng Santos Bakery", engine, rent])
        .await
        .expect("an answer")
        .expect("a model");
    assert!(read.model.starts_with("bge-m3-"), "{}", read.model);
    assert!(read.numbers.iter().all(|row| row.len() == 1024));
    let like = |one: usize, other: usize| likeness(&read.numbers[one], &read.numbers[other]);
    let (right, wrong) = (like(1, 0), like(1, 2));
    assert!(right > 0.6 && wrong < 0.4, "{right} {wrong}");
    // The others in one question change nothing.
    assert_eq!(read.numbers[0], read.numbers[3]);
    let alone = ask(&[rent]).await.expect("an answer").expect("a model");
    assert_eq!(alone.numbers[0], read.numbers[0]);
    assert_eq!(
        ask(&[])
            .await
            .expect("an answer")
            .expect("a model")
            .numbers
            .len(),
        0
    );
    // One far longer than a Fact, and no words at all.
    let long = "upa ".repeat(20_000);
    assert_eq!(
        ask(&[&long, "", "\u{0}"])
            .await
            .expect("an answer")
            .expect("a model")
            .numbers
            .len(),
        3
    );

    // It hangs up on what is no question, and goes on answering.
    let many = json!({ "texts": vec!["a"; meaning::AT_ONCE + 1] }).to_string();
    for wrong in [
        "",
        "junk",
        "{}",
        "[]",
        "null",
        r#"{"texts": "a"}"#,
        r#"{"texts": [1]}"#,
        &many,
    ] {
        let mut model = UnixStream::connect(SOCKET).expect("the model");
        model
            .write_all(format!("{wrong}\n").as_bytes())
            .expect("sent");
        let mut answer = Vec::new();
        model.read_to_end(&mut answer).expect("an end");
        assert!(answer.is_empty(), "{wrong}");
    }
    assert!(ask(&["Monthly rent"]).await.is_ok());
}

/// The second criterion: what people ask and what Facts say stays here. The
/// container has no network, and no way to anything of the server.
#[test]
fn it_reaches_nothing() {
    if !model_ready() {
        return;
    }
    let engine = std::env::var("TOOLS_ENGINE").unwrap_or_else(|_| "docker".to_owned());
    let run = |arguments: &[&str]| {
        let done = Command::new(&engine)
            .args(arguments)
            .output()
            .expect("the engine");
        (
            done.status.success(),
            String::from_utf8_lossy(&done.stdout).into_owned(),
        )
    };
    let tries = |script: &str| {
        run(&[
            "exec",
            "recordant-meaning",
            "/meaning/python/bin/python",
            "-c",
            script,
        ])
    };
    // The way of asking works, so that a refusal below is one.
    assert_eq!(tries("print('here')"), (true, "here\n".to_owned()));
    let (_, network) = run(&[
        "inspect",
        "--format",
        "{{.HostConfig.NetworkMode}}",
        "recordant-meaning",
    ]);
    assert_eq!(network.trim(), "none");
    for script in [
        "import socket; socket.create_connection(('1.1.1.1', 443), 5)",
        "import socket; socket.getaddrinfo('huggingface.co', 443)",
        "open('/model/model.onnx', 'ab')",
        "open('/meaning/serve.py', 'a')",
    ] {
        assert!(!tries(script).0, "{script}");
    }
    let (_, cards) = tries("import socket; print([name for _, name in socket.if_nameindex()])");
    assert!(!cards.contains("eth"), "{cards}");
}
