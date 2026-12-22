//! W1.8 and W7.1: role changes. Only company admins change roles, never
//! their own; each change is logged with old and new values; another
//! company's members and roles are not found; a company always keeps an admin
//! who works there; the presets stay; an unchanged role logs nothing.

use app::abilities::{self, Abilities};
use app::models::User;
use app::testing::{fixtures, reentered};
use app::{invitations, members, roles, tenancy};
use laravel::db;
use laravel::str::Ulid;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

struct Company {
    id: Ulid,
    /// The Admin.
    rosa: User,
    /// Staff.
    ana: User,
}

async fn company(slug: &str) -> laravel::Result<Company> {
    let id = fixtures::company(slug, slug).await?;
    let rosa = colleague(id, "Rosa", &format!("rosa@{slug}.test"), "Admin").await?;
    let ana = colleague(id, "Ana", &format!("ana@{slug}.test"), "Staff").await?;
    Ok(Company { id, rosa, ana })
}

async fn colleague(company: Ulid, name: &str, email: &str, role: &str) -> laravel::Result<User> {
    let user = fixtures::user(name, email).await?;
    fixtures::member(company, user.id, role).await?;
    Ok(user)
}

async fn role(company: Ulid, name: &str) -> laravel::Result<Ulid> {
    let id: Option<Ulid> =
        db::query!("SELECT id FROM roles WHERE company_id = {company} AND name = {name}")
            .scalar()
            .await?;
    Ok(id.expect("the role exists"))
}

async fn role_of(company: Ulid, user: &User) -> laravel::Result<String> {
    let name: Option<String> = db::query!(
        "SELECT r.name FROM memberships m JOIN roles r ON r.company_id = m.company_id AND r.id = m.role_id
         WHERE m.company_id = {company} AND m.user_id = {user.id}"
    )
    .scalar()
    .await?;
    Ok(name.expect("a member"))
}

/// The company's role-change log entries, oldest first.
async fn log(company: Ulid) -> laravel::Result<Vec<(String, i64, Value)>> {
    let rows = db::query!(
        "SELECT l.action, l.actor_id, p.payload::text AS detail
         FROM activity_log l LEFT JOIN activity_payloads p ON p.company_id = l.company_id AND p.entry_id = l.id
         WHERE l.company_id = {company} AND (l.action = 'member.role_changed' OR l.action LIKE 'role.%')
         ORDER BY (SELECT c.position FROM activity_chain c WHERE c.company_id = l.company_id AND c.entry_id = l.id)"
    )
    .select()
    .await?;
    rows.iter()
        .map(|row| {
            let detail: String = row.try_get("detail")?;
            Ok((
                row.try_get("action")?,
                row.try_get("actor_id")?,
                serde_json::from_str(&detail).expect("json"),
            ))
        })
        .collect()
}

#[track_caller]
fn refused<T: std::fmt::Debug>(result: laravel::Result<T>, status: u16) {
    match result {
        Ok(value) => panic!("expected {status}, but it succeeded: {value:?}"),
        Err(error) => assert_eq!(error.status().as_u16(), status, "{error:#}"),
    }
}

/// The change was refused with this message.
#[track_caller]
fn says<T: std::fmt::Debug>(result: laravel::Result<T>, message: &str) {
    let error = format!("{:?}", result.expect_err("expected a refusal"));
    assert!(error.contains(message), "{error}");
}

/// The database refused, for this reason.
#[track_caller]
fn because<T: std::fmt::Debug>(result: laravel::Result<T>, reason: &str) {
    let error = format!("{:#}", result.expect_err("expected a refusal"));
    assert!(error.contains(reason), "{error}");
}

#[laravel::test]
async fn an_admin_moves_a_member_and_the_log_has_old_and_new(
    _app: Application,
) -> laravel::Result<()> {
    let c = company("dela-cruz").await?;
    let viewer = role(c.id, "Viewer").await?;
    let staff = role(c.id, "Staff").await?;

    roles::change_member_role(&reentered(), c.id, c.rosa.id, c.ana.id, viewer).await?;

    assert_eq!(role_of(c.id, &c.ana).await?, "Viewer");
    assert_eq!(abilities::of(c.id, c.ana.id).await?.names(), ["use"]);
    assert_eq!(
        log(c.id).await?,
        [(
            "member.role_changed".to_owned(),
            c.rosa.id,
            json!({
                "user_id": c.ana.id,
                "old": { "role_id": staff.to_string(), "name": "Staff", "abilities": ["use", "download"] },
                "new": { "role_id": viewer.to_string(), "name": "Viewer", "abilities": ["use"] },
            })
        )]
    );

    Ok(())
}

