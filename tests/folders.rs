//! W2.7 (D-151, ADR 0006): Folders and their grants in the database. A
//! Folder never goes inside itself and never shares a name with a Folder
//! beside it; a grant names one role or one member of its own company and
//! sits only on a top-level or Restricted folder; every Folder knows whose
//! list applies to it, whatever changes; a filed Document is always in a
//! Folder; and `folder_access()` gives each person their level. Refusals are
//! checked as the app's role (inside the company guard), by reason.

use app::tenancy;
use app::testing::fixtures;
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

/// Create a Folder as the app does, inside the guard.
async fn create(
    tx: &mut Transaction<'_>,
    company: Ulid,
    parent: Option<Ulid>,
    name: &str,
    restricted: bool,
) -> laravel::Result<Ulid> {
    let id = str::ulid();
    db::query!(
        tx,
        "INSERT INTO folders (company_id, id, parent_id, name, restricted)
         VALUES ({company}, {id}, {parent}, {name}, {restricted})"
    )
    .insert()
    .await?;
    Ok(id)
}

async fn move_to(
    tx: &mut Transaction<'_>,
    folder: Ulid,
    parent: Option<Ulid>,
) -> laravel::Result<u64> {
    db::query!(
        tx,
        "UPDATE folders SET parent_id = {parent} WHERE id = {folder}"
    )
    .update()
    .await
}

async fn restrict(
    tx: &mut Transaction<'_>,
    folder: Ulid,
    restricted: bool,
) -> laravel::Result<u64> {
    db::query!(
        tx,
        "UPDATE folders SET restricted = {restricted} WHERE id = {folder}"
    )
    .update()
    .await
}

/// Whose list applies to `folder`.
async fn list_of(tx: &mut Transaction<'_>, folder: Ulid) -> laravel::Result<Ulid> {
    let list: Option<Ulid> =
        db::query!(tx, "SELECT acl_folder_id FROM folders WHERE id = {folder}")
            .scalar()
            .await?;
    list.ok_or_else(|| laravel::Error::msg("no such Folder"))
}

async fn grant_role(
    tx: &mut Transaction<'_>,
    company: Ulid,
    folder: Ulid,
    role: Ulid,
    level: &str,
) -> laravel::Result<Ulid> {
    let id = str::ulid();
    db::query!(
        tx,
        "INSERT INTO folder_grants (company_id, id, folder_id, role_id, level)
         VALUES ({company}, {id}, {folder}, {role}, {level})"
    )
    .insert()
    .await?;
    Ok(id)
}

async fn role(company: Ulid, name: &str) -> laravel::Result<Ulid> {
    let id: Option<Ulid> =
        db::query!("SELECT id FROM roles WHERE company_id = {company} AND name = {name}")
            .scalar()
            .await?;
    id.ok_or_else(|| laravel::Error::msg("no such role"))
}

#[laravel::test]
async fn a_folder_never_goes_inside_itself(_app: Application) -> laravel::Result<()> {
    let acme = fixtures::company("Acme Law", "acme").await?;
    let top = fixtures::folder(acme, None, "Clients", false).await?;
    let middle = fixtures::folder(acme, Some(top), "Reyes", false).await?;
    let bottom = fixtures::folder(acme, Some(middle), "2026", false).await?;
    let other = fixtures::folder(acme, None, "Suppliers", false).await?;

    for (folder, parent) in [
        (top, top),
        (top, bottom),
        (middle, bottom),
        (middle, middle),
    ] {
        refused(
            tenancy::within(acme, async |tx| move_to(tx, folder, Some(parent)).await).await,
            "a Folder cannot go inside itself",
        );
    }
    // Moving into a branch that is not its own is fine.
    let moved = tenancy::within(acme, async |tx| move_to(tx, middle, Some(other)).await).await?;
    assert_eq!(moved, 1);

    Ok(())
}

