//! W1.8: role changes. Only company admins change roles; each change is
//! logged with old and new values; another company's members and roles are
//! not found; a company always keeps an admin; an unchanged role logs nothing.

use app::abilities::{self, Abilities};
use app::models::User;
use app::roles;
use app::testing::{fixtures, reentered};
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
         WHERE l.company_id = {company} AND l.action IN ('member.role_changed', 'role.abilities_changed')
         ORDER BY l.occurred_at, l.id"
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
    roles::change_abilities(&reentered(), c.id, c.rosa.id, staff, without_download).await?;

    assert_eq!(abilities::of(c.id, c.ana.id).await?.names(), ["use"]);
    assert_eq!(
        log(c.id).await?,
        [(
            "role.abilities_changed".to_owned(),
            c.rosa.id,
            json!({ "name": "Staff", "old": ["use", "download"], "new": ["use"] })
        )]
    );

    // The same abilities again: nothing changes, nothing is logged.
    roles::change_abilities(&reentered(), c.id, c.rosa.id, staff, without_download).await?;
    roles::change_member_role(
        &reentered(),
        c.id,
        c.rosa.id,
        c.rosa.id,
        role(c.id, "Admin").await?,
    )
    .await?;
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
        roles::change_abilities(
            &reentered(),
            c.id,
            c.ana.id,
            staff,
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
        roles::change_abilities(&reentered(), a.id, a.rosa.id, b_staff, Abilities::NONE).await,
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

#[laravel::test]
async fn a_company_keeps_at_least_one_admin(_app: Application) -> laravel::Result<()> {
    let c = company("dela-cruz").await?;
    let admin = role(c.id, "Admin").await?;
    let staff = role(c.id, "Staff").await?;

    // Rosa is the only admin: she cannot step down, and the Admin role cannot
    // lose `admin`.
    refused(
        roles::change_member_role(&reentered(), c.id, c.rosa.id, c.rosa.id, staff).await,
        422,
    );
    refused(
        roles::change_abilities(
            &reentered(),
            c.id,
            c.rosa.id,
            admin,
            Abilities::from_names(["use"])?,
        )
        .await,
        422,
    );
    assert_eq!(role_of(c.id, &c.rosa).await?, "Admin");
    assert!(
        abilities::of(c.id, c.rosa.id)
            .await?
            .names()
            .contains(&"admin")
    );
    assert!(
        log(c.id).await?.is_empty(),
        "a refused change is not logged"
    );

    // With a second admin, she can.
    roles::change_member_role(&reentered(), c.id, c.rosa.id, c.ana.id, admin).await?;
    roles::change_member_role(&reentered(), c.id, c.rosa.id, c.rosa.id, staff).await?;
    assert_eq!(role_of(c.id, &c.rosa).await?, "Staff");
    assert_eq!(role_of(c.id, &c.ana).await?, "Admin");

    Ok(())
}
