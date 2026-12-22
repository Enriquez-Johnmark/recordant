//! W2.6 (D-157, D-026, D-038): a Document's paper original and sensitivity
//! label, and whether it has expired. The database keeps them for every type
//! and refuses what does not fit (checked by reason, as the app's role);
//! Contribute changes them with the other details, from the current page
//! only, and each save logs only what changed; a Document has expired from
//! the day after its expiry date in Manila, whatever its Version's state.

mod support;

use app::details::{self, PAPER_NOT_KEPT, STALE};
use app::models::User;
use app::tenancy;
use app::testing::fixtures;
use laravel::db;
use laravel::str::Ulid;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde_json::{Value, json};
use support::folders::{Office, in_a, logged, office, refused as access_refused};

fn refused<T: std::fmt::Debug>(result: laravel::Result<T>, reason: &str) {
    match result {
        Ok(value) => panic!("expected a refusal containing {reason:?}, got {value:?}"),
        Err(error) => assert!(
            format!("{error:#}").contains(reason),
            "expected a refusal containing {reason:?}, got: {error:#}"
        ),
    }
}

/// The filed Lease contract in Contracts, the same in both companies.
fn lease(documents: &[Ulid]) -> Ulid {
    documents[documents.len() - 1]
}

/// What the Document says of its paper and label, with its revision.
async fn stored(document: Ulid) -> laravel::Result<Value> {
    let row: Option<Value> = db::query!(
        "SELECT jsonb_build_array(paper_original, paper_location, paper_keeper, sensitivity, details_revision)
         FROM documents WHERE id = {document}"
    )
    .scalar()
    .await?;
    row.ok_or_else(|| laravel::Error::msg("no such Document"))
}

/// Save the details form as `person`, working in company A.
async fn save(
    app: &Application,
    office: &Office,
    person: &User,
    document: Ulid,
    revision: i64,
    fields: &[(&str, &str)],
) -> laravel::Result<TestResponse> {
    let document_type: Option<Ulid> =
        db::query!("SELECT document_type_id FROM documents WHERE id = {document}")
            .scalar()
            .await?;
    let mut form = vec![
        ("revision".to_owned(), revision.to_string()),
        ("title".to_owned(), "Lease contract".to_owned()),
        (
            "document_type".to_owned(),
            document_type.expect("a type").to_string(),
        ),
    ];
    form.extend(
        fields
            .iter()
            .map(|(key, value)| ((*key).to_owned(), (*value).to_owned())),
    );
    Ok(app
        .post(format!("/documents/{document}/details"))
        .acting_as(person)
        .with_session(in_a(office))
        .from("/folders")
        .form(form)
        .await)
}

async fn revision(document: Ulid) -> laravel::Result<i64> {
    Ok(stored(document).await?[4].as_i64().expect("a number"))
}

