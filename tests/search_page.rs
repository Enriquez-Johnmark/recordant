//! The Search page (W4.6, D-204): a search is sent as a form, answered on
//! the page itself, and what was typed stays nowhere (D-067). What it finds
//! is in `tests/search.rs`.

mod support;

use std::time::{Duration, Instant};

use app::search::rest_of_the_step;
use app::testing::fixtures;
use laravel::db;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::Value;
use support::folders::{Office, in_a, office};
use support::search::{document, says};

/// The page after a search, and its props.
async fn search(
    app: &Application,
    office: &Office,
    form: &[(&str, &str)],
) -> (TestResponse, Value) {
    let page = app
        .post("/search")
        .acting_as(&office.pia)
        .with_session(in_a(office))
        .form(form)
        .await;
    page.assert_ok();
    let prop = |name: &str| {
        page.assert_inertia()
            .prop(name)
            .cloned()
            .unwrap_or(Value::Null)
    };
    let found = json!({ "answer": prop("answer"), "contact": prop("contact") });
    (page, found)
}

#[laravel::test]
async fn a_search_is_answered_on_its_page(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, office.pair.both.id);
    let lease = document(a, office.contracts, "Lease of Unit 9", maria).await?;
    says(
        a,
        lease,
        maria,
        ("official", &["Nothing here", "<b>Rent</b> is due monthly"]),
    )
    .await?;
    let payroll = document(a, office.payroll, "Rent of the payroll office", maria).await?;

    // Before anything was asked: what the filters offer, and no answer.
    let page = app
        .get("/search")
        .acting_as(&office.pia)
        .with_session(in_a(&office))
        .await;
    page.assert_ok();
    let start = page.assert_inertia();
    assert_eq!(start.prop("answer"), Some(&Value::Null));
    assert_eq!(
        start.prop("folders"),
        Some(&json!([
            { "id": office.contracts, "name": "Contracts" },
            { "id": office.general, "name": "General" },
        ]))
    );

    let (_, found) = search(&app, &office, &[("text", "rent due")]).await;
    let answer = &found["answer"];
    assert_eq!(
        (
            &answer["total"],
            &answer["documents"][0]["id"],
            &answer["documents"][0]["snippet"]
        ),
        (
            &json!(1),
            &json!(lease),
            // Parts of text, for the browser to mark: never markup.
            &json!({
                "version": 1, "state": "official", "page": 2, "more_before": false, "more_after": false,
                "parts": [
                    { "text": "<b>", "found": false }, { "text": "Rent", "found": true },
                    { "text": "</b> is ", "found": false }, { "text": "due", "found": true },
                    { "text": " monthly", "found": false },
                ],
            })
        )
    );
    assert_eq!(answer["documents"][0]["folder"], json!("Contracts"));
    assert_eq!(answer["asked"]["text"], json!("rent due"));
    assert_eq!(
        answer["folders"],
        json!([{ "id": office.contracts, "name": "Contracts", "documents": 1 }])
    );

    // Nothing of what she cannot open, by its words or by its Folder.
    let (hidden, found) = search(
        &app,
        &office,
        &[("text", "payroll"), ("folder", &office.payroll.to_string())],
    )
    .await;
    assert_eq!(
        (&found["answer"]["total"], &found["answer"]["folders"]),
        (&json!(0), &json!([]))
    );
    for closed in ["Payroll", "Rent of", &payroll.to_string()] {
        assert!(!hidden.text().contains(closed), "{closed}");
    }
    Ok(())
}

/// W9.3 (D-210): the switch for older Versions is offered to whoever
/// contributes to a Folder, and does nothing for anyone else.
#[laravel::test]
async fn older_versions_are_for_those_who_contribute(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, office.pair.both.id);
    fixtures::grant_person(a, office.contracts, office.vera.id, "view").await?;
    let lease = document(a, office.contracts, "Lease of Unit 9", maria).await?;
    says(a, lease, maria, ("withdrawn", &["earnest money"])).await?;
    for (person, offered, total) in [(&office.pia, true, 1), (&office.vera, false, 0)] {
        for (sent, total) in [("yes", total), ("no", 0), ("", 0)] {
            let page = app
                .post("/search")
                .acting_as(person)
                .with_session(in_a(&office))
                .form([("text", "earnest"), ("history", sent)])
                .await;
            page.assert_ok();
            let page = page.assert_inertia();
            assert_eq!(page.prop("history"), Some(&json!(offered)));
            let answer = page.prop("answer").expect("an answer");
            assert_eq!(answer["total"], json!(total), "{sent}");
            if total > 0 {
                let snippet = &answer["documents"][0]["snippet"];
                assert_eq!(snippet["state"], json!("withdrawn"));
                assert_eq!(snippet["version"], json!(1));
            }
        }
    }
    Ok(())
}

