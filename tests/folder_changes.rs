//! W2.7 (D-151): changing who can open a Folder. Grants, the Restricted
//! mark and moving a Folder need Manage on everything involved and a recent
//! password re-entry (W1.9); a Folder that gets a list of its own starts
//! from a copy of the one it followed, and one that loses its list loses its
//! grants. Moving a Document needs Manage where it is and Contribute where
//! it goes, and changes who can open it at once. Every change is in the
//! Activity log; a level someone lacks is refused and in the Security log.

mod support;

use app::folders::{
    self, CANNOT_FILE_THERE, FOLLOWS_ABOVE, INSIDE_ITSELF, NAME_TAKEN, UNKNOWN_GRANTEE,
};
use app::models::User;
use app::reentry::NEEDED;
use app::tenancy;
use app::testing::fixtures;
use laravel::db;
use laravel::str::Ulid;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::folders::{Office, in_a, logged, office, refused};

/// Working in company A, with the password typed a moment ago.
fn reentered(office: &Office) -> Value {
    json!({
        "company_id": office.pair.a.company.to_string(),
        "reentry.confirmed_at": laravel::now().timestamp().as_second(),
    })
}

/// The grants on `folder`'s own list, as (grantee, level), in a fixed order.
async fn list(folder: Ulid) -> laravel::Result<Vec<(String, String)>> {
    let rows = db::query!(
        "SELECT CASE WHEN g.role_id IS NOT NULL THEN 'role:' || r.name ELSE 'person:' || u.name END AS grantee,
                g.level
         FROM folder_grants g
         LEFT JOIN roles r ON r.company_id = g.company_id AND r.id = g.role_id
         LEFT JOIN users u ON u.id = g.user_id
         WHERE g.folder_id = {folder}
         ORDER BY 1"
    )
    .select()
    .await?;
    rows.iter()
        .map(|row| Ok((row.try_get("grantee")?, row.try_get("level")?)))
        .collect()
}

fn entry(grantee: &str, level: &str) -> (String, String) {
    (grantee.to_owned(), level.to_owned())
}

/// The list a Folder follows.
async fn follows(folder: Ulid) -> laravel::Result<Option<Ulid>> {
    db::query!("SELECT acl_folder_id FROM folders WHERE id = {folder}")
        .scalar()
        .await
}

async fn role_id(company: Ulid, name: &str) -> laravel::Result<Ulid> {
    let id: Option<Ulid> =
        db::query!("SELECT id FROM roles WHERE company_id = {company} AND name = {name}")
            .scalar()
            .await?;
    id.ok_or_else(|| laravel::Error::msg("no such role"))
}

/// Whether `user` can open `folder`, by the database's own reckoning.
async fn opens(user: &User, folder: Ulid) -> laravel::Result<Option<i16>> {
    let company: Option<Ulid> = db::query!("SELECT company_id FROM folders WHERE id = {folder}")
        .scalar()
        .await?;
    tenancy::within(company.expect("the folder"), async |tx| {
        db::query!(
            tx,
            "SELECT level_rank FROM folder_access({user.id}) WHERE folder_id = {folder}"
        )
        .scalar()
        .await
    })
    .await
}

#[laravel::test]
async fn access_changes_need_a_reentry(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let viewer = role_id(office.pair.a.company, "Viewer").await?;
    let staff_grant = office.pair.a.grants[0];

    let refused_without = [
        app.post(format!("/folders/{}/grants", office.payroll))
            .acting_as(&office.jose)
            .with_session(in_a(&office))
            .form([
                ("grantee", format!("role:{viewer}")),
                ("level", "view".into()),
            ])
            .await,
        app.delete(format!(
            "/folders/{}/grants/{}",
            office.contracts, staff_grant
        ))
        .acting_as(&office.pair.both)
        .with_session(in_a(&office))
        .await,
        app.post(format!("/folders/{}/restricted", office.payroll))
            .acting_as(&office.jose)
            .with_session(in_a(&office))
            .form([("restricted", "no")])
            .await,
        app.post(format!("/folders/{}/move", office.payroll))
            .acting_as(&office.pair.both)
            .with_session(in_a(&office))
            .form([("parent", office.general.to_string())])
            .await,
    ];
    for response in refused_without {
        response.assert_invalid_messages(&[("reentry", NEEDED)]);
    }
    // Nothing changed, and nothing was logged.
    assert_eq!(
        list(office.payroll).await?,
        vec![entry("person:Jose Reyes", "manage")]
    );
    assert_eq!(
        list(office.contracts).await?,
        vec![
            entry("person:Maria Santos", "view"),
            entry("role:Staff", "contribute")
        ]
    );
    app.assert_database_has(
        "folders",
        json!({ "id": office.payroll, "parent_id": office.contracts, "restricted": true }),
    )
    .await;
    assert!(
        logged(office.pair.a.company, "folder.grant_changed")
            .await?
            .is_empty()
    );
    assert!(
        logged(office.pair.a.company, "folder.moved")
            .await?
            .is_empty()
    );
    Ok(())
}

