//! W2.2 (D-150, D-037, D-038): Version states in the database. A Version
//! starts as a Draft and records the Official it was added against; at most
//! one Version of a Document is Official; marking one Official supersedes
//! the current one; only the Official can be withdrawn, and only with a
//! reason; a Superseded or Withdrawn Version can be Official again; every
//! other move is refused, whatever the code does. Each company sees only its
//! own states. Checked as the app's role, by reason.

use app::tenancy;
use app::testing::{fixtures, stored};
use app::versions::{self, Version};
use laravel::db::{self, Transaction};
use laravel::str::{self, Ulid};
use laravel::testing::prelude::*;

fn refused<T: std::fmt::Debug>(result: laravel::Result<T>, reason: &str) {
    match result {
        Ok(value) => panic!("expected a refusal containing {reason:?}, got {value:?}"),
        Err(error) => assert!(
            format!("{error:#}").contains(reason),
            "expected a refusal containing {reason:?}, got: {error:#}"
        ),
    }
}

struct Two {
    acme: Ulid,
    bravo: Ulid,
    /// A filed Document in each.
    acme_doc: Ulid,
    bravo_doc: Ulid,
    /// An Inbox item in Acme.
    inbox_doc: Ulid,
    alice: i64,
}

/// Two companies with a filed Document each, and an Inbox item in the first.
async fn two_companies() -> laravel::Result<Two> {
    let acme = fixtures::company("Acme Law", "acme").await?;
    let bravo = fixtures::company("Acme Law Partners", "acme-partners").await?;
    let alice = fixtures::user("Alice", "alice@acme.test").await?;
    let bob = fixtures::user("Bob", "bob@acme-partners.test").await?;
    fixtures::member(acme, alice.id, "Admin").await?;
    fixtures::member(bravo, bob.id, "Admin").await?;
    let acme_doc = fixtures::document(acme, "Lease, Unit 3B", alice.id).await?;
    fixtures::file(acme, acme_doc, fixtures::general(acme).await?).await?;
    let bravo_doc = fixtures::document(bravo, "Lease, Unit 3B", bob.id).await?;
    fixtures::file(bravo, bravo_doc, fixtures::general(bravo).await?).await?;
    Ok(Two {
        acme,
        bravo,
        acme_doc,
        bravo_doc,
        inbox_doc: fixtures::document(acme, "Scan 0001", alice.id).await?,
        alice: alice.id,
    })
}

/// Record the next Version of `document` as the app does.
async fn add(company: Ulid, document: Ulid, user: i64) -> laravel::Result<Version> {
    tenancy::within(company, async |tx| {
        let file = stored(tx, company, &"a".repeat(64), 10).await?;
        versions::add(tx, company, document, &file, "lease.pdf", Some(user), None).await
    })
    .await
}

/// Move `version` to `state`, with `reason`, as the app's role.
async fn set(
    tx: &mut Transaction<'_>,
    version: Ulid,
    state: &str,
    reason: Option<&str>,
) -> laravel::Result<u64> {
    db::query!(
        tx,
        "UPDATE version_states SET state = {state}, reason = {reason} WHERE version_id = {version}"
    )
    .update()
    .await
}

/// Move `version` to `state` as the app's role, in a transaction of its own.
async fn move_to(
    company: Ulid,
    version: Ulid,
    state: &str,
    reason: Option<&str>,
) -> laravel::Result<u64> {
    tenancy::within(company, async |tx| set(tx, version, state, reason).await).await
}

/// Each Version of `document` with its state, by number.
async fn states(document: Ulid) -> laravel::Result<Vec<(i32, String)>> {
    let rows = db::query!(
        "SELECT v.number, s.state FROM version_states s
         JOIN versions v ON v.company_id = s.company_id AND v.id = s.version_id
         WHERE s.document_id = {document} ORDER BY v.number"
    )
    .select()
    .await?;
    rows.iter()
        .map(|row| Ok((row.try_get("number")?, row.try_get("state")?)))
        .collect()
}

/// What `version` records it was based on.
async fn based_on(version: Ulid) -> laravel::Result<Option<i32>> {
    let based_on: Option<Option<i32>> =
        db::query!("SELECT based_on FROM versions WHERE id = {version}")
            .scalar()
            .await?;
    Ok(based_on.flatten())
}

fn listed(pairs: &[(i32, &str)]) -> Vec<(i32, String)> {
    pairs
        .iter()
        .map(|(number, state)| (*number, (*state).to_owned()))
        .collect()
}