/// D-056, D-206: a word that is only in what someone cannot open gives the
/// very page a word that is nowhere gives, and no sooner or later.
#[laravel::test]
async fn a_closed_word_gives_the_page_of_a_word_that_is_nowhere(
    app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let (a, b) = (office.pair.a.company, office.pair.b.company);
    let maria = office.pair.both.id;
    for (company, folder) in [
        (a, office.payroll),
        (a, office.personnel),
        (b, office.pair.b.folders[0]),
    ] {
        let id = document(company, folder, "Quintessence", maria).await?;
        says(company, id, maria, ("official", &["quintessence"])).await?;
    }
    // As the browser gets it: everything the page is made of, and its size.
    let gets = async |word: &str| {
        let began = Instant::now();
        let page = app
            .post("/search")
            .acting_as(&office.pia)
            .with_session(in_a(&office))
            .header("X-Inertia", "true")
            .form([("text", word)])
            .await;
        page.assert_ok();
        let took = began.elapsed();
        assert!(took >= Duration::from_millis(250), "{took:?}");
        assert!(page.text().contains(word));
        page.text().replace(word, "the word")
    };
    assert_eq!(gets("quintessence").await, gets("zzyzxzzyzxzz").await);
    Ok(())
}

#[test]
fn an_answer_leaves_at_whole_steps() {
    for (took, wait) in [
        (0, 250),
        (1, 249),
        (249, 1),
        (250, 250),
        (260, 240),
        (1400, 100),
    ] {
        assert_eq!(
            rest_of_the_step(Duration::from_millis(took)),
            Duration::from_millis(wait),
            "{took}"
        );
    }
}

#[laravel::test]
async fn a_value_that_does_not_fit_is_passed_over(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, office.pair.both.id);
    document(a, office.contracts, "Limestone", maria).await?;
    let theirs = fixtures::contact(office.pair.b.company, "Their client", None, maria).await?;
    let ours = fixtures::contact(a, "Our client", None, maria).await?;
    let total = async |form: &[(&str, &str)]| {
        let mut all = vec![("text", "limestone")];
        all.extend(form);
        let (_, found) = search(&app, &office, &all).await;
        (found["answer"]["total"].clone(), found["contact"].clone())
    };
    for (name, value) in [
        ("type", "nonsense"),
        ("folder", "nonsense"),
        ("dated_from", "yesterday"),
        ("dated_to", "0001-01-01"),
        ("amount_from", "NaN"),
        ("amount_to", "1e400"),
        ("currency", "XXX"),
        ("status", "secret"),
        ("sort", "random()"),
        ("page", "99999999999999999999"),
        ("page", "-1"),
        ("as_typed", "maybe"),
        // As if it had not been asked for: nothing says it is someone's.
        ("contact", &theirs.to_string()),
        ("project", &theirs.to_string()),
    ] {
        assert_eq!(
            total(&[(name, value)]).await,
            (json!(1), json!(null)),
            "{name}"
        );
    }
    // What does fit is what is asked for.
    for (name, values) in [
        ("sort", ["best", "newest", "oldest", "title"]),
        (
            "status",
            ["official", "no_official", "waiting_draft", "expired"],
        ),
    ] {
        for value in values {
            let form = [("text", "limestone"), (name, value)];
            let (_, found) = search(&app, &office, &form).await;
            assert_eq!(found["answer"]["asked"][name], value);
        }
    }
    assert_eq!(
        total(&[("contact", &ours.to_string())]).await,
        (json!(0), json!("Our client"))
    );
    Ok(())
}

/// D-067: a search is kept in no table, the session's among them, whether it
/// was answered or refused.
#[laravel::test]
async fn what_was_typed_is_kept_nowhere(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let word = "kalamansi";
    search(&app, &office, &[("text", word)]).await;
    let refused = app
        .post("/search")
        .acting_as(&office.pia)
        .with_session(in_a(&office))
        .from("/search")
        .form([("text", word), ("text[more]", word), ("page[a]", word)])
        .await;
    refused.assert_session_missing("_old_input.text");
    // And while it is being typed (W14.8).
    app.post("/search/suggestions")
        .acting_as(&office.pia)
        .with_session(in_a(&office))
        .json(json!({ "text": word }))
        .await
        .assert_ok();
    let tables: Vec<(String, Option<bool>)> = db::query!(
        "SELECT c.relname::text,
                query_to_xml(format('SELECT 1 FROM %I t WHERE t::text ILIKE %L LIMIT 1', c.relname, '%' || {word} || '%'), true, true, '')::text LIKE '%<row%'
         FROM pg_class c WHERE c.relkind = 'r' AND c.relnamespace = 'public'::regnamespace"
    )
    .select_as()
    .await?;
    assert!(tables.len() > 30);
    let holding: Vec<_> = tables
        .iter()
        .filter(|(_, holds)| *holds != Some(false))
        .collect();
    assert!(holding.is_empty(), "{holding:?}");
    Ok(())
}