#[laravel::test]
async fn a_manager_gives_changes_and_removes_access(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let viewer = role_id(a, "Viewer").await?;
    let grant_viewers = |level: &'static str| {
        app.post(format!("/folders/{}/grants", office.payroll))
            .acting_as(&office.jose)
            .with_session(reentered(&office))
            .form([
                ("grantee", format!("role:{viewer}")),
                ("level", level.into()),
            ])
    };

    // Vera, a Viewer, cannot open Payroll until Jose, who manages it, adds Viewers.
    assert_eq!(opens(&office.vera, office.payroll).await?, None);
    grant_viewers("view")
        .await
        .assert_redirect_to(format!("/folders?folder={}&tab=access", office.payroll));
    assert_eq!(opens(&office.vera, office.payroll).await?, Some(1));
    // Raised, then raised again to the same level: logged once each time it changed.
    grant_viewers("contribute").await.assert_redirect();
    grant_viewers("contribute").await.assert_redirect();
    assert_eq!(opens(&office.vera, office.payroll).await?, Some(2));
    assert_eq!(
        list(office.payroll).await?,
        vec![
            entry("person:Jose Reyes", "manage"),
            entry("role:Viewer", "contribute")
        ]
    );
    let viewers = json!({ "role_id": viewer, "name": "Viewer" });
    assert_eq!(
        logged(a, "folder.grant_changed").await?,
        vec![
            (
                office.payroll,
                office.jose.id,
                json!({ "grantee": viewers, "old": null, "new": "view" })
            ),
            (
                office.payroll,
                office.jose.id,
                json!({ "grantee": viewers, "old": "view", "new": "contribute" })
            ),
        ]
    );

    // A person is given access the same way.
    app.post(format!("/folders/{}/grants", office.payroll))
        .acting_as(&office.jose)
        .with_session(reentered(&office))
        .form([
            ("grantee", format!("person:{}", office.pia.id)),
            ("level", "manage".into()),
        ])
        .await
        .assert_redirect();
    assert_eq!(opens(&office.pia, office.payroll).await?, Some(3));

    // Removing a grant takes the access away at once.
    let grant: Option<Ulid> = db::query!(
        "SELECT id FROM folder_grants WHERE folder_id = {office.payroll} AND role_id = {viewer}"
    )
    .scalar()
    .await?;
    let grant = grant.expect("the Viewers' grant");
    app.delete(format!("/folders/{}/grants/{grant}", office.payroll))
        .acting_as(&office.jose)
        .with_session(reentered(&office))
        .await
        .assert_redirect_to(format!("/folders?folder={}&tab=access", office.payroll));
    assert_eq!(opens(&office.vera, office.payroll).await?, None);
    let removed = logged(a, "folder.grant_changed").await?;
    assert_eq!(
        removed.last(),
        Some(&(
            office.payroll,
            office.jose.id,
            json!({ "grantee": viewers, "old": "contribute", "new": null })
        ))
    );
    Ok(())
}