/// Whether this company's turn at its Folders is taken.
async fn turn_taken(tx: &mut Transaction<'_>, company: Ulid) -> laravel::Result<bool> {
    let taken: Option<bool> = db::query!(
        tx,
        "SELECT EXISTS (
             SELECT FROM pg_locks
             WHERE locktype = 'advisory' AND pid = pg_backend_pid() AND objsubid = 1
               AND (classid::bigint << 32) + objid::bigint
                   = hashtextextended('recordant.folders:' || {company}::text, 0))"
    )
    .scalar()
    .await?;
    Ok(taken == Some(true))
}

/// Each reads the Folder above it, so two at once in one company could leave
/// a Folder on a list that no longer applies (D-176). That they then really
/// wait for each other is shown by `scripts/large/at-once.cjs`: here there is
/// only one transaction.
#[laravel::test]
async fn what_depends_on_the_folder_above_takes_turns(_app: Application) -> laravel::Result<()> {
    let acme = fixtures::company("Acme Law", "acme").await?;
    let bravo = fixtures::company("Acme Law Partners", "acme-partners").await?;
    let jose = fixtures::user("José", "jose@acme.test").await?.id;
    fixtures::member(acme, jose, "Staff").await?;
    let clients = fixtures::folder(acme, None, "Clients", false).await?;
    let leases = fixtures::folder(acme, None, "Leases", false).await?;

    for (what, waits) in [
        ("a new Folder at the top", false),
        ("a rename", false),
        ("a new Folder inside another", true),
        ("a move", true),
        ("the Restricted mark", true),
        ("the Confidential mark", true),
    ] {
        let id = str::ulid();
        let undone = tenancy::within(acme, async |tx| {
            assert!(!turn_taken(tx, acme).await?, "{what}: taken before");
            let changed = match what {
                "a new Folder at the top" | "a new Folder inside another" => {
                    let parent = waits.then_some(clients);
                    db::query!(
                        tx,
                        "INSERT INTO folders (company_id, id, parent_id, name)
                         VALUES ({acme}, {id}, {parent}, 'New')"
                    )
                    .update()
                    .await?
                }
                "a rename" => {
                    db::query!(
                        tx,
                        "UPDATE folders SET name = 'Old leases' WHERE id = {leases}"
                    )
                    .update()
                    .await?
                }
                "a move" => move_to(tx, leases, Some(clients)).await?,
                "the Restricted mark" => restrict(tx, leases, true).await?,
                _ => {
                    // It needs someone who manages the Folder.
                    db::query!(
                        tx,
                        "INSERT INTO folder_grants (company_id, id, folder_id, user_id, level)
                         VALUES ({acme}, {id}, {leases}, {jose}, 'manage')"
                    )
                    .insert()
                    .await?;
                    db::query!(
                        tx,
                        "UPDATE folders SET marked_confidential = true WHERE id = {leases}"
                    )
                    .update()
                    .await?
                }
            };
            assert_eq!(changed, 1, "{what}");
            assert_eq!(turn_taken(tx, acme).await?, waits, "{what}");
            assert!(
                !turn_taken(tx, bravo).await?,
                "{what}: another company waits"
            );
            // Undone, which gives the turn back.
            Err::<(), _>(laravel::Error::msg("undone"))
        })
        .await;
        refused(undone, "undone");
    }

    Ok(())
}

