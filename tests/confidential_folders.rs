//! W2.8 (D-152, D-055): Confidential folders in the database. Only a Folder
//! with its own list can be marked, and only once a person, or a role
//! without `admin`, manages it; everything inside a marked Folder is
//! Confidential, Restricted subfolders included, whatever a writer sets;
//! and there `folder_access()` gives an admin only what a grant gives.
//! Refusals are checked as the app's role (inside the company guard), by
//! reason.

use app::tenancy;
use app::testing::fixtures;
use laravel::db::{self, Transaction};
use laravel::str::Ulid;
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

const NEEDS_A_MANAGER: &str = "a Confidential folder needs someone besides the admins to manage it";

async fn mark(tx: &mut Transaction<'_>, folder: Ulid, marked: bool) -> laravel::Result<u64> {
    db::query!(
        tx,
        "UPDATE folders SET marked_confidential = {marked} WHERE id = {folder}"
    )
    .update()
    .await
}

/// Whether each Folder is Confidential, as the database keeps it.
async fn confidential(company: Ulid, folders: &[Ulid]) -> laravel::Result<Vec<bool>> {
    let mut out = Vec::new();
    for folder in folders {
        let value: Option<bool> = db::query!(
            "SELECT confidential FROM folders WHERE company_id = {company} AND id = {folder}"
        )
        .scalar()
        .await?;
        out.push(value.ok_or_else(|| laravel::Error::msg("no such Folder"))?);
    }
    Ok(out)
}

/// `user`'s level on `folder`, by `folder_access()` run as the app.
async fn opens(company: Ulid, user: i64, folder: Ulid) -> laravel::Result<Option<i16>> {
    tenancy::within(company, async |tx| {
        db::query!(
            tx,
            "SELECT level_rank FROM folder_access({user}) WHERE folder_id = {folder}"
        )
        .scalar()
        .await
    })
    .await
}

#[laravel::test]
async fn only_a_folder_with_its_own_list_and_a_manager_is_marked(
    _app: Application,
) -> laravel::Result<()> {
    let acme = fixtures::company("Acme Law", "acme").await?;
    let hr = fixtures::folder(acme, None, "HR", false).await?;
    let cases = fixtures::folder(acme, Some(hr), "Cases", false).await?;
    let rosa = fixtures::user("Rosa Diaz", "rosa@acme.test").await?;
    fixtures::member(acme, rosa.id, "Staff").await?;

    // Nobody but the admins manages HR: refused, as an insert would be too.
    refused(
        tenancy::within(acme, async |tx| mark(tx, hr, true).await).await,
        NEEDS_A_MANAGER,
    );
    // Manage given to the Admin role does not count; View to a person does
    // not either.
    fixtures::grant_role(acme, hr, "Admin", "manage").await?;
    fixtures::grant_person(acme, hr, rosa.id, "view").await?;
    refused(
        tenancy::within(acme, async |tx| mark(tx, hr, true).await).await,
        NEEDS_A_MANAGER,
    );
    // Manage given to a role without `admin` counts.
    fixtures::grant_role(acme, hr, "Staff", "manage").await?;
    tenancy::within(acme, async |tx| mark(tx, hr, true).await).await?;
    tenancy::within(acme, async |tx| mark(tx, hr, false).await).await?;

    // A Folder that follows the one above has no list to keep closed.
    refused(
        tenancy::within(acme, async |tx| mark(tx, cases, true).await).await,
        "folders_confidential_only_with_their_own_list",
    );
    // Once Restricted, with a person managing it, it can be marked.
    let lease = fixtures::folder(acme, Some(hr), "Leases", true).await?;
    fixtures::grant_person(acme, lease, rosa.id, "manage").await?;
    tenancy::within(acme, async |tx| mark(tx, lease, true).await).await?;
    // And while marked it keeps its own list: lifting Restricted is refused.
    refused(
        tenancy::within(acme, async |tx| {
            db::query!(
                tx,
                "UPDATE folders SET restricted = false WHERE id = {lease}"
            )
            .update()
            .await
        })
        .await,
        "folders_confidential_only_with_their_own_list",
    );

    Ok(())
}