#[laravel::test]
async fn access_changes_take_manage_on_the_folder(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let viewer = role_id(a, "Viewer").await?;
    let staff_grant = office.pair.a.grants[0];

    // Jose contributes to Contracts: he may not change who opens it.
    app.post(format!("/folders/{}/grants", office.contracts))
        .acting_as(&office.jose)
        .with_session(reentered(&office))
        .form([
            ("grantee", format!("role:{viewer}")),
            ("level", "view".into()),
        ])
        .await
        .assert_forbidden();
    app.delete(format!(
        "/folders/{}/grants/{staff_grant}",
        office.contracts
    ))
    .acting_as(&office.jose)
    .with_session(reentered(&office))
    .await
    .assert_forbidden();
    // Nor mark it Restricted, nor move it.
    app.post(format!("/folders/{}/restricted", office.contracts))
        .acting_as(&office.jose)
        .with_session(reentered(&office))
        .form([("restricted", "yes")])
        .await
        .assert_forbidden();
    app.post(format!("/folders/{}/move", office.contracts))
        .acting_as(&office.jose)
        .with_session(reentered(&office))
        .form([("parent", office.payroll.to_string())])
        .await
        .assert_forbidden();
    // Vera cannot open it at all: to her it does not exist.
    app.post(format!("/folders/{}/grants", office.contracts))
        .acting_as(&office.vera)
        .with_session(reentered(&office))
        .form([
            ("grantee", format!("role:{viewer}")),
            ("level", "view".into()),
        ])
        .await
        .assert_not_found();

    assert_eq!(
        list(office.contracts).await?,
        vec![
            entry("person:Maria Santos", "view"),
            entry("role:Staff", "contribute")
        ]
    );
    assert_eq!(
        refused("folder:manage").await?,
        vec![(Some(office.jose.id), Some(a)); 4]
    );
    Ok(())
}

#[laravel::test]
async fn a_grant_names_someone_of_the_company_on_a_folder_with_its_own_list(
    app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let leases = fixtures::folder(a, Some(office.contracts), "Leases", false).await?;
    let b_staff = role_id(office.pair.b.company, "Staff").await?;
    let b_colleague = User::with_email(office.pair.b.colleague_email)
        .await?
        .ok_or_else(|| laravel::Error::msg("no colleague in B"))?;
    let grant = |folder: Ulid, grantee: String| {
        app.post(format!("/folders/{folder}/grants"))
            .acting_as(&office.pair.both)
            .with_session(reentered(&office))
            .from("/folders")
            .form([("grantee", grantee), ("level", "view".into())])
    };

    // Leases follows Contracts: its access is changed there.
    grant(leases, format!("person:{}", office.vera.id))
        .await
        .assert_invalid_messages(&[("grantee", FOLLOWS_ABOVE)]);
    // A role or person of company B is no one here; nor is a made-up one.
    for grantee in [
        format!("role:{b_staff}"),
        format!("person:{}", b_colleague.id),
        format!("role:{}", laravel::str::ulid()),
        "person:999999".to_owned(),
        "team:accounting".to_owned(),
        "role:not-an-id".to_owned(),
    ] {
        grant(office.contracts, grantee)
            .await
            .assert_invalid_messages(&[("grantee", UNKNOWN_GRANTEE)]);
    }
    app.assert_database_missing("folder_grants", json!({ "folder_id": leases }))
        .await;
    assert_eq!(
        list(office.contracts).await?,
        vec![
            entry("person:Maria Santos", "view"),
            entry("role:Staff", "contribute")
        ]
    );

    // A grant is removed only from the Folder it is on, and B's not at all.
    let b_grant = office.pair.b.grants[0];
    let a_grant = office.pair.a.grants[0];
    for uri in [
        format!("/folders/{}/grants/{b_grant}", office.contracts),
        format!("/folders/{}/grants/{a_grant}", office.payroll),
    ] {
        app.delete(uri)
            .acting_as(&office.pair.both)
            .with_session(reentered(&office))
            .await
            .assert_not_found();
    }
    app.assert_database_has("folder_grants", json!({ "id": a_grant }))
        .await;
    app.assert_database_has("folder_grants", json!({ "id": b_grant }))
        .await;
    Ok(())
}

