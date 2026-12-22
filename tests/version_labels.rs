//! W2.6 (D-157, D-035): a Version's revision label and issue status, which
//! sit beside its state and say nothing about it. Contribute changes a
//! Draft's, Manage any other's; the status is one the Document's type has;
//! each change is one Activity log entry; and the database refuses the rest,
//! whatever the code does (checked by reason, as the app's role).

mod support;

use app::models::User;
use app::tenancy;
use app::testing::fixtures;
use app::versions::NO_SUCH_STATUS;
use laravel::db;
use laravel::str::Ulid;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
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

/// The filed Lease contract's Versions in Contracts, the same in both
/// companies: 1 Official, 2 a Draft.
fn lease(versions: &[Ulid]) -> (Ulid, Ulid) {
    (versions[versions.len() - 2], versions[versions.len() - 1])
}

/// The Lease contract as a Drawing, a type with two issue statuses.
async fn drawing(office: &Office) -> laravel::Result<(Ulid, Ulid, Ulid)> {
    let a = office.pair.a.company;
    let documents = &office.pair.a.documents;
    let document = documents[documents.len() - 1];
    let (drawing, _) = fixtures::custom_type(a, "Drawing", "Sheet").await?;
    db::query!(
        "UPDATE document_types SET issue_statuses = ARRAY['For Approval', 'As-Built'] WHERE id = {drawing}"
    )
    .update()
    .await?;
    db::query!("UPDATE documents SET document_type_id = {drawing} WHERE id = {document}")
        .update()
        .await?;
    let (first, second) = lease(&office.pair.a.versions);
    Ok((drawing, first, second))
}

/// A Version's labels and state as stored.
async fn stored(version: Ulid) -> laravel::Result<Value> {
    let row: Option<Value> = db::query!(
        "SELECT jsonb_build_array(revision_label, issue_status, state) FROM version_states
         WHERE version_id = {version}"
    )
    .scalar()
    .await?;
    row.ok_or_else(|| laravel::Error::msg("no such Version"))
}

async fn label(
    app: &Application,
    office: &Office,
    person: &User,
    version: Ulid,
    fields: &[(&str, &str)],
) -> TestResponse {
    app.post(format!("/versions/{version}/labels"))
        .acting_as(person)
        .with_session(in_a(office))
        .from("/folders")
        .form(fields.to_vec())
        .await
}

#[laravel::test]
async fn contribute_labels_a_draft_and_manage_any_other(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let (_, official, draft) = drawing(&office).await?;
    let document = office.pair.a.documents[office.pair.a.documents.len() - 1];

    // Jose contributes to Contracts: a Draft's labels are his to change.
    label(
        &app,
        &office,
        &office.jose,
        draft,
        &[
            ("revision_label", " Rev B "),
            ("issue_status", "For Approval"),
        ],
    )
    .await
    .assert_redirect_to(format!("/documents/{document}"));
    assert_eq!(
        stored(draft).await?,
        json!(["Rev B", "For Approval", "draft"])
    );
    // While it is a Draft: someone with View changes nothing, and without a
    // grant the Version is not there.
    label(
        &app,
        &office,
        &office.vera,
        draft,
        &[("revision_label", "X")],
    )
    .await
    .assert_not_found();
    fixtures::grant_person(a, office.contracts, office.vera.id, "view").await?;
    label(
        &app,
        &office,
        &office.vera,
        draft,
        &[("revision_label", "X")],
    )
    .await
    .assert_forbidden();
    // Jose may not change the Official's: that needs Manage, and the refusal is logged.
    label(
        &app,
        &office,
        &office.jose,
        official,
        &[("revision_label", "Rev A")],
    )
    .await
    .assert_forbidden();
    assert_eq!(
        access_refused("folder:contribute").await?,
        vec![(Some(office.vera.id), Some(a))]
    );
    assert_eq!(
        access_refused("folder:manage").await?,
        vec![(Some(office.jose.id), Some(a))]
    );
    assert_eq!(stored(official).await?, json!([null, null, "official"]));

    // Pia, who manages it, labels it whatever its state, and the state and
    // the moment it was reached stay.
    fixtures::grant_person(a, office.contracts, office.pia.id, "manage").await?;
    for state in ["official", "superseded", "withdrawn"] {
        match state {
            "superseded" => fixtures::state(a, draft, "official").await?,
            "withdrawn" => {
                fixtures::state(a, official, "official").await?;
                fixtures::state(a, official, "withdrawn").await?;
            }
            _ => {}
        }
        label(
            &app,
            &office,
            &office.pia,
            official,
            &[("revision_label", state)],
        )
        .await
        .assert_redirect();
        assert_eq!(stored(official).await?, json!([state, null, state]));
        label(
            &app,
            &office,
            &office.jose,
            official,
            &[("revision_label", "No")],
        )
        .await
        .assert_forbidden();
    }

    // In the other company the Version is not there.
    let (_, theirs) = lease(&office.pair.b.versions);
    label(
        &app,
        &office,
        &office.pair.both,
        theirs,
        &[("revision_label", "X")],
    )
    .await
    .assert_not_found();
    assert_eq!(stored(theirs).await?, json!([null, null, "draft"]));
    // An Inbox item's Version has no Folder yet.
    label(
        &app,
        &office,
        &office.pair.both,
        office.pair.a.versions[0],
        &[("revision_label", "X")],
    )
    .await
    .assert_not_found();
    Ok(())
}

