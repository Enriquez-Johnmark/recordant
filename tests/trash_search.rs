//! W9.3 (D-065, D-210): searching in Trash, for whoever manages a Folder.
//! Company B is A's look-alike and has the same words in its own Trash.

mod support;

use std::time::{Duration, Instant};

use app::models::User;
use app::testing::fixtures;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::Value;
use support::folders::{Office, in_a, office, refused};
use support::search::{document, says};
use support::trash::{trash_document, trash_version};

async fn sent(app: &Application, office: &Office, person: &User, text: &str) -> TestResponse {
    app.post("/trash")
        .acting_as(person)
        .with_session(in_a(office))
        .header("X-Inertia", "true")
        .form([("text", text)])
        .await
}

/// What is found, as "title" or "title, Version number".
async fn found(app: &Application, office: &Office, person: &User, text: &str) -> Vec<String> {
    let page = sent(app, office, person, text).await;
    page.assert_ok();
    let page = page.assert_inertia();
    page.component("trash/Index");
    let mut names: Vec<String> = page
        .prop("items")
        .and_then(Value::as_array)
        .expect("items")
        .iter()
        .map(|item| {
            let title = item["title"].as_str().expect("a title");
            item["number"]
                .as_i64()
                .map_or_else(|| title.to_owned(), |number| format!("{title}, {number}"))
        })
        .collect();
    names.sort();
    names
}

#[laravel::test]
async fn trash_is_searched_by_details_and_by_every_version(
    app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, &office.pair.both);
    let lease = document(a, office.contracts, "Lease of Unit 9", maria.id).await?;
    says(a, lease, maria.id, ("withdrawn", &["earnest money"])).await?;
    says(a, lease, maria.id, ("official", &["rent", "is due"])).await?;
    trash_document(a, lease, maria.id).await?;
    // In use, but for one Version of it.
    let permit = document(a, office.contracts, "Permit of Unit 9", maria.id).await?;
    says(a, permit, maria.id, ("official", &["rent", "earnest"])).await?;
    let old = says(a, permit, maria.id, ("draft", &["money and rent"])).await?;
    trash_version(a, old, maria.id).await?;
    let kept = document(a, office.contracts, "Kept lease of Unit 9", maria.id).await?;
    says(a, kept, maria.id, ("official", &["earnest money, rent"])).await?;

    let both = &["Lease of Unit 9", "Permit of Unit 9, 2"][..];
    let (lease, permit) = (&both[..1], &both[1..]);
    for (text, names) in [
        ("lease", lease),
        ("unit 9", both),
        ("earnest money", lease),
        // The details have one of them, and one of its Versions the other.
        ("unit money", both),
        ("permit money", permit),
        // Two Versions have one each, and neither has both.
        ("earnest due", &[]),
        // What the Version that stayed says is not in Trash.
        ("permit earnest", &[]),
        // The name of its Document type.
        ("supporting rent", both),
        ("gneiss", &[]),
        ("\u{201c}money and rent\u{201d}", permit),
    ] {
        assert_eq!(found(&app, &office, maria, text).await, names, "{text}");
    }
    // Asked for nothing, it is the page itself.
    for nothing in ["", "  ", "- /", "\u{201c}\u{201d}"] {
        assert_eq!(found(&app, &office, maria, nothing).await, both);
    }
    // The words stay in the box.
    let page = sent(&app, &office, maria, "gneiss").await.assert_inertia();
    assert_eq!(page.prop("sought"), Some(&"gneiss".into()));
    let page = sent(&app, &office, maria, " ").await.assert_inertia();
    assert_eq!(page.prop("sought"), Some(&Value::Null));
    Ok(())
}

#[laravel::test]
async fn only_folders_the_person_manages_are_searched(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, b) = (office.pair.a.company, office.pair.b.company);
    let (maria, jose) = (&office.pair.both, &office.jose);
    for (company, folder, title) in [
        (a, office.contracts, "Rent of the office"),
        (a, office.payroll, "Rent of the payroll office"),
        (a, office.personnel, "Rent of a closed office"),
        (b, office.pair.b.folders[1], "Rent of company B"),
    ] {
        let id = document(company, folder, title, maria.id).await?;
        says(company, id, maria.id, ("official", &["quintessence"])).await?;
        trash_document(company, id, maria.id).await?;
    }
    // Jose contributes to Contracts: a Draft of his there is his to restore,
    // and still is not found.
    let open = document(a, office.contracts, "Rent, a Draft", maria.id).await?;
    says(a, open, maria.id, ("official", &["x"])).await?;
    let his = says(a, open, jose.id, ("draft", &["quintessence"])).await?;
    trash_version(a, his, jose.id).await?;

    for text in ["rent", "quintessence"] {
        // An admin manages every Folder but a Confidential one.
        assert_eq!(
            found(&app, &office, maria, text).await,
            [
                "Rent of the office",
                "Rent of the payroll office",
                "Rent, a Draft, 2"
            ],
            "{text}"
        );
        assert_eq!(
            found(&app, &office, jose, text).await,
            ["Rent of a closed office", "Rent of the payroll office"],
            "{text}"
        );
    }
    Ok(())
}

/// D-065: Search Trash is for whoever manages. The page itself is for
/// everyone, and does not offer them the search.
#[laravel::test]
async fn it_is_refused_without_manage(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    for person in [&office.pia, &office.vera] {
        sent(&app, &office, person, "rent").await.assert_forbidden();
        // Refused before it says whether there is anything to look for.
        sent(&app, &office, person, "").await.assert_forbidden();
    }
    let refusals = refused("folder:manage").await?;
    assert_eq!(refusals.len(), 4);
    assert_eq!(refusals[0], (Some(office.pia.id), Some(a)));

    let offered = async |person: &User| {
        let page = app
            .get("/trash")
            .acting_as(person)
            .with_session(in_a(&office))
            .await;
        page.assert_ok();
        page.assert_inertia().prop("can_search").cloned()
    };
    assert_eq!(offered(&office.pia).await, Some(false.into()));
    assert_eq!(offered(&office.jose).await, Some(true.into()));
    fixtures::grant_person(a, office.general, office.pia.id, "manage").await?;
    assert_eq!(offered(&office.pia).await, Some(true.into()));
    sent(&app, &office, &office.pia, "rent").await.assert_ok();
    Ok(())
}

/// D-056, D-206: what is closed to someone gives the very page a word that is
/// nowhere gives, and no sooner.
#[laravel::test]
async fn a_closed_word_in_trash_looks_like_one_that_is_nowhere(
    app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, office.pair.both.id);
    let id = document(a, office.contracts, "Quintessence", maria).await?;
    says(a, id, maria, ("official", &["quintessence"])).await?;
    trash_document(a, id, maria).await?;

    let gets = async |word: &str| {
        let began = Instant::now();
        let page = sent(&app, &office, &office.jose, word).await;
        page.assert_ok();
        assert!(began.elapsed() >= Duration::from_millis(250));
        assert!(page.text().contains(word));
        page.text().replace(word, "the word")
    };
    assert_eq!(gets("quintessence").await, gets("zzyzxzzyzxzz").await);
    Ok(())
}