#[laravel::test]
async fn restricting_copies_the_list_and_lifting_it_drops_it(
    app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let leases = fixtures::folder(a, Some(office.contracts), "Leases", false).await?;
    let restrict = |value: &'static str| {
        app.post(format!("/folders/{leases}/restricted"))
            .acting_as(&office.pair.both)
            .with_session(reentered(&office))
            .form([("restricted", value)])
    };

    // Lifting it hands it to Contracts, so it takes Manage there: Jose
    // manages Payroll but only contributes to Contracts.
    app.post(format!("/folders/{}/restricted", office.payroll))
        .acting_as(&office.jose)
        .with_session(reentered(&office))
        .form([("restricted", "no")])
        .await
        .assert_forbidden();
    assert_eq!(follows(office.payroll).await?, Some(office.payroll));
    assert_eq!(follows(leases).await?, Some(office.contracts));
    restrict("yes")
        .await
        .assert_redirect_to(format!("/folders?folder={leases}&tab=access"));
    assert_eq!(follows(leases).await?, Some(leases));
    assert_eq!(
        list(leases).await?,
        vec![
            entry("person:Maria Santos", "view"),
            entry("role:Staff", "contribute")
        ]
    );
    // Its own list now: a change on Contracts no longer reaches it.
    app.delete(format!(
        "/folders/{}/grants/{}",
        office.contracts, office.pair.a.grants[0]
    ))
    .acting_as(&office.pair.both)
    .with_session(reentered(&office))
    .await
    .assert_redirect();
    assert_eq!(opens(&office.pia, office.contracts).await?, None);
    assert_eq!(opens(&office.pia, leases).await?, Some(2));

    // Lifted, it follows Contracts again: Pia loses it with Contracts.
    restrict("no").await.assert_redirect();
    assert_eq!(follows(leases).await?, Some(office.contracts));
    assert!(list(leases).await?.is_empty());
    assert_eq!(opens(&office.pia, leases).await?, None);

    let changes: Vec<_> = logged(a, "folder.restricted_changed")
        .await?
        .into_iter()
        .map(|(folder, _, payload)| (folder, payload))
        .collect();
    assert_eq!(
        changes,
        vec![
            (leases, json!({ "old": false, "new": true })),
            (leases, json!({ "old": true, "new": false })),
        ]
    );
    // The copy and the drop are each in the log, grant by grant.
    // One change logs its grants in no order to rely on: ids made in the same
    // millisecond sort by chance.
    let mut on_leases: Vec<_> = logged(a, "folder.grant_changed")
        .await?
        .into_iter()
        .filter(|(folder, _, _)| *folder == leases)
        .map(|(_, _, payload)| (payload["old"].clone(), payload["new"].clone()))
        .collect();
    assert_eq!(on_leases.len(), 4);
    for change in on_leases.chunks_mut(2) {
        change.sort_by_key(|(old, new)| (old.to_string(), new.to_string()));
    }
    assert_eq!(
        on_leases,
        vec![
            // Copied when it was restricted, and dropped when that was lifted.
            (Value::Null, json!("contribute")),
            (Value::Null, json!("view")),
            (json!("contribute"), Value::Null),
            (json!("view"), Value::Null),
        ]
    );

    Ok(())
}

#[laravel::test]
async fn moving_a_folder_changes_whose_list_it_follows(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let leases = fixtures::folder(a, Some(office.contracts), "Leases", false).await?;
    let taxes = fixtures::folder(a, None, "Taxes", false).await?;
    fixtures::grant_person(a, taxes, office.vera.id, "view").await?;
    let move_to = |folder: Ulid, parent: String| {
        app.post(format!("/folders/{folder}/move"))
            .acting_as(&office.pair.both)
            .with_session(reentered(&office))
            .from("/folders")
            .form([("parent", parent)])
    };

    // Never into itself, or a Folder inside it.
    for parent in [office.contracts, office.payroll, leases] {
        move_to(office.contracts, parent.to_string())
            .await
            .assert_invalid_messages(&[("parent", INSIDE_ITSELF)]);
    }
    // Never beside a Folder of the same name.
    let other_payroll = fixtures::folder(a, None, "payroll", false).await?;
    move_to(other_payroll, office.contracts.to_string())
        .await
        .assert_invalid_messages(&[("parent", NAME_TAKEN)]);
    // B's Folder is not a place in A.
    move_to(taxes, office.pair.b.folders[0].to_string())
        .await
        .assert_not_found();
    assert_eq!(follows(taxes).await?, Some(taxes));

    // To the top, Leases gets its own list: a copy of Contracts'.
    move_to(leases, String::new())
        .await
        .assert_redirect_to(format!("/folders?folder={leases}&tab=access"));
    assert_eq!(follows(leases).await?, Some(leases));
    assert_eq!(
        list(leases).await?,
        vec![
            entry("person:Maria Santos", "view"),
            entry("role:Staff", "contribute")
        ]
    );

    // Into Contracts, Taxes loses its own list and follows Contracts: Vera,
    // who was on it, loses it, and Staff gain it.
    move_to(taxes, office.contracts.to_string())
        .await
        .assert_redirect();
    assert_eq!(follows(taxes).await?, Some(office.contracts));
    assert!(list(taxes).await?.is_empty());
    assert_eq!(opens(&office.vera, taxes).await?, None);
    assert_eq!(opens(&office.pia, taxes).await?, Some(2));

    // A Restricted Folder keeps its own list wherever it goes.
    move_to(office.payroll, office.general.to_string())
        .await
        .assert_redirect();
    assert_eq!(follows(office.payroll).await?, Some(office.payroll));
    assert_eq!(
        list(office.payroll).await?,
        vec![entry("person:Jose Reyes", "manage")]
    );

    let moves: Vec<_> = logged(a, "folder.moved")
        .await?
        .into_iter()
        .map(|(folder, _, payload)| (folder, payload))
        .collect();
    assert_eq!(
        moves,
        vec![
            (
                leases,
                json!({ "old_parent_id": office.contracts, "new_parent_id": null })
            ),
            (
                taxes,
                json!({ "old_parent_id": null, "new_parent_id": office.contracts })
            ),
            (
                office.payroll,
                json!({ "old_parent_id": office.contracts, "new_parent_id": office.general })
            ),
        ]
    );
    let vera_dropped = logged(a, "folder.grant_changed").await?.into_iter().any(|(folder, _, payload)| {
        folder == taxes
            && payload == json!({ "grantee": { "user_id": office.vera.id }, "old": "view", "new": null })
    });
    assert!(vera_dropped, "dropping Taxes' own list is logged");
    Ok(())
}