#[laravel::test]
async fn each_change_is_one_entry_with_the_old_and_new(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let (_, _, draft) = drawing(&office).await?;
    for fields in [
        vec![
            ("revision_label", "Rev B"),
            ("issue_status", "For Approval"),
        ],
        // One left out stays.
        vec![("issue_status", "As-Built")],
        // Nothing changed: nothing written.
        vec![("revision_label", "Rev B"), ("issue_status", "As-Built")],
        vec![],
        // One sent blank is cleared.
        vec![("revision_label", "")],
    ] {
        label(&app, &office, &office.jose, draft, &fields)
            .await
            .assert_redirect();
    }
    assert_eq!(stored(draft).await?, json!([null, "As-Built", "draft"]));
    let labels = |revision: Value, status: Value| json!({ "revision_label": revision, "issue_status": status });
    let entry = |old: Value, new: Value| {
        (
            draft,
            office.jose.id,
            json!({ "number": 2, "old": old, "new": new }),
        )
    };
    assert_eq!(
        logged(a, "version.labels_changed").await?,
        [
            entry(
                labels(Value::Null, Value::Null),
                labels(json!("Rev B"), json!("For Approval"))
            ),
            entry(
                labels(json!("Rev B"), json!("For Approval")),
                labels(json!("Rev B"), json!("As-Built"))
            ),
            entry(
                labels(json!("Rev B"), json!("As-Built")),
                labels(Value::Null, json!("As-Built"))
            ),
        ]
    );
    // Labels are not details, and marking it Official leaves them alone.
    assert!(logged(a, "document.details_changed").await?.is_empty());
    app.post(format!("/versions/{draft}/official"))
        .acting_as(&office.pair.both)
        .with_session(in_a(&office))
        .form([("note", "")])
        .await
        .assert_redirect();
    assert_eq!(stored(draft).await?, json!([null, "As-Built", "official"]));
    Ok(())
}

#[laravel::test]
async fn an_issue_status_is_one_the_type_has(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (drawing, _, draft) = drawing(&office).await?;
    let jose = &office.jose;
    for status in ["For Construction", "as-built"] {
        label(&app, &office, jose, draft, &[("issue_status", status)])
            .await
            .assert_invalid_messages(&[("issue_status", NO_SUCH_STATUS)]);
    }
    let long = "x".repeat(51);
    label(&app, &office, jose, draft, &[("revision_label", &long)])
        .await
        .assert_invalid(&["revision_label"]);
    label(&app, &office, jose, draft, &[("issue_status", "As-Built")])
        .await
        .assert_redirect();

    // Taken out of the list, the one it has may stay, or go, and not come
    // back.
    db::query!("UPDATE document_types SET issue_statuses = '{{}}' WHERE id = {drawing}")
        .update()
        .await?;
    label(
        &app,
        &office,
        jose,
        draft,
        &[("revision_label", "Rev C"), ("issue_status", "As-Built")],
    )
    .await
    .assert_redirect();
    assert_eq!(stored(draft).await?, json!(["Rev C", "As-Built", "draft"]));
    label(&app, &office, jose, draft, &[("issue_status", "")])
        .await
        .assert_redirect();
    label(&app, &office, jose, draft, &[("issue_status", "As-Built")])
        .await
        .assert_invalid_messages(&[("issue_status", NO_SUCH_STATUS)]);
    assert_eq!(stored(draft).await?, json!(["Rev C", null, "draft"]));
    Ok(())
}

