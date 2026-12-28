//! W14.8 (D-216): what is suggested while someone types in the Search box:
//! the titles of Documents that person can open. A word that is only in
//! something closed gives what a word that is nowhere gives (D-056), and
//! what is typed is kept nowhere (D-067).

mod support;

use std::time::{Duration, Instant};

use app::models::User;
use app::testing::fixtures;
use laravel::db;
use laravel::str::Ulid;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::folders::{Office, in_a, office};
use support::logs::Logs;
use support::search::{document, says};
use support::trash::trash_document;

/// What is suggested to `user` in company A for `text`.
async fn suggested(app: &Application, office: &Office, user: &User, text: &str) -> Value {
    let answer = app
        .post("/search/suggestions")
        .acting_as(user)
        .with_session(in_a(office))
        .json(json!({ "text": text }))
        .await;
    answer.assert_ok();
    serde_json::from_str(&answer.text()).expect("JSON")
}

/// Their titles, in order.
async fn titles(app: &Application, office: &Office, user: &User, text: &str) -> Vec<String> {
    let found = suggested(app, office, user, text).await;
    let list = found.as_array().expect("a list").iter();
    list.map(|one| one["title"].as_str().expect("a title").to_owned())
        .collect()
}

async fn dated(document: Ulid, day: &str) -> laravel::Result<()> {
    db::query!("UPDATE documents SET document_date = {day}::date WHERE id = {document}")
        .update()
        .await?;
    Ok(())
}

#[laravel::test]
async fn titles_are_suggested_while_someone_types(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, maria, contracts) = (office.pair.a.company, &office.pair.both, office.contracts);
    let mut ids = Vec::new();
    for (title, day) in [
        ("Meralco bill, Parañaque", "2026-03-01"),
        ("Bill of Meralco, Makati", "2026-05-01"),
        ("Meralco deposit", "2026-02-01"),
        ("Permit of the Makati office", "2026-04-01"),
    ] {
        let id = document(a, contracts, title, maria.id).await?;
        dated(id, day).await?;
        ids.push(id);
    }
    // In what a file says, or another detail, and in no title.
    let other = document(a, contracts, "Scan 12", maria.id).await?;
    says(a, other, maria.id, ("official", &["Meralco meter"])).await?;
    db::query!("UPDATE documents SET reference = 'Meralco-77' WHERE id = {other}")
        .update()
        .await?;
    // Two letters are too few, also where they are whole words.
    document(a, contracts, "Letter to me", maria.id).await?;
    document(a, contracts, "Plan M E", maria.id).await?;
    let gone = document(a, contracts, "Meralco, old", maria.id).await?;
    trash_document(a, gone, maria.id).await?;

    // Those that begin with it first, then the newest.
    let all = [
        "Meralco bill, Parañaque",
        "Meralco deposit",
        "Bill of Meralco, Makati",
    ];
    for typed in ["mer", "MERALCO", " Mérál"] {
        assert_eq!(titles(&app, &office, maria, typed).await, all, "{typed}");
    }
    assert_eq!(
        titles(&app, &office, maria, "paranaque meralco").await,
        ["Meralco bill, Parañaque"]
    );
    for typed in ["", "me", "m e", "...", "meralco permit", "meter"] {
        let none: [&str; 0] = [];
        assert_eq!(titles(&app, &office, maria, typed).await, none, "{typed}");
    }
    let found = suggested(&app, &office, maria, "deposit").await;
    let deposit = ids[2];
    let type_name: Option<String> = db::query!(
        "SELECT t.name FROM documents d JOIN document_types t ON t.id = d.document_type_id WHERE d.id = {deposit}"
    )
    .scalar()
    .await?;
    assert_eq!(
        found,
        json!([{ "id": deposit, "title": "Meralco deposit", "type_name": type_name, "folder": "Contracts" }])
    );

    for n in 0..8 {
        document(a, contracts, &format!("Water bill {n}"), maria.id).await?;
    }
    assert_eq!(titles(&app, &office, maria, "water").await.len(), 6);
    Ok(())
}

/// The criterion: a word only in a Folder the person can't open is never
/// suggested, nor one of the other company.
#[laravel::test]
async fn nothing_closed_is_suggested(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, maria, jose) = (office.pair.a.company, &office.pair.both, &office.jose);
    let b = office.pair.b.company;
    document(a, office.personnel, "Dismissal of Ana Reyes", jose.id).await?;
    document(b, office.pair.b.folders[1], "Merger with Santos", maria.id).await?;
    document(a, office.contracts, "Lease with Santos", maria.id).await?;

    let nowhere = suggested(&app, &office, maria, "zzzzzz").await;
    assert_eq!(nowhere, json!([]));
    for typed in ["dismissal", "Dismissal of Ana Reyes", "merger", "dis"] {
        assert_eq!(
            suggested(&app, &office, maria, typed).await,
            nowhere,
            "{typed}"
        );
    }
    assert_eq!(
        titles(&app, &office, jose, "dis").await,
        ["Dismissal of Ana Reyes"]
    );
    assert_eq!(
        titles(&app, &office, maria, "santos").await,
        ["Lease with Santos"]
    );
    // A Folder that opens and closes for someone, from one letter to the next.
    fixtures::grant_person(a, office.personnel, office.vera.id, "view").await?;
    assert_eq!(
        titles(&app, &office, &office.vera, "dismissal").await.len(),
        1
    );
    db::query!("DELETE FROM folder_grants WHERE folder_id = {office.personnel} AND user_id = {office.vera.id}")
        .delete()
        .await?;
    assert_eq!(
        suggested(&app, &office, &office.vera, "dismissal").await,
        nowhere
    );
    Ok(())
}

/// In no table (tests/search_page.rs) and no log, counted as no search, and as slow for one word as for another
/// (D-206).
#[laravel::test]
async fn what_was_typed_leaves_no_trace(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, &office.pair.both);
    let logs = Logs::start();
    let began = Instant::now();
    let answer = app
        .post("/search/suggestions")
        .acting_as(maria)
        .with_session(in_a(&office))
        .json(json!({ "text": "quisquilian" }))
        .await;
    assert!(began.elapsed() >= Duration::from_millis(250));
    answer.assert_ok();
    assert!(!logs.text().contains("quisquilian"));
    let counted: Option<i64> =
        db::query!("SELECT count(*) FROM search_counts WHERE company_id = {a}")
            .scalar()
            .await?;
    assert_eq!(counted, Some(0), "it is no search yet");
    Ok(())
}