#[laravel::test]
async fn everything_inside_a_marked_folder_is_confidential(
    _app: Application,
) -> laravel::Result<()> {
    let acme = fixtures::company("Acme Law", "acme").await?;
    let rosa = fixtures::user("Rosa Diaz", "rosa@acme.test").await?;
    fixtures::member(acme, rosa.id, "Staff").await?;
    let hr = fixtures::folder(acme, None, "HR", false).await?;
    let cases = fixtures::folder(acme, Some(hr), "Cases", false).await?;
    // Restricted, so it has its own list, and still inside.
    let sealed = fixtures::folder(acme, Some(cases), "Sealed", true).await?;
    let deeper = fixtures::folder(acme, Some(sealed), "2026", false).await?;
    let other = fixtures::folder(acme, None, "Permits", false).await?;
    let inside = [hr, cases, sealed, deeper];
    fixtures::grant_person(acme, hr, rosa.id, "manage").await?;

    assert_eq!(confidential(acme, &inside).await?, vec![false; 4]);
    tenancy::within(acme, async |tx| mark(tx, hr, true).await).await?;
    assert_eq!(confidential(acme, &inside).await?, vec![true; 4]);

    // A writer cannot set it aside: the database works it out again.
    tenancy::within(acme, async |tx| {
        db::query!(
            tx,
            "UPDATE folders SET confidential = false WHERE id = {sealed}"
        )
        .update()
        .await
    })
    .await?;
    assert_eq!(confidential(acme, &[sealed]).await?, vec![true]);
    tenancy::within(acme, async |tx| {
        db::query!(
            tx,
            "UPDATE folders SET confidential = true WHERE id = {other}"
        )
        .update()
        .await
    })
    .await?;
    assert_eq!(confidential(acme, &[other]).await?, vec![false]);

    // A Folder moved inside becomes Confidential at once, with its own
    // subfolders; moved out, it is not.
    let extra = fixtures::folder(acme, Some(other), "Extra", false).await?;
    tenancy::within(acme, async |tx| {
        db::query!(
            tx,
            "UPDATE folders SET parent_id = {cases} WHERE id = {other}"
        )
        .update()
        .await
    })
    .await?;
    assert_eq!(confidential(acme, &[other, extra]).await?, vec![true, true]);
    tenancy::within(acme, async |tx| {
        db::query!(tx, "UPDATE folders SET parent_id = NULL WHERE id = {other}")
            .update()
            .await
    })
    .await?;
    assert_eq!(
        confidential(acme, &[other, extra]).await?,
        vec![false, false]
    );

    // A Folder marked inside stays Confidential when the one above is
    // unmarked; the rest do not.
    fixtures::grant_person(acme, sealed, rosa.id, "manage").await?;
    tenancy::within(acme, async |tx| mark(tx, sealed, true).await).await?;
    tenancy::within(acme, async |tx| mark(tx, hr, false).await).await?;
    assert_eq!(
        confidential(acme, &inside).await?,
        vec![false, false, true, true]
    );

    Ok(())
}

#[laravel::test]
async fn an_admin_holds_only_what_a_grant_gives_there(_app: Application) -> laravel::Result<()> {
    let acme = fixtures::company("Acme Law", "acme").await?;
    let ana = fixtures::user("Ana Admin", "ana@acme.test").await?;
    fixtures::member(acme, ana.id, "Admin").await?;
    let rosa = fixtures::user("Rosa Diaz", "rosa@acme.test").await?;
    fixtures::member(acme, rosa.id, "Staff").await?;
    let hr = fixtures::folder(acme, None, "HR", false).await?;
    let cases = fixtures::folder(acme, Some(hr), "Cases", false).await?;
    let sealed = fixtures::folder(acme, Some(hr), "Sealed", true).await?;
    let general = fixtures::general(acme).await?;
    fixtures::grant_person(acme, hr, rosa.id, "manage").await?;
    fixtures::grant_person(acme, sealed, rosa.id, "manage").await?;

    // Before the mark, the admin manages all of it.
    for folder in [hr, cases, sealed, general] {
        assert_eq!(opens(acme, ana.id, folder).await?, Some(3));
    }
    tenancy::within(acme, async |tx| mark(tx, hr, true).await).await?;
    // After it, nothing inside; elsewhere, Manage as before.
    for folder in [hr, cases, sealed] {
        assert_eq!(opens(acme, ana.id, folder).await?, None);
    }
    assert_eq!(opens(acme, ana.id, general).await?, Some(3));
    // Rosa's grants are untouched.
    for folder in [hr, cases, sealed] {
        assert_eq!(opens(acme, rosa.id, folder).await?, Some(3));
    }

    // Her own grant gives the admin exactly its level, on its list only.
    fixtures::grant_person(acme, hr, ana.id, "view").await?;
    assert_eq!(opens(acme, ana.id, hr).await?, Some(1));
    assert_eq!(opens(acme, ana.id, cases).await?, Some(1));
    assert_eq!(opens(acme, ana.id, sealed).await?, None);
    // A grant to the Admin role is explicit, and counts.
    fixtures::grant_role(acme, sealed, "Admin", "contribute").await?;
    assert_eq!(opens(acme, ana.id, sealed).await?, Some(2));

    Ok(())
}
