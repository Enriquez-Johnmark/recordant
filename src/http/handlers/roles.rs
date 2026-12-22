//! The Roles page (W7.1, D-165): what each of the company's roles allows and
//! how many people have it, with adding, changing and deleting. Admins only
//! (403 for anyone else); another company's role is not found (404). Every
//! change needs a password re-entry (W1.9) and goes through `src/roles.rs`.

use laravel::auth::Authenticated;
use laravel::db;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::str::Ulid;
use laravel::validation::invalid;
use serde::Serialize;

use crate::abilities::{self, Abilities, Ability};
use crate::models::User;
use crate::{reentry, roles, tenancy};

#[derive(Serialize, db::FromRow)]
pub struct RoleRow {
    id: Ulid,
    name: String,
    /// `admin`, `staff` or `viewer` for a preset, whatever its name is now.
    preset: Option<String>,
    #[db(json)]
    abilities: Vec<String>,
    /// People who work here with it.
    members: i64,
    deactivated: i64,
    /// Open invitations for it, expired ones included.
    invitations: i64,
}

/// One thing a role can allow.
#[derive(Serialize)]
pub struct AbilityChoice {
    name: &'static str,
    label: &'static str,
}

#[laravel::input]
#[validate(authenticated)]
pub struct RoleForm {
    /// Checked in `roles`, where the name is tidied.
    name: Option<String>,
    abilities: Option<Vec<String>>,
}

impl RoleForm {
    fn read(&self) -> laravel::Result<(&str, Abilities)> {
        let chosen = self.abilities.as_deref().unwrap_or_default();
        if chosen.iter().any(|name| Ability::from_name(name).is_none()) {
            invalid!(abilities => "Choose from the list.");
        }
        Ok((
            self.name.as_deref().unwrap_or_default(),
            Abilities::from_names(chosen)?,
        ))
    }
}

pub async fn index(user: Authenticated<User>, session: Session) -> laravel::Result<Page> {
    let access = abilities::require(&session, user.id, Ability::Admin).await?;
    let rows = tenancy::within(access.company, async |tx| {
        db::query!(
            tx,
            "SELECT r.id, r.name, r.preset, to_jsonb(r.abilities) AS abilities,
                    count(m.user_id) FILTER (WHERE m.deactivated_at IS NULL) AS members,
                    count(m.user_id) FILTER (WHERE m.deactivated_at IS NOT NULL) AS deactivated,
                    (SELECT count(*) FROM invitations i
                     WHERE i.role_id = r.id AND i.accepted_at IS NULL AND i.cancelled_at IS NULL) AS invitations
             FROM roles r
             LEFT JOIN memberships m ON m.company_id = r.company_id AND m.role_id = r.id
             GROUP BY r.company_id, r.id
             ORDER BY array_position(ARRAY['admin', 'staff', 'viewer'], r.preset), lower(r.name), r.id"
        )
        .select_as::<RoleRow>()
        .await
    })
    .await?;

    Ok(inertia::render(
        "roles/Index",
        props! {
            roles => rows,
            abilities => Ability::ALL.map(|ability| AbilityChoice {
                name: ability.name(),
                label: ability.label(),
            }),
            most => roles::MOST,
        },
    ))
}

pub async fn store(
    user: Authenticated<User>,
    session: Session,
    Valid(form): Valid<RoleForm>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Admin).await?;
    let reentered = reentry::require(&session)?;
    let (name, abilities) = form.read()?;
    roles::create(&reentered, access.company, user.id, name, abilities).await?;

    inertia::flash(
        "status",
        "Role added. Give it to people on the People page.",
    )?;
    Ok(Redirect::to("/roles"))
}

pub async fn update(
    user: Authenticated<User>,
    session: Session,
    Params(role): Params<Ulid>,
    Valid(form): Valid<RoleForm>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Admin).await?;
    let reentered = reentry::require(&session)?;
    let (name, abilities) = form.read()?;
    roles::change(&reentered, access.company, user.id, role, name, abilities).await?;

    inertia::flash(
        "status",
        "Role saved. It counts from everyone's next click.",
    )?;
    Ok(Redirect::to("/roles"))
}

pub async fn destroy(
    user: Authenticated<User>,
    session: Session,
    Params(role): Params<Ulid>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Admin).await?;
    let reentered = reentry::require(&session)?;
    roles::delete(&reentered, access.company, user.id, role).await?;

    inertia::flash("status", "Role deleted.")?;
    Ok(Redirect::to("/roles"))
}