#[laravel::test]
async fn folders_side_by_side_never_share_a_name(_app: Application) -> laravel::Result<()> {
    let acme = fixtures::company("Acme Law", "acme").await?;
    let bravo = fixtures::company("Acme Law Partners", "acme-partners").await?;
    let leases = fixtures::folder(acme, None, "Leases", false).await?;
    let permits = fixtures::folder(acme, None, "Permits", false).await?;
    fixtures::folder(acme, Some(leases), "Leases", false).await?;

    for (parent, name, reason) in [
        (None, "leases", "folders_one_name_per_parent"),
        (None, "General", "folders_one_name_per_parent"),
        (Some(leases), "LEASES", "folders_one_name_per_parent"),
        // Names are trimmed and never empty.
        (None, " Spaces ", "folders_name_check"),
        (None, "", "folders_name_check"),
    ] {
        refused(
            tenancy::within(acme, async |tx| create(tx, acme, parent, name, false).await).await,
            reason,
        );
    }
    // A rename into a taken name is refused too.
    refused(
        tenancy::within(acme, async |tx| {
            db::query!(
                tx,
                "UPDATE folders SET name = 'LEASES' WHERE id = {permits}"
            )
            .update()
            .await
        })
        .await,
        "folders_one_name_per_parent",
    );
    // Another company may use the same names.
    tenancy::within(bravo, async |tx| {
        create(tx, bravo, None, "Leases", false).await
    })
    .await?;

    Ok(())
}

#[laravel::test]
async fn a_folder_sits_in_a_folder_of_its_own_company(_app: Application) -> laravel::Result<()> {
    let acme = fixtures::company("Acme Law", "acme").await?;
    let bravo = fixtures::company("Acme Law Partners", "acme-partners").await?;
    let bravo_general = fixtures::general(bravo).await?;
    let leases = fixtures::folder(acme, None, "Leases", false).await?;
    let missing = format!("no Folder {bravo_general} in this company");

    refused(
        tenancy::within(acme, async |tx| {
            create(tx, acme, Some(bravo_general), "Leases 2026", false).await
        })
        .await,
        &missing,
    );
    refused(
        tenancy::within(acme, async |tx| {
            move_to(tx, leases, Some(bravo_general)).await
        })
        .await,
        &missing,
    );
    // A Folder keeps its id.
    let other = str::ulid();
    refused(
        tenancy::within(acme, async |tx| {
            db::query!(tx, "UPDATE folders SET id = {other} WHERE id = {leases}")
                .update()
                .await
        })
        .await,
        "a Folder keeps its id",
    );

    Ok(())
}

#[laravel::test]
async fn a_grant_names_one_role_or_member_of_its_own_company(
    _app: Application,
) -> laravel::Result<()> {
    let acme = fixtures::company("Acme Law", "acme").await?;
    let bravo = fixtures::company("Acme Law Partners", "acme-partners").await?;
    let bob = fixtures::user("Bob", "bob@acme-partners.test").await?;
    fixtures::member(bravo, bob.id, "Staff").await?;
    let staff = role(acme, "Staff").await?;
    let bravo_staff = role(bravo, "Staff").await?;
    let bravo_general = fixtures::general(bravo).await?;
    let leases = fixtures::folder(acme, None, "Leases", false).await?;

    refused(
        tenancy::within(acme, async |tx| {
            grant_role(tx, acme, leases, bravo_staff, "view").await
        })
        .await,
        "folder_grants_company_id_role_id_fkey",
    );
    // The grant cannot sit on another company's Folder either.
    refused(
        tenancy::within(acme, async |tx| {
            grant_role(tx, acme, bravo_general, staff, "view").await
        })
        .await,
        "folder_grants_only_on_their_own_list",
    );
    let id = str::ulid();
    refused(
        tenancy::within(acme, async |tx| {
            db::query!(
                tx,
                "INSERT INTO folder_grants (company_id, id, folder_id, user_id, level)
                 VALUES ({acme}, {id}, {leases}, {bob.id}, 'view')"
            )
            .insert()
            .await
        })
        .await,
        "folder_grants_company_id_user_id_fkey",
    );
    refused(
        tenancy::within(acme, async |tx| {
            db::query!(
                tx,
                "INSERT INTO folder_grants (company_id, id, folder_id, role_id, user_id, level)
                 VALUES ({acme}, {id}, {leases}, {staff}, {bob.id}, 'view')"
            )
            .insert()
            .await
        })
        .await,
        "folder_grants_one_grantee",
    );
    refused(
        tenancy::within(acme, async |tx| {
            db::query!(
                tx,
                "INSERT INTO folder_grants (company_id, id, folder_id, level)
                 VALUES ({acme}, {id}, {leases}, 'view')"
            )
            .insert()
            .await
        })
        .await,
        "folder_grants_one_grantee",
    );
    refused(
        tenancy::within(acme, async |tx| {
            grant_role(tx, acme, leases, staff, "admin").await
        })
        .await,
        "folder_grants_level_check",
    );
    tenancy::within(acme, async |tx| {
        grant_role(tx, acme, leases, staff, "view").await
    })
    .await?;
    refused(
        tenancy::within(acme, async |tx| {
            grant_role(tx, acme, leases, staff, "manage").await
        })
        .await,
        "folder_grants_one_per_role",
    );

    Ok(())
}