#[laravel::test]
async fn an_admin_changes_what_a_role_allows_and_the_log_has_old_and_new(
    _app: Application,
) -> laravel::Result<()> {
    let c = company("dela-cruz").await?;
    let staff = role(c.id, "Staff").await?;

    let without_download = Abilities::from_names(["use"])?;
    roles::change(
        &reentered(),
        c.id,
        c.rosa.id,
        staff,
        "Staff",
        without_download,
    )
    .await?;

    assert_eq!(abilities::of(c.id, c.ana.id).await?.names(), ["use"]);
    assert_eq!(
        log(c.id).await?,
        [(
            "role.abilities_changed".to_owned(),
            c.rosa.id,
            json!({ "name": "Staff", "old": ["use", "download"], "new": ["use"] })
        )]
    );

    // The same abilities, or the role someone has, again: nothing changes,
    // nothing is logged.
    roles::change(
        &reentered(),
        c.id,
        c.rosa.id,
        staff,
        "Staff",
        without_download,
    )
    .await?;
    roles::change_member_role(&reentered(), c.id, c.rosa.id, c.ana.id, staff).await?;
    assert_eq!(log(c.id).await?.len(), 1);

    Ok(())
}

#[laravel::test]
async fn only_admins_change_roles(_app: Application) -> laravel::Result<()> {
    let c = company("dela-cruz").await?;
    let admin = role(c.id, "Admin").await?;
    let staff = role(c.id, "Staff").await?;

    refused(
        roles::change_member_role(&reentered(), c.id, c.ana.id, c.ana.id, admin).await,
        403,
    );
    refused(
        roles::change(
            &reentered(),
            c.id,
            c.ana.id,
            staff,
            "Staff",
            Abilities::from_names(["use", "admin"])?,
        )
        .await,
        403,
    );

    assert_eq!(role_of(c.id, &c.ana).await?, "Staff");
    assert_eq!(
        abilities::of(c.id, c.ana.id).await?.names(),
        ["use", "download"]
    );
    assert!(log(c.id).await?.is_empty());

    Ok(())
}

/// Another company's role and members do not exist here, even for an admin
/// who works in both companies.
#[laravel::test]
async fn another_companys_roles_and_members_are_not_found(
    _app: Application,
) -> laravel::Result<()> {
    let a = company("dela-cruz").await?;
    let b = company("dela-cruz-corp").await?;
    fixtures::member(b.id, a.rosa.id, "Admin").await?;
    let b_viewer = role(b.id, "Viewer").await?;
    let b_staff = role(b.id, "Staff").await?;
    let a_viewer = role(a.id, "Viewer").await?;

    refused(
        roles::change_member_role(&reentered(), a.id, a.rosa.id, a.ana.id, b_viewer).await,
        404,
    );
    refused(
        roles::change_member_role(&reentered(), a.id, a.rosa.id, b.ana.id, a_viewer).await,
        404,
    );
    refused(
        roles::change(
            &reentered(),
            a.id,
            a.rosa.id,
            b_staff,
            "Staff",
            Abilities::NONE,
        )
        .await,
        404,
    );

    assert_eq!(role_of(b.id, &b.ana).await?, "Staff");
    assert_eq!(
        abilities::of(b.id, b.ana.id).await?.names(),
        ["use", "download"]
    );
    assert!(log(a.id).await?.is_empty());
    assert!(log(b.id).await?.is_empty());

    Ok(())
}

/// Nobody changes their own role (D-165), and so the last admin stays one:
/// the Admin role itself never changes, and a role of the company's own that
/// is the only one with `admin` in use keeps it.
#[laravel::test]
async fn a_company_keeps_at_least_one_admin(_app: Application) -> laravel::Result<()> {
    let c = company("dela-cruz").await?;
    let admin = role(c.id, "Admin").await?;
    let staff = role(c.id, "Staff").await?;
    let plain = Abilities::from_names(["use"])?;

    says(
        roles::change_member_role(&reentered(), c.id, c.rosa.id, c.rosa.id, staff).await,
        roles::ONESELF,
    );
    says(
        roles::change(&reentered(), c.id, c.rosa.id, admin, "Admin", plain).await,
        roles::ADMIN_FIXED,
    );
    says(
        roles::change(
            &reentered(),
            c.id,
            c.rosa.id,
            admin,
            "Boss",
            Abilities::from_names(["use", "download", "export", "admin", "inbox_review"])?,
        )
        .await,
        roles::ADMIN_FIXED,
    );
    assert!(
        log(c.id).await?.is_empty(),
        "a refused change is not logged"
    );

    // A second admin, by a role of the company's own; then the first admin
    // steps down by the second one's hand.
    let head = roles::create(
        &reentered(),
        c.id,
        c.rosa.id,
        "Head",
        Abilities::from_names(["use", "admin"])?,
    )
    .await?;
    roles::change_member_role(&reentered(), c.id, c.rosa.id, c.ana.id, head).await?;
    roles::change_member_role(&reentered(), c.id, c.ana.id, c.rosa.id, staff).await?;
    assert_eq!(role_of(c.id, &c.rosa).await?, "Staff");

    // Ana is the last, and her role cannot lose `admin`.
    says(
        roles::change(&reentered(), c.id, c.ana.id, head, "Head", plain).await,
        roles::LAST_ADMIN,
    );
    assert!(
        abilities::of(c.id, c.ana.id)
            .await?
            .names()
            .contains(&"admin")
    );

    Ok(())
}