#[laravel::test]
async fn moving_a_folder_takes_manage_where_it_is_and_where_it_goes(
    app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let mine = fixtures::folder(a, None, "Jose's", false).await?;
    fixtures::grant_person(a, mine, office.jose.id, "manage").await?;

    // To the top is for company admins.
    app.post(format!("/folders/{}/move", office.payroll))
        .acting_as(&office.jose)
        .with_session(reentered(&office))
        .form([("parent", "")])
        .await
        .assert_forbidden();
    // Out of Contracts, which he only contributes to.
    app.post(format!("/folders/{}/move", office.payroll))
        .acting_as(&office.jose)
        .with_session(reentered(&office))
        .form([("parent", mine.to_string())])
        .await
        .assert_forbidden();
    // Into General, which he only contributes to.
    let inner = fixtures::folder(a, Some(mine), "Inner", false).await?;
    app.post(format!("/folders/{inner}/move"))
        .acting_as(&office.jose)
        .with_session(reentered(&office))
        .form([("parent", office.general.to_string())])
        .await
        .assert_forbidden();
    app.assert_database_has(
        "folders",
        json!({ "id": office.payroll, "parent_id": office.contracts }),
    )
    .await;
    app.assert_database_has("folders", json!({ "id": inner, "parent_id": mine }))
        .await;
    assert_eq!(
        refused("ability:admin").await?,
        vec![(Some(office.jose.id), Some(a))]
    );
    assert_eq!(
        refused("folder:manage").await?,
        vec![(Some(office.jose.id), Some(a)); 2]
    );

    // Between Folders he manages, he may.
    app.post(format!("/folders/{inner}/move"))
        .acting_as(&office.jose)
        .with_session(reentered(&office))
        .form([("parent", office.payroll.to_string())])
        .await
        .assert_redirect();
    app.assert_database_has(
        "folders",
        json!({ "id": inner, "parent_id": office.payroll }),
    )
    .await;
    Ok(())
}