#[laravel::test]
async fn grants_sit_only_on_top_level_and_restricted_folders(
    _app: Application,
) -> laravel::Result<()> {
    let acme = fixtures::company("Acme Law", "acme").await?;
    let staff = role(acme, "Staff").await?;
    let clients = fixtures::folder(acme, None, "Clients", false).await?;
    let reyes = fixtures::folder(acme, Some(clients), "Reyes", false).await?;
    let suppliers = fixtures::folder(acme, None, "Suppliers", false).await?;
    fixtures::grant_role(acme, suppliers, "Staff", "view").await?;

    refused(
        tenancy::within(acme, async |tx| {
            grant_role(tx, acme, reyes, staff, "view").await
        })
        .await,
        "folder_grants_only_on_their_own_list",
    );
    // Restricted, it has a list of its own and may be granted.
    let grant = tenancy::within(acme, async |tx| {
        restrict(tx, reyes, true).await?;
        grant_role(tx, acme, reyes, staff, "contribute").await
    })
    .await?;
    // It cannot follow Clients again while it has grants of its own.
    refused(
        tenancy::within(acme, async |tx| restrict(tx, reyes, false).await).await,
        "folder_grants_only_on_their_own_list",
    );
    let unrestricted = tenancy::within(acme, async |tx| {
        db::query!(tx, "DELETE FROM folder_grants WHERE id = {grant}")
            .delete()
            .await?;
        restrict(tx, reyes, false).await
    })
    .await?;
    assert_eq!(unrestricted, 1);
    // A top-level Folder with grants cannot move under another until they go.
    refused(
        tenancy::within(acme, async |tx| move_to(tx, suppliers, Some(clients)).await).await,
        "folder_grants_only_on_their_own_list",
    );

    Ok(())
}

/// Every Folder knows whose list applies to it, after every kind of change,
/// down every level, whatever a writer tries to set.
#[laravel::test]
async fn each_folder_follows_the_right_list(_app: Application) -> laravel::Result<()> {
    let acme = fixtures::company("Acme Law", "acme").await?;

    tenancy::within(acme, async |tx| {
        let top = create(tx, acme, None, "Clients", false).await?;
        let middle = create(tx, acme, Some(top), "Reyes", false).await?;
        let bottom = create(tx, acme, Some(middle), "2026", false).await?;
        let other = create(tx, acme, None, "Suppliers", false).await?;
        assert_eq!(list_of(tx, top).await?, top);
        assert_eq!(list_of(tx, middle).await?, top);
        assert_eq!(list_of(tx, bottom).await?, top);

        // Restricted: its own list, and the Folder below follows it.
        restrict(tx, middle, true).await?;
        assert_eq!(list_of(tx, middle).await?, middle);
        assert_eq!(list_of(tx, bottom).await?, middle);

        // Moved while Restricted: still its own.
        move_to(tx, middle, Some(other)).await?;
        assert_eq!(list_of(tx, middle).await?, middle);
        assert_eq!(list_of(tx, bottom).await?, middle);

        // No longer Restricted: it and the Folder below follow Suppliers.
        restrict(tx, middle, false).await?;
        assert_eq!(list_of(tx, middle).await?, other);
        assert_eq!(list_of(tx, bottom).await?, other);

        // Moved to the top: its own list again.
        move_to(tx, middle, None).await?;
        assert_eq!(list_of(tx, middle).await?, middle);
        assert_eq!(list_of(tx, bottom).await?, middle);

        // A Restricted Folder lower down keeps its own through all of it.
        let sealed = create(tx, acme, Some(bottom), "Sealed", true).await?;
        assert_eq!(list_of(tx, sealed).await?, sealed);
        move_to(tx, middle, Some(top)).await?;
        assert_eq!(list_of(tx, bottom).await?, top);
        assert_eq!(list_of(tx, sealed).await?, sealed);

        // Whatever a writer sets, the database decides.
        db::query!(
            tx,
            "UPDATE folders SET acl_folder_id = {other} WHERE id = {bottom}"
        )
        .update()
        .await?;
        assert_eq!(list_of(tx, bottom).await?, top);
        let id = str::ulid();
        db::query!(
            tx,
            "INSERT INTO folders (company_id, id, parent_id, name, acl_folder_id)
             VALUES ({acme}, {id}, {bottom}, 'Notes', {other})"
        )
        .insert()
        .await?;
        assert_eq!(list_of(tx, id).await?, top);
        Ok(())
    })
    .await
}