#[laravel::test]
async fn the_database_keeps_them_on_every_type_and_refuses_what_does_not_fit(
    _app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let document = lease(&office.pair.a.documents);
    let set = async |original: Option<&str>,
                     location: Option<&str>,
                     keeper: Option<&str>,
                     sensitivity: Option<&str>| {
        tenancy::within(a, async |tx| {
            db::query!(
                tx,
                "UPDATE documents SET paper_original = {original}, paper_location = {location},
                        paper_keeper = {keeper}, sensitivity = {sensitivity}
                 WHERE id = {document}"
            )
            .update()
            .await
        })
        .await
    };
    let start = revision(document).await?;

    // On every type, the company's own Waybill included, and each counts as
    // a change to the details.
    let waybill = office.pair.a.document_types[0];
    let mut types = vec![waybill];
    for key in ["contract", "employee_document", "supporting_document"] {
        types.push(fixtures::preset_type(a, key).await?);
    }
    for document_type in types {
        db::query!("UPDATE documents SET document_type_id = {document_type} WHERE id = {document}")
            .update()
            .await?;
        assert_eq!(
            set(
                Some("kept"),
                Some("Cabinet B"),
                Some("Ana Reyes"),
                Some("internal")
            )
            .await?,
            1
        );
        assert_eq!(set(None, None, None, None).await?, 1);
    }
    let before = revision(document).await?;
    assert!(before > start);
    for (step, (original, location, keeper, sensitivity)) in [
        (Some("kept"), None, None, None),
        (Some("kept"), Some("Cabinet B"), None, None),
        (Some("kept"), Some("Cabinet B"), Some("Ana"), None),
        (Some("kept"), Some("Cabinet B"), Some("Ana"), Some("public")),
    ]
    .into_iter()
    .enumerate()
    {
        set(original, location, keeper, sensitivity).await?;
        let expected = before + i64::try_from(step).unwrap_or(0) + 1;
        assert_eq!(revision(document).await?, expected, "step {step}");
    }
    let long = "x".repeat(255);
    set(Some("kept"), Some(&long), Some(&long), None).await?;

    let too_long = "x".repeat(256);
    for bad in ["", " Cabinet B", too_long.as_str()] {
        refused(
            set(Some("kept"), Some(bad), None, None).await,
            "documents_paper_location_is_tidy",
        );
        refused(
            set(Some("kept"), None, Some(bad), None).await,
            "documents_paper_keeper_is_tidy",
        );
    }
    refused(
        set(Some("lost"), None, None, None).await,
        "documents_paper_original_is_known",
    );
    refused(
        set(None, None, None, Some("secret")).await,
        "documents_sensitivity_is_known",
    );
    // Only a paper that is kept is somewhere, or with someone.
    for original in [None, Some("none")] {
        for (location, keeper) in [(Some("Cabinet B"), None), (None, Some("Ana"))] {
            refused(
                set(original, location, keeper, None).await,
                "documents_only_a_kept_paper_is_somewhere",
            );
        }
    }
    Ok(())
}

#[laravel::test]
async fn a_contributor_changes_them_and_only_changes_are_logged(
    app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let document = lease(&office.pair.a.documents);
    let theirs = lease(&office.pair.b.documents);
    let start = revision(document).await?;

    save(
        &app,
        &office,
        &office.jose,
        document,
        start,
        &[
            ("paper_original", "kept"),
            ("paper_location", " Cabinet B "),
            ("paper_keeper", "Ana Reyes"),
            ("sensitivity", "confidential"),
        ],
    )
    .await?
    .assert_redirect_to(format!("/folders?folder={}", office.contracts));
    assert_eq!(
        stored(document).await?,
        json!(["kept", "Cabinet B", "Ana Reyes", "confidential", start + 1])
    );
    let entries = logged(a, "document.details_changed").await?;
    assert_eq!(entries.len(), 1);
    assert_eq!((entries[0].0, entries[0].1), (document, office.jose.id));
    assert_eq!(
        entries[0].2,
        json!({
            "old": { "paper_original": null, "paper_location": null, "paper_keeper": null, "sensitivity": null },
            "new": { "paper_original": "kept", "paper_location": "Cabinet B", "paper_keeper": "Ana Reyes",
                     "sensitivity": "confidential" },
            "labels": {},
        })
    );

    // From the older page: refused, whatever it changes.
    save(
        &app,
        &office,
        &office.pia,
        document,
        start,
        &[("sensitivity", "public")],
    )
    .await?
    .assert_invalid_messages(&[("revision", STALE)]);

    // One left out stays; one sent blank is cleared.
    save(
        &app,
        &office,
        &office.jose,
        document,
        start + 1,
        &[("paper_location", ""), ("sensitivity", "")],
    )
    .await?
    .assert_redirect();
    assert_eq!(
        stored(document).await?,
        json!(["kept", null, "Ana Reyes", null, start + 2])
    );
    let entries = logged(a, "document.details_changed").await?;
    assert_eq!(
        entries[1].2,
        json!({
            "old": { "paper_location": "Cabinet B", "sensitivity": "confidential" },
            "new": { "paper_location": null, "sensitivity": null },
            "labels": {},
        })
    );

    // A paper nobody has is nowhere: the keeper goes with the answer, but
    // one typed now is refused rather than dropped.
    save(
        &app,
        &office,
        &office.jose,
        document,
        start + 2,
        &[("paper_original", "none"), ("paper_keeper", "Ben")],
    )
    .await?
    .assert_invalid_messages(&[("paper_original", PAPER_NOT_KEPT)]);
    save(
        &app,
        &office,
        &office.jose,
        document,
        start + 2,
        &[("paper_original", "none")],
    )
    .await?
    .assert_redirect();
    assert_eq!(
        stored(document).await?,
        json!(["none", null, null, null, start + 3])
    );
    // Sent blank, the answer itself goes back to not recorded.
    save(
        &app,
        &office,
        &office.jose,
        document,
        start + 3,
        &[("paper_original", "")],
    )
    .await?
    .assert_redirect();
    assert_eq!(
        stored(document).await?,
        json!([null, null, null, null, start + 4])
    );
    let too_long = "x".repeat(256);
    for (field, value) in [
        ("paper_original", "lost"),
        ("paper_location", too_long.as_str()),
        ("paper_keeper", too_long.as_str()),
        ("sensitivity", "secret"),
    ] {
        save(
            &app,
            &office,
            &office.jose,
            document,
            start + 4,
            &[(field, value)],
        )
        .await?
        .assert_invalid(&[field]);
    }

    // View is not enough, and company B's twin is not there.
    fixtures::grant_person(a, office.contracts, office.vera.id, "view").await?;
    save(
        &app,
        &office,
        &office.vera,
        document,
        start + 4,
        &[("sensitivity", "public")],
    )
    .await?
    .assert_forbidden();
    assert_eq!(
        access_refused("folder:contribute").await?,
        vec![(Some(office.vera.id), Some(a))]
    );
    let untouched = stored(theirs).await?;
    save(
        &app,
        &office,
        &office.pair.both,
        theirs,
        start,
        &[("sensitivity", "public")],
    )
    .await?
    .assert_not_found();
    assert_eq!(stored(theirs).await?, untouched);
    assert_eq!(logged(a, "document.details_changed").await?.len(), 4);
    Ok(())
}