#[laravel::test]
async fn the_database_refuses_any_other_change(_app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let (_, official, draft) = drawing(&office).await?;
    let admin = office.pair.both.id;
    let set = async |version: Ulid, revision: Option<&str>, status: Option<&str>| {
        tenancy::within(a, async |tx| {
            db::query!(
                tx,
                "UPDATE version_states SET revision_label = {revision}, issue_status = {status}
                 WHERE version_id = {version}"
            )
            .update()
            .await
        })
        .await
    };
    let long = "x".repeat(50);
    assert_eq!(set(draft, Some(&long), Some("As-Built")).await?, 1);
    let too_long = "x".repeat(51);
    for bad in ["", " Rev B", too_long.as_str()] {
        refused(
            set(draft, Some(bad), None).await,
            "version_states_revision_label_is_tidy",
        );
    }
    refused(
        set(draft, None, Some("For Construction")).await,
        "the Document's type does not offer this issue status",
    );
    // Company B's Version is out of reach.
    let (_, theirs) = lease(&office.pair.b.versions);
    assert_eq!(set(theirs, Some("Rev B"), None).await?, 0);

    // Labels change apart from the state, its reason and its moment.
    refused(
        tenancy::within(a, async |tx| {
            db::query!(
                tx,
                "UPDATE version_states SET revision_label = 'Rev Z', state = 'withdrawn', reason = 'Wrong'
                 WHERE version_id = {official}"
            )
            .update()
            .await
        })
        .await,
        "a Version's labels change apart from its state",
    );
    refused(
        tenancy::within(a, async |tx| {
            db::query!(
                tx,
                "UPDATE version_states SET revision_label = 'Rev Z', changed_at = now() - interval '1 day'
                 WHERE version_id = {official}"
            )
            .update()
            .await
        })
        .await,
        "a Version's labels change apart from its state",
    );

    // In Trash nothing changes, and going there changes nothing either.
    refused(
        tenancy::within(a, async |tx| {
            db::query!(
                tx,
                "UPDATE version_states SET trashed_at = now(), trashed_by = {admin}, revision_label = 'Rev Z'
                 WHERE version_id = {draft}"
            )
            .update()
            .await
        })
        .await,
        "a Version in Trash stays as it was",
    );
    db::query!(
        "UPDATE version_states SET trashed_at = now(), trashed_by = {admin} WHERE version_id = {draft}"
    )
    .update()
    .await?;
    refused(
        set(draft, Some("Rev Z"), None).await,
        "a Version in Trash stays as it was",
    );
    Ok(())
}

#[laravel::test]
async fn a_trashed_version_is_not_there_to_label(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (_, _, draft) = drawing(&office).await?;
    label(
        &app,
        &office,
        &office.jose,
        draft,
        &[("revision_label", "Rev B")],
    )
    .await
    .assert_redirect();
    let maria = &office.pair.both;
    for (step, expected) in [("trash", 404), ("restore", 302)] {
        let uri = match step {
            "trash" => format!("/versions/{draft}/trash"),
            _ => format!("/trash/versions/{draft}/restore"),
        };
        app.post(uri)
            .acting_as(maria)
            .with_session(in_a(&office))
            .await
            .assert_redirect();
        // It keeps its labels there and back.
        assert_eq!(stored(draft).await?[0], json!("Rev B"));
        let response = label(&app, &office, maria, draft, &[("issue_status", "As-Built")]).await;
        assert_eq!(response.status().as_u16(), expected, "{step}");
    }
    Ok(())
}

/// Filing labels Version 1 while it is a Draft of a filed Document. When
/// there is none, the filing fails rather than lose what was typed.
#[laravel::test]
async fn filing_never_loses_the_labels(_app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (_, official, draft) = drawing(&office).await?;
    let document = office.pair.a.documents[office.pair.a.documents.len() - 1];
    let labels = app::versions::Labels {
        revision_label: Some("Rev A".to_owned()),
        issue_status: None,
    };
    // Version 1 is Official already, and Version 2 is not the one filed;
    // company B's Document is out of reach.
    let theirs = office.pair.b.documents[office.pair.b.documents.len() - 1];
    for document in [document, theirs] {
        refused(
            tenancy::within(office.pair.a.company, async |tx| {
                app::versions::file_with_labels(tx, document, &labels).await
            })
            .await,
            "the Document has no Version 1 to label",
        );
    }
    assert_eq!(stored(official).await?, json!([null, null, "official"]));
    assert_eq!(stored(draft).await?, json!([null, null, "draft"]));
    Ok(())
}