/// A deactivated admin does not count as one who keeps the company running.
#[laravel::test]
async fn a_deactivated_admin_is_not_the_one_a_company_keeps(
    _app: Application,
) -> laravel::Result<()> {
    let c = company("dela-cruz").await?;
    let head = roles::create(
        &reentered(),
        c.id,
        c.rosa.id,
        "Head",
        Abilities::from_names(["use", "admin"])?,
    )
    .await?;
    roles::change_member_role(&reentered(), c.id, c.rosa.id, c.ana.id, head).await?;
    members::deactivate(&reentered(), c.id, c.ana.id, c.rosa.id).await?;

    let plain = Abilities::from_names(["use"])?;
    says(
        roles::change(&reentered(), c.id, c.ana.id, head, "Head", plain).await,
        roles::LAST_ADMIN,
    );
    Ok(())
}

#[laravel::test]
async fn an_admin_adds_renames_and_deletes_a_role(_app: Application) -> laravel::Result<()> {
    let c = company("dela-cruz").await?;
    let clerk = roles::create(
        &reentered(),
        c.id,
        c.rosa.id,
        "  Records clerk ",
        Abilities::from_names(["download"])?,
    )
    .await?;
    assert_eq!(role(c.id, "Records clerk").await?, clerk);
    roles::change(
        &reentered(),
        c.id,
        c.rosa.id,
        clerk,
        "Archivist",
        Abilities::from_names(["export"])?,
    )
    .await?;
    roles::delete(&reentered(), c.id, c.rosa.id, clerk).await?;

    // `use` is always there, whatever was sent.
    let rosa = c.rosa.id;
    assert_eq!(
        log(c.id).await?,
        [
            (
                "role.created".to_owned(),
                rosa,
                json!({ "name": "Records clerk", "abilities": ["use", "download"] })
            ),
            (
                "role.renamed".to_owned(),
                rosa,
                json!({ "old": "Records clerk", "new": "Archivist" })
            ),
            (
                "role.abilities_changed".to_owned(),
                rosa,
                json!({ "name": "Archivist", "old": ["use", "download"], "new": ["use", "export"] })
            ),
            (
                "role.deleted".to_owned(),
                rosa,
                json!({ "name": "Archivist", "abilities": ["use", "export"] })
            ),
        ]
    );
    let left: Option<i64> = db::query!("SELECT count(*) FROM roles WHERE company_id = {c.id}")
        .scalar()
        .await?;
    assert_eq!(left, Some(3));
    Ok(())
}

#[laravel::test]
async fn a_role_someone_has_or_is_invited_to_is_not_deleted(
    _app: Application,
) -> laravel::Result<()> {
    let _mail = laravel::mail::fake();
    let c = company("dela-cruz").await?;
    let (id, rosa) = (c.id, c.rosa.id);
    let proof = reentered();
    let plain = Abilities::from_names(["use"])?;
    let staff = role(id, "Staff").await?;

    for preset in ["Admin", "Staff", "Viewer"] {
        let preset = role(id, preset).await?;
        says(
            roles::delete(&proof, id, rosa, preset).await,
            roles::PRESET_KEPT,
        );
    }
    // Renaming a preset does not make it the company's own.
    let viewer = role(id, "Viewer").await?;
    roles::change(&proof, id, rosa, viewer, "Guest", plain).await?;
    says(
        roles::delete(&proof, id, rosa, viewer).await,
        roles::PRESET_KEPT,
    );

    let clerk = roles::create(&proof, id, rosa, "Clerk", plain).await?;
    roles::change_member_role(&proof, id, rosa, c.ana.id, clerk).await?;
    says(roles::delete(&proof, id, rosa, clerk).await, roles::IN_USE);
    // Deactivating Ana keeps her role hers.
    members::deactivate(&proof, id, rosa, c.ana.id).await?;
    says(roles::delete(&proof, id, rosa, clerk).await, roles::IN_USE);

    roles::change_member_role(&proof, id, rosa, c.ana.id, staff).await?;
    invitations::send(&proof, id, &c.rosa, "pia@example.test", "Pia", clerk).await?;
    says(roles::delete(&proof, id, rosa, clerk).await, roles::IN_USE);
    let invitation: Option<Ulid> = db::query!("SELECT id FROM invitations WHERE company_id = {id}")
        .scalar()
        .await?;
    let invitation = invitation.expect("the invitation");
    invitations::cancel(id, rosa, invitation).await?;

    // The invitation's row stays, without its role; so does Ana's.
    let folder = fixtures::folder(id, None, "Finance", false).await?;
    fixtures::grant_role(id, folder, "Clerk", "manage").await?;
    roles::delete(&proof, id, rosa, clerk).await?;
    let kept: Option<bool> = db::query!(
        "SELECT role_id IS NULL AND NOT EXISTS (SELECT 1 FROM folder_grants WHERE role_id = {clerk})
         FROM invitations WHERE id = {invitation}"
    )
    .scalar()
    .await?;
    assert_eq!(kept, Some(true));
    Ok(())
}