/// Changing a filed Document's type never changes its label: only a person
/// does (D-157 Q2).
#[laravel::test]
async fn a_new_type_leaves_the_label_as_it_is(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let document = lease(&office.pair.a.documents);
    let employee = fixtures::preset_type(a, "employee_document").await?;
    let now = revision(document).await?;
    app.post(format!("/documents/{document}/details"))
        .acting_as(&office.jose)
        .with_session(in_a(&office))
        .form([
            ("revision", now.to_string()),
            ("title", "Lease contract".to_owned()),
            ("document_type", employee.to_string()),
        ])
        .await
        .assert_redirect();
    assert_eq!(
        stored(document).await?,
        json!([null, null, null, null, now + 1])
    );
    Ok(())
}

#[laravel::test]
async fn a_document_has_expired_from_the_day_after_in_manila(
    app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let document = lease(&office.pair.a.documents);
    let state = async || -> laravel::Result<Option<String>> {
        db::query!(
            "SELECT string_agg(state, ',' ORDER BY state) FROM version_states WHERE document_id = {document}"
        )
        .scalar()
        .await
    };
    let states = state().await?;
    let expired = async |at: &str| -> laravel::Result<Value> {
        app.travel_to(at.parse::<Timestamp>()?);
        Ok(json!(details::of(a, office.jose.id, document).await?)["expired"].clone())
    };

    // No expiry date never expires.
    assert_eq!(expired("2099-01-01T00:00:00Z").await?, json!(false));

    db::query!("UPDATE documents SET expiry_date = '2027-06-30' WHERE id = {document}")
        .update()
        .await?;
    // The last second of 30 June in Manila, then the first of 1 July, when
    // it is still 30 June in UTC.
    assert_eq!(expired("2027-06-30T15:59:59Z").await?, json!(false));
    assert_eq!(expired("2027-06-30T16:00:00Z").await?, json!(true));
    // The Versions stay as they are: one Official, one a Draft.
    assert_eq!(state().await?, states);
    assert_eq!(states.as_deref(), Some("draft,official"));

    // A new date, and it has not expired after all.
    db::query!("UPDATE documents SET expiry_date = '2028-06-30' WHERE id = {document}")
        .update()
        .await?;
    assert_eq!(expired("2027-06-30T16:00:00Z").await?, json!(false));
    Ok(())
}