#[laravel::test]
async fn moving_a_document_changes_who_can_open_it_at_once(
    app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let lease = *office.pair.a.documents.last().expect("the filed lease");
    let board = fixtures::folder(a, None, "Board", false).await?;
    fixtures::grant_role(a, board, "Staff", "view").await?;
    let move_doc = |user: &User, document: Ulid, folder: String| {
        app.post(format!("/documents/{document}/move"))
            .acting_as(user)
            .with_session(in_a(&office))
            .from("/folders")
            .form([("folder", folder)])
    };

    // Jose contributes to Contracts, where the lease is: moving it out takes Manage.
    move_doc(&office.jose, lease, office.payroll.to_string())
        .await
        .assert_forbidden();
    // Someone who cannot open it is told nothing.
    move_doc(&office.vera, lease, office.general.to_string())
        .await
        .assert_not_found();

    // An admin moves it into Payroll: Pia, Staff, loses it at once.
    let documents = |user: &User| {
        let user_id = user.id;
        async move {
            let count: Option<i64> = tenancy::within(a, async |tx| {
                db::query!(
                    tx,
                    "SELECT count(*) FROM documents d JOIN folder_access({user_id}) f ON f.folder_id = d.folder_id
                     WHERE d.id = {lease}"
                )
                .scalar()
                .await
            })
            .await?;
            Ok::<_, laravel::Error>(count.unwrap_or_default())
        }
    };
    assert_eq!(documents(&office.pia).await?, 1);
    move_doc(&office.pair.both, lease, office.payroll.to_string())
        .await
        .assert_redirect_to(format!("/folders?folder={}", office.payroll));
    assert_eq!(documents(&office.pia).await?, 0);
    assert_eq!(documents(&office.jose).await?, 1);
    assert_eq!(
        logged(a, "document.moved").await?,
        vec![(
            lease,
            office.pair.both.id,
            json!({ "old_folder_id": office.contracts, "new_folder_id": office.payroll })
        )]
    );

    // Jose manages Payroll now holding it, but may only file where he contributes.
    for folder in [
        board.to_string(),
        office.pair.b.folders[0].to_string(),
        laravel::str::ulid().to_string(),
        "General".to_owned(),
    ] {
        move_doc(&office.jose, lease, folder)
            .await
            .assert_invalid_messages(&[("folder", CANNOT_FILE_THERE)]);
    }
    move_doc(&office.jose, lease, office.general.to_string())
        .await
        .assert_redirect();
    app.assert_database_has(
        "documents",
        json!({ "id": lease, "folder_id": office.general }),
    )
    .await;

    // An Inbox item is in no Folder yet: it is filed, not moved.
    let inbox = office.pair.a.documents[0];
    move_doc(&office.pair.both, inbox, office.general.to_string())
        .await
        .assert_not_found();
    // B's Document is not A's to move.
    let b_lease = *office.pair.b.documents.last().expect("B's filed lease");
    move_doc(&office.pair.both, b_lease, office.general.to_string())
        .await
        .assert_not_found();
    Ok(())
}

/// The app takes its turn, and keeps the Folder something goes into, before
/// it looks at anything (D-176). Changes that come to nothing show it, as the
/// database then takes neither. That others really wait is shown by
/// `scripts/large/at-once.cjs`: a test is one transaction.
#[laravel::test]
async fn a_change_takes_its_turn_before_it_looks(_app: Application) -> laravel::Result<()> {
    // Its Folders are at the top, so making them took no turn.
    let company = fixtures::company("Lone Office", "lone").await?;
    let ana = fixtures::user("Ana", "ana@lone.test").await?.id;
    fixtures::member(company, ana, "Admin").await?;
    let ben = fixtures::user("Ben", "ben@lone.test").await?.id;
    fixtures::member(company, ben, "Staff").await?;
    let open = fixtures::folder(company, None, "Open", false).await?;
    fixtures::grant_person(company, open, ben, "manage").await?;
    let turn_taken = async || -> laravel::Result<Option<bool>> {
        db::query!(
            "SELECT EXISTS (
                 SELECT FROM pg_locks
                 WHERE locktype = 'advisory' AND pid = pg_backend_pid() AND objsubid = 1
                   AND (classid::bigint << 32) + objid::bigint
                       = hashtextextended('recordant.folders:' || {company}::text, 0))"
        )
        .scalar()
        .await
    };
    assert_eq!(turn_taken().await?, Some(false));
    folders::set_restricted(&app::testing::reentered(), company, ana, open, false).await?;
    assert_eq!(turn_taken().await?, Some(true));

    // The mark a lock leaves on a row stays though the move is refused. This
    // Folder is added with no reference checked, as each check locks too.
    let shut = laravel::str::ulid();
    db::query!("SET LOCAL session_replication_role = 'replica'")
        .statement()
        .await?;
    db::query!(
        "INSERT INTO folders (company_id, id, name, acl_folder_id)
         VALUES ({company}, {shut}, 'Shut', {shut})"
    )
    .insert()
    .await?;
    db::query!("SET LOCAL session_replication_role = 'origin'")
        .statement()
        .await?;
    let mark = async || -> laravel::Result<Option<String>> {
        db::query!("SELECT xmax::text FROM folders WHERE id = {shut}")
            .scalar()
            .await
    };
    let document = fixtures::document(company, "Lease", ana).await?;
    fixtures::file(company, document, open).await?;
    let unlocked = mark().await?;
    let moved = folders::move_document(company, ben, document, shut).await;
    assert!(moved.is_err(), "Ben cannot file there");
    assert_ne!(mark().await?, unlocked, "the Folder was not kept");
    Ok(())
}