/// Two admins who each take the other's role away at the very same moment
/// take turns, or the company would have none left. A test is one
/// transaction, so it looks for the mark a lock leaves on a role, which stays
/// though the change is refused.
#[laravel::test]
async fn changes_to_roles_take_turns(_app: Application) -> laravel::Result<()> {
    let c = company("dela-cruz").await?;
    let viewer = role(c.id, "Viewer").await?;
    let mark = async || -> laravel::Result<Option<String>> {
        db::query!("SELECT xmax::text FROM roles WHERE id = {viewer}")
            .scalar()
            .await
    };
    let unlocked = mark().await?;
    let plain = Abilities::from_names(["use"])?;
    says(
        roles::create(&reentered(), c.id, c.rosa.id, "Staff", plain).await,
        roles::NAME_TAKEN,
    );
    assert_ne!(mark().await?, unlocked, "no lock was taken");
    Ok(())
}

#[laravel::test]
async fn a_role_needs_a_usable_name_of_its_own(_app: Application) -> laravel::Result<()> {
    let c = company("dela-cruz").await?;
    let other = company("dela-cruz-corp").await?;
    let proof = reentered();
    let plain = Abilities::from_names(["use"])?;
    let long = "x".repeat(61);
    for (name, message) in [
        ("  ", "Give the role a name."),
        (long.as_str(), "Use up to 60 characters, on one line."),
        ("Records\nclerk", "Use up to 60 characters, on one line."),
        ("staff", roles::NAME_TAKEN),
    ] {
        says(
            roles::create(&proof, c.id, c.rosa.id, name, plain).await,
            message,
        );
    }
    // Another company's names are nobody's business here.
    roles::create(&proof, other.id, other.rosa.id, "Clerk", plain).await?;
    let clerk = roles::create(&proof, c.id, c.rosa.id, "Clerk", plain).await?;
    says(
        roles::change(&proof, c.id, c.rosa.id, clerk, "VIEWER", plain).await,
        roles::NAME_TAKEN,
    );
    let longest = "x".repeat(60);
    roles::change(&proof, c.id, c.rosa.id, clerk, &longest, plain).await?;
    roles::change(&proof, c.id, c.rosa.id, clerk, "clerk", plain).await?;

    db::query!(
        "INSERT INTO roles (company_id, id, name, abilities)
         SELECT {c.id}, lpad(n::text, 26, '0'), 'Role ' || n, ARRAY['use']
         FROM generate_series(1, 46) n"
    )
    .insert()
    .await?;
    says(
        roles::create(&proof, c.id, c.rosa.id, "One more", plain).await,
        roles::TOO_MANY,
    );
    Ok(())
}

/// The database holds the presets and the Admin role as they are, even for
/// a query of ours that forgot to ask.
#[laravel::test]
async fn the_database_keeps_the_presets(_app: Application) -> laravel::Result<()> {
    let c = company("dela-cruz").await?;
    let admin = role(c.id, "Admin").await?;
    let staff = role(c.id, "Staff").await?;
    let gone = tenancy::within(c.id, async |tx| {
        db::query!(tx, "DELETE FROM roles WHERE id = {staff}")
            .delete()
            .await
    })
    .await;
    because(gone, "a preset role is never deleted");
    let renamed = tenancy::within(c.id, async |tx| {
        db::query!(tx, "UPDATE roles SET name = 'Boss' WHERE id = {admin}")
            .update()
            .await
    })
    .await;
    because(renamed, "the Admin role never changes");
    let weaker = tenancy::within(c.id, async |tx| {
        db::query!(
            tx,
            "UPDATE roles SET abilities = '{{use}}' WHERE id = {admin}"
        )
        .update()
        .await
    })
    .await;
    because(weaker, "the Admin role never changes");
    let made_own = tenancy::within(c.id, async |tx| {
        db::query!(tx, "UPDATE roles SET preset = NULL WHERE id = {staff}")
            .update()
            .await
    })
    .await;
    because(made_own, "permission denied");
    Ok(())
}