#[laravel::test]
async fn a_version_starts_as_a_draft_and_records_what_it_was_based_on(
    _app: Application,
) -> laravel::Result<()> {
    let two = two_companies().await?;
    let (acme, doc) = (two.acme, two.acme_doc);

    let v1 = add(acme, doc, two.alice).await?;
    assert_eq!(states(doc).await?, listed(&[(1, "draft")]));
    assert_eq!(based_on(v1.id).await?, None);

    // Added while Version 1 is Official: based on it.
    move_to(acme, v1.id, "official", None).await?;
    let v2 = add(acme, doc, two.alice).await?;
    assert_eq!(based_on(v2.id).await?, Some(1));
    move_to(acme, v2.id, "official", None).await?;
    let v3 = add(acme, doc, two.alice).await?;
    assert_eq!(based_on(v3.id).await?, Some(2));
    // Added while the Document has no Official: based on none.
    move_to(acme, v2.id, "withdrawn", Some("Signed in error")).await?;
    let v4 = add(acme, doc, two.alice).await?;
    assert_eq!(based_on(v4.id).await?, None);
    assert_eq!(
        states(doc).await?,
        listed(&[
            (1, "superseded"),
            (2, "withdrawn"),
            (3, "draft"),
            (4, "draft")
        ])
    );
    // And it never changes: a later marking leaves it as it was.
    move_to(acme, v4.id, "official", None).await?;
    assert_eq!(based_on(v3.id).await?, Some(2));

    // The database gives it; nobody may say what it was.
    let id = str::ulid();
    refused(
        tenancy::within(acme, async |tx| {
            db::query!(
                tx,
                "INSERT INTO original_files (company_id, version_id, storage_key, sha256, size_bytes, media_type, filename)
                 VALUES ({acme}, {id}, (SELECT storage_folder || '/k' FROM companies WHERE id = {acme}), repeat('a', 64), 10, 'application/pdf', 'lease.pdf')"
            )
            .insert()
            .await?;
            db::query!(
                tx,
                "INSERT INTO versions (company_id, id, document_id, based_on) VALUES ({acme}, {id}, {doc}, 1)"
            )
            .insert()
            .await
        })
        .await,
        "what a Version is based on comes from its Document",
    );
    // A state row is only ever written as a Draft, and with its Version.
    refused(
        tenancy::within(acme, async |tx| {
            db::query!(
                tx,
                "INSERT INTO version_states (company_id, version_id, document_id, state)
                 VALUES ({acme}, {v1.id}, {doc}, 'official')"
            )
            .insert()
            .await
        })
        .await,
        "a Version starts as a Draft",
    );
    Ok(())
}

#[laravel::test]
async fn a_document_has_at_most_one_official_version(_app: Application) -> laravel::Result<()> {
    let two = two_companies().await?;
    let (acme, doc) = (two.acme, two.acme_doc);
    let v1 = add(acme, doc, two.alice).await?;
    let v2 = add(acme, doc, two.alice).await?;
    let v3 = add(acme, doc, two.alice).await?;

    // Marking one Official supersedes the one before, in the same statement.
    move_to(acme, v1.id, "official", None).await?;
    move_to(acme, v2.id, "official", None).await?;
    assert_eq!(
        states(doc).await?,
        listed(&[(1, "superseded"), (2, "official"), (3, "draft")])
    );
    // A Superseded Version is restored the same way.
    move_to(acme, v1.id, "official", None).await?;
    assert_eq!(
        states(doc).await?,
        listed(&[(1, "official"), (2, "superseded"), (3, "draft")])
    );

    // With the moves switched off, the index alone still refuses a second
    // Official (as the database owner: the app's role cannot do this).
    refused(
        tenancy::within(acme, async |tx| {
            db::query!(tx, "RESET ROLE").statement().await?;
            db::query!(tx, "SET LOCAL session_replication_role = replica")
                .statement()
                .await?;
            set(tx, v3.id, "official", None).await
        })
        .await,
        "version_states_one_official",
    );

    // Another Document has an Official of its own.
    let other = fixtures::document(acme, "Lease, Unit 4C", two.alice).await?;
    fixtures::file(acme, other, fixtures::general(acme).await?).await?;
    let w1 = add(acme, other, two.alice).await?;
    move_to(acme, w1.id, "official", None).await?;
    assert_eq!(states(other).await?, listed(&[(1, "official")]));
    assert_eq!(
        states(doc).await?,
        listed(&[(1, "official"), (2, "superseded"), (3, "draft")])
    );
    Ok(())
}

