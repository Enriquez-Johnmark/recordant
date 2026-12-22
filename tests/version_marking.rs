//! W2.2 (D-150, D-037, F2.3): marking a Version Official and withdrawing
//! the Official, through the app's routes. Only Manage on the Document's
//! Folder may (403 with less, 404 without View or for another company's
//! Version); a withdrawal needs a reason; each Version changed gets its
//! Activity log entry with its number, old and new state, the note and the
//! reason; and the entries are read by Folder level (D-151).

mod support;

use app::activity;
use app::http::handlers::versions::REASON_NEEDED;
use app::testing::fixtures;
use app::versions::{ALREADY_OFFICIAL, ONLY_THE_OFFICIAL};
use laravel::db;
use laravel::str::Ulid;
use laravel::testing::prelude::*;
use serde_json::json;
use support::folders::{Office, in_a, logged, office, refused};

/// The filed Lease contract's Versions in Contracts: 1 Official, 2 a Draft.
fn lease(office: &Office) -> (Ulid, Ulid) {
    let versions = &office.pair.a.versions;
    (versions[versions.len() - 2], versions[versions.len() - 1])
}

/// The Lease contract itself.
fn lease_of(office: &Office) -> Ulid {
    let documents = &office.pair.a.documents;
    documents[documents.len() - 1]
}

/// The state of each of the Lease contract's Versions, by number.
async fn states(office: &Office) -> laravel::Result<Vec<(i32, String)>> {
    let (first, _) = lease(office);
    let rows = db::query!(
        "SELECT v.number, s.state FROM version_states s
         JOIN versions v ON v.company_id = s.company_id AND v.id = s.version_id
         WHERE s.document_id = (SELECT document_id FROM versions WHERE id = {first})
         ORDER BY v.number"
    )
    .select()
    .await?;
    rows.iter()
        .map(|row| Ok((row.try_get("number")?, row.try_get("state")?)))
        .collect()
}

fn listed(pairs: &[(i32, &str)]) -> Vec<(i32, String)> {
    pairs
        .iter()
        .map(|(number, state)| (*number, (*state).to_owned()))
        .collect()
}

/// Every Version entry of company A, as (action, Version, actor).
async fn version_entries(office: &Office) -> laravel::Result<Vec<(String, Ulid, i64)>> {
    let mut found = Vec::new();
    for action in [
        "version.marked_official",
        "version.superseded",
        "version.withdrawn",
    ] {
        for (subject, actor, _) in logged(office.pair.a.company, action).await? {
            found.push((action.to_owned(), subject, actor));
        }
    }
    Ok(found)
}

#[laravel::test]
async fn a_manager_marks_official_withdraws_and_restores(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let (v1, v2) = lease(&office);
    // Pia manages Contracts by a grant of her own.
    fixtures::grant_person(a, office.contracts, office.pia.id, "manage").await?;

    // Version 2 becomes the Official one; Version 1 is Superseded.
    app.post(format!("/versions/{v2}/official"))
        .acting_as(&office.pia)
        .with_session(in_a(&office))
        .form([("note", "  Signed copy received  ")])
        .await
        .assert_redirect_to(format!("/documents/{}", lease_of(&office)));
    assert_eq!(
        states(&office).await?,
        listed(&[(1, "superseded"), (2, "official")])
    );
    assert_eq!(
        logged(a, "version.superseded").await?,
        vec![(
            v1,
            office.pia.id,
            json!({ "number": 1, "old": "official", "new": "superseded", "by": 2 })
        )]
    );
    assert_eq!(
        logged(a, "version.marked_official").await?,
        vec![(
            v2,
            office.pia.id,
            json!({ "number": 2, "old": "draft", "new": "official", "note": "Signed copy received" })
        )]
    );

    // Withdrawn with a reason, the Document has no Official.
    app.post(format!("/versions/{v2}/withdraw"))
        .acting_as(&office.pia)
        .with_session(in_a(&office))
        .form([("reason", "Signed by the wrong party"), ("note", "")])
        .await
        .assert_redirect_to(format!("/documents/{}", lease_of(&office)));
    assert_eq!(
        states(&office).await?,
        listed(&[(1, "superseded"), (2, "withdrawn")])
    );
    assert_eq!(
        logged(a, "version.withdrawn").await?,
        vec![(
            v2,
            office.pia.id,
            json!({
                "number": 2,
                "old": "official",
                "new": "withdrawn",
                "reason": "Signed by the wrong party",
                "note": null
            })
        )]
    );

    // Version 1 is restored, then Version 2 too: each restore names the
    // state it came from, and the second supersedes the first.
    for version in [v1, v2] {
        app.post(format!("/versions/{version}/official"))
            .acting_as(&office.pia)
            .with_session(in_a(&office))
            .await
            .assert_redirect();
    }
    assert_eq!(
        states(&office).await?,
        listed(&[(1, "superseded"), (2, "official")])
    );
    let reason: Option<Option<String>> =
        db::query!("SELECT reason FROM version_states WHERE version_id = {v2}")
            .scalar()
            .await?;
    assert_eq!(reason.flatten(), None);
    let restores: Vec<_> = logged(a, "version.marked_official")
        .await?
        .into_iter()
        .skip(1)
        .map(|(subject, _, payload)| (subject, payload["old"].clone()))
        .collect();
    assert_eq!(
        restores,
        vec![(v1, json!("superseded")), (v2, json!("withdrawn"))]
    );
    assert_eq!(logged(a, "version.superseded").await?.len(), 2);
    Ok(())
}