#[laravel::test]
async fn a_filed_document_is_always_in_a_folder_of_its_company(
    _app: Application,
) -> laravel::Result<()> {
    let acme = fixtures::company("Acme Law", "acme").await?;
    let bravo = fixtures::company("Acme Law Partners", "acme-partners").await?;
    let alice = fixtures::user("Alice", "alice@acme.test").await?;
    fixtures::member(acme, alice.id, "Admin").await?;
    let document = fixtures::document(acme, "Lease, Unit 3B", alice.id).await?;
    let general = fixtures::general(acme).await?;
    let bravo_general = fixtures::general(bravo).await?;
    let leases = fixtures::folder(acme, None, "Leases", false).await?;
    fixtures::folder(acme, Some(leases), "2026", false).await?;
    // Typed, so only the Folder is missing (W2.3).
    let contract = fixtures::preset_type(acme, "contract").await?;

    refused(
        tenancy::within(acme, async |tx| {
            db::query!(
                tx,
                "UPDATE documents SET status = 'filed', document_type_id = {contract} WHERE id = {document}"
            )
            .update()
            .await
        })
        .await,
        "documents_filed_in_a_folder",
    );
    refused(
        tenancy::within(acme, async |tx| {
            db::query!(
                tx,
                "UPDATE documents SET status = 'filed', document_type_id = {contract}, folder_id = {bravo_general}
                 WHERE id = {document}"
            )
            .update()
            .await
        })
        .await,
        "documents_folder_fkey",
    );

    // Filed, its Folder cannot be deleted, nor one with a Folder inside.
    fixtures::file(acme, document, general).await?;
    for (folder, reason) in [
        (general, "documents_folder_fkey"),
        (leases, "folders_company_id_parent_id_fkey"),
    ] {
        refused(
            tenancy::within(acme, async |tx| {
                db::query!(tx, "DELETE FROM folders WHERE id = {folder}")
                    .delete()
                    .await
            })
            .await,
            reason,
        );
    }

    Ok(())
}

/// Each person's level on each Folder they can see, as `name:level`.
async fn levels(company: Ulid, user: i64) -> laravel::Result<Vec<String>> {
    tenancy::within(company, async |tx| {
        let rows = db::query!(
            tx,
            "SELECT f.name || ':' || a.level_rank AS seen
             FROM folder_access({user}) a
             JOIN folders f ON f.id = a.folder_id
             ORDER BY f.name"
        )
        .select()
        .await?;
        rows.iter()
            .map(|row| row.try_get::<String>("seen"))
            .collect()
    })
    .await
}