#[laravel::test]
async fn only_the_official_is_withdrawn_and_only_with_a_reason(
    _app: Application,
) -> laravel::Result<()> {
    let two = two_companies().await?;
    let (acme, doc) = (two.acme, two.acme_doc);
    let v1 = add(acme, doc, two.alice).await?;
    let v2 = add(acme, doc, two.alice).await?;
    move_to(acme, v1.id, "official", None).await?;

    refused(
        move_to(acme, v1.id, "withdrawn", None).await,
        "version_states_withdrawn_with_a_reason",
    );
    refused(
        move_to(acme, v1.id, "withdrawn", Some("   ")).await,
        "version_states_reason_check",
    );
    refused(
        move_to(acme, v2.id, "withdrawn", Some("Signed in error")).await,
        "only the Official Version can be withdrawn",
    );

    move_to(acme, v1.id, "withdrawn", Some("Signed in error")).await?;
    assert_eq!(
        states(doc).await?,
        listed(&[(1, "withdrawn"), (2, "draft")])
    );
    let reason: Option<Option<String>> =
        db::query!("SELECT reason FROM version_states WHERE version_id = {v1.id}")
            .scalar()
            .await?;
    assert_eq!(reason.flatten().as_deref(), Some("Signed in error"));

    // Restored, it keeps no reason: a reason belongs to a withdrawal only.
    refused(
        move_to(acme, v1.id, "official", Some("Signed in error")).await,
        "version_states_withdrawn_with_a_reason",
    );
    move_to(acme, v1.id, "official", None).await?;
    assert_eq!(states(doc).await?, listed(&[(1, "official"), (2, "draft")]));
    Ok(())
}

#[laravel::test]
async fn every_other_move_is_refused(_app: Application) -> laravel::Result<()> {
    let two = two_companies().await?;
    let (acme, doc) = (two.acme, two.acme_doc);
    // One Version in each state.
    let draft = add(acme, doc, two.alice).await?;
    let superseded = add(acme, doc, two.alice).await?;
    let withdrawn = add(acme, doc, two.alice).await?;
    let official = add(acme, doc, two.alice).await?;
    move_to(acme, superseded.id, "official", None).await?;
    move_to(acme, withdrawn.id, "official", None).await?;
    move_to(acme, withdrawn.id, "withdrawn", Some("Wrong file")).await?;
    move_to(acme, official.id, "official", None).await?;
    let before = states(doc).await?;
    assert_eq!(
        before,
        listed(&[
            (1, "draft"),
            (2, "superseded"),
            (3, "withdrawn"),
            (4, "official")
        ])
    );

    let reason = Some("Wrong file");
    for (version, state, given, why) in [
        (
            draft.id,
            "superseded",
            None,
            "only marking another Version Official supersedes one",
        ),
        (
            draft.id,
            "withdrawn",
            reason,
            "only the Official Version can be withdrawn",
        ),
        (draft.id, "draft", None, "the Version is already draft"),
        (
            official.id,
            "superseded",
            None,
            "only marking another Version Official supersedes one",
        ),
        (
            official.id,
            "draft",
            None,
            "a Version never goes back to Draft",
        ),
        (
            official.id,
            "official",
            None,
            "the Version is already official",
        ),
        (
            superseded.id,
            "withdrawn",
            reason,
            "only the Official Version can be withdrawn",
        ),
        (
            superseded.id,
            "draft",
            None,
            "a Version never goes back to Draft",
        ),
        (
            superseded.id,
            "superseded",
            None,
            "the Version is already superseded",
        ),
        (
            withdrawn.id,
            "superseded",
            None,
            "only marking another Version Official supersedes one",
        ),
        (
            withdrawn.id,
            "draft",
            None,
            "a Version never goes back to Draft",
        ),
        (
            withdrawn.id,
            "withdrawn",
            reason,
            "the Version is already withdrawn",
        ),
    ] {
        refused(move_to(acme, version, state, given).await, why);
    }

    // An Inbox item's Version stays a Draft until it is filed.
    let item = add(acme, two.inbox_doc, two.alice).await?;
    refused(
        move_to(acme, item.id, "official", None).await,
        "a Version of an Inbox item stays a Draft",
    );
    // The app's role moves a state only: never which Version or Document it
    // is for, and never removes one.
    refused(
        tenancy::within(acme, async |tx| {
            db::query!(
                tx,
                "UPDATE version_states SET version_id = {draft.id} WHERE version_id = {official.id}"
            )
            .update()
            .await
        })
        .await,
        "permission denied for table version_states",
    );
    refused(
        tenancy::within(acme, async |tx| {
            db::query!(
                tx,
                "DELETE FROM version_states WHERE version_id = {draft.id}"
            )
            .update()
            .await
        })
        .await,
        "permission denied for table version_states",
    );
    assert_eq!(states(doc).await?, before);
    Ok(())
}

#[laravel::test]
async fn each_company_sees_and_moves_only_its_own_states(_app: Application) -> laravel::Result<()> {
    let two = two_companies().await?;
    let mine = add(two.acme, two.acme_doc, two.alice).await?;
    let theirs = add(two.bravo, two.bravo_doc, two.alice).await?;

    let seen: Option<i64> = tenancy::within(two.acme, async |tx| {
        db::query!(tx, "SELECT count(*) FROM version_states")
            .scalar()
            .await
    })
    .await?;
    assert_eq!(seen, Some(1));
    // Bravo's Version is not there to move from Acme.
    assert_eq!(move_to(two.acme, theirs.id, "official", None).await?, 0);
    assert_eq!(move_to(two.acme, mine.id, "official", None).await?, 1);
    assert_eq!(states(two.bravo_doc).await?, listed(&[(1, "draft")]));
    Ok(())
}