#[laravel::test]
async fn only_manage_on_the_folder_marks_or_withdraws(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let (v1, v2) = lease(&office);
    let before = states(&office).await?;

    // Jose contributes to Contracts: 403, and logged as a refusal.
    app.post(format!("/versions/{v2}/official"))
        .acting_as(&office.jose)
        .with_session(in_a(&office))
        .await
        .assert_forbidden();
    app.post(format!("/versions/{v1}/withdraw"))
        .acting_as(&office.jose)
        .with_session(in_a(&office))
        .form([("reason", "Signed in error")])
        .await
        .assert_forbidden();
    assert_eq!(
        refused("folder:manage").await?,
        vec![(Some(office.jose.id), Some(a)); 2]
    );
    // Vera cannot open Contracts: to her the Version does not exist.
    app.post(format!("/versions/{v2}/official"))
        .acting_as(&office.vera)
        .with_session(in_a(&office))
        .await
        .assert_not_found();
    // Maria, an admin in both companies, gets a 404 for company B's
    // Versions, and for an Inbox item's, which no one marks before filing.
    let inbox_item = office.pair.a.versions[0];
    for version in office.pair.b.versions.iter().copied().chain([inbox_item]) {
        app.post(format!("/versions/{version}/official"))
            .acting_as(&office.pair.both)
            .with_session(in_a(&office))
            .await
            .assert_not_found();
        app.post(format!("/versions/{version}/withdraw"))
            .acting_as(&office.pair.both)
            .with_session(in_a(&office))
            .form([("reason", "Signed in error")])
            .await
            .assert_not_found();
    }

    assert_eq!(states(&office).await?, before);
    assert_eq!(version_entries(&office).await?, vec![]);
    Ok(())
}

#[laravel::test]
async fn a_move_the_rules_refuse_is_a_form_error(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (v1, v2) = lease(&office);
    let maria = &office.pair.both;
    let before = states(&office).await?;

    app.post(format!("/versions/{v1}/official"))
        .acting_as(maria)
        .with_session(in_a(&office))
        .from("/folders")
        .await
        .assert_invalid_messages(&[("version", ALREADY_OFFICIAL)]);
    app.post(format!("/versions/{v2}/withdraw"))
        .acting_as(maria)
        .with_session(in_a(&office))
        .from("/folders")
        .form([("reason", "Signed in error")])
        .await
        .assert_invalid_messages(&[("version", ONLY_THE_OFFICIAL)]);
    for reason in ["", "   "] {
        app.post(format!("/versions/{v1}/withdraw"))
            .acting_as(maria)
            .with_session(in_a(&office))
            .from("/folders")
            .form([("reason", reason)])
            .await
            .assert_invalid_messages(&[("reason", REASON_NEEDED)]);
    }
    app.post(format!("/versions/{v1}/withdraw"))
        .acting_as(maria)
        .with_session(in_a(&office))
        .from("/folders")
        .form([("reason", "x".repeat(1001))])
        .await
        .assert_invalid(&["reason"]);

    assert_eq!(states(&office).await?, before);
    assert_eq!(version_entries(&office).await?, vec![]);
    Ok(())
}

#[laravel::test]
async fn version_entries_are_read_by_folder_level(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let (v1, v2) = lease(&office);

    app.post(format!("/versions/{v2}/official"))
        .acting_as(&office.pair.both)
        .with_session(in_a(&office))
        .await
        .assert_redirect();

    let seen = async |user: &app::models::User| -> laravel::Result<Vec<(String, Option<Ulid>)>> {
        let abilities = app::abilities::of(a, user.id).await?;
        let mut seen: Vec<_> = activity::entries(a, user.id, abilities, 100)
            .await?
            .into_iter()
            .filter(|entry| entry.subject_type.as_deref() == Some("version"))
            .map(|entry| (entry.action, entry.subject_id))
            .collect();
        seen.sort();
        Ok(seen)
    };
    let both = vec![
        ("version.marked_official".to_owned(), Some(v2)),
        ("version.superseded".to_owned(), Some(v1)),
    ];
    // Changes are for Contribute and up on the Document's Folder: Maria (an
    // admin) and Jose (Contribute) see them; Vera, who cannot open
    // Contracts, does not.
    assert_eq!(seen(&office.pair.both).await?, both);
    assert_eq!(seen(&office.jose).await?, both);
    assert_eq!(seen(&office.vera).await?, vec![]);
    Ok(())
}