/// The levels the database gives: an admin manages every Folder; anyone
/// else holds the highest of their own grant and their role's on the
/// Folder's list; a Restricted folder ignores the list above it; someone
/// outside the company holds nothing.
#[laravel::test]
async fn each_person_holds_their_highest_level(_app: Application) -> laravel::Result<()> {
    let acme = fixtures::company("Acme Law", "acme").await?;
    let bravo = fixtures::company("Acme Law Partners", "acme-partners").await?;
    let mut people = Vec::new();
    for (name, role) in [("Ana", "Admin"), ("Sam", "Staff"), ("Vic", "Viewer")] {
        let user = fixtures::user(name, &format!("{}@acme.test", name.to_lowercase())).await?;
        fixtures::member(acme, user.id, role).await?;
        people.push(user.id);
    }
    let [ana, sam, vic] = [people[0], people[1], people[2]];
    let bob = fixtures::user("Bob", "bob@acme-partners.test").await?;
    fixtures::member(bravo, bob.id, "Admin").await?;

    let clients = fixtures::folder(acme, None, "Clients", false).await?;
    fixtures::folder(acme, Some(clients), "Reyes", false).await?;
    let sealed = fixtures::folder(acme, Some(clients), "Sealed", true).await?;
    fixtures::grant_role(acme, clients, "Staff", "view").await?;
    fixtures::grant_person(acme, clients, sam, "contribute").await?;
    fixtures::grant_role(acme, clients, "Viewer", "manage").await?;
    fixtures::grant_person(acme, sealed, vic, "view").await?;

    assert_eq!(
        levels(acme, ana).await?,
        ["Clients:3", "General:3", "Reyes:3", "Sealed:3"]
    );
    // Staff view Clients, Sam contributes himself: the higher counts, and
    // Reyes follows Clients. Sealed is Restricted and not his.
    assert_eq!(
        levels(acme, sam).await?,
        ["Clients:2", "General:2", "Reyes:2"]
    );
    assert_eq!(
        levels(acme, vic).await?,
        ["Clients:3", "General:1", "Reyes:3", "Sealed:1"]
    );
    // Bob is no member of Acme; inside Acme he holds nothing, and Acme's
    // Folders are not among his in Bravo.
    assert_eq!(levels(acme, bob.id).await?, Vec::<String>::new());
    assert_eq!(levels(bravo, bob.id).await?, ["General:3"]);
    assert_eq!(levels(bravo, ana).await?, Vec::<String>::new());

    Ok(())
}

#[laravel::test]
async fn each_company_sees_only_its_own_folders_and_grants(
    _app: Application,
) -> laravel::Result<()> {
    let acme = fixtures::company("Acme Law", "acme").await?;
    let bravo = fixtures::company("Acme Law Partners", "acme-partners").await?;
    fixtures::folder(bravo, None, "Leases", false).await?;

    let counts = tenancy::within(acme, async |tx| {
        let folders: Option<i64> = db::query!(tx, "SELECT count(*) FROM folders")
            .scalar()
            .await?;
        let grants: Option<i64> = db::query!(tx, "SELECT count(*) FROM folder_grants")
            .scalar()
            .await?;
        Ok((folders, grants))
    })
    .await?;
    // Acme's General Folder and its two grants, nothing of Bravo's.
    assert_eq!(counts, (Some(1), Some(2)));

    Ok(())
}

/// With no company set, the access check fails like any company query: it
/// never answers "nothing" for a company it cannot tell.
#[laravel::test]
async fn folder_access_needs_a_company(_app: Application) -> laravel::Result<()> {
    let acme = fixtures::company("Acme Law", "acme").await?;
    let ana = fixtures::user("Ana", "ana@acme.test").await?;
    fixtures::member(acme, ana.id, "Admin").await?;

    let result = db::transaction(async |tx| {
        db::query!(tx, "SET LOCAL ROLE recordant_app")
            .statement()
            .await?;
        let seen = db::query!(tx, "SELECT folder_id FROM folder_access({ana.id})")
            .select()
            .await;
        db::query!(tx, "SET LOCAL ROLE NONE").statement().await?;
        seen
    })
    .await;
    refused(result, "no company is set");

    Ok(())
}
