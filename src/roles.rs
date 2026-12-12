//! Role changes (W1.8, F1.7): give a member another role, or change what a
//! role allows.
//!
//! - Only company admins may change roles (403 otherwise).
//! - A member or role of another company is not found (404, D-052).
//! - Every change is logged with its old and new values, in the same
//!   transaction as the change, so there is no change without its entry.
//! - A company always keeps at least one member who holds `admin`, so nobody
//!   locks the company out of its own settings.
//! - Changes in one company run one at a time (they lock that company's
//!   roles), so two admins demoting each other cannot both succeed.
//!
//! - A change needs a password re-entry within the last ten minutes (W1.9,
//!   D-143): both functions take the `Reentered` proof that only
//!   `reentry::require` gives, so no page can call them without one. The
//!   pages that call them come with W7.1.

use laravel::db::{self, Transaction};
use laravel::str::{self, Ulid};

use crate::abilities::{self, Abilities, Ability};
use crate::reentry::Reentered;
use crate::tenancy;

/// Give `member` the company role `role`.
///
/// # Errors
///
/// 403 when `actor` is not a company admin; 404 when `member` is not in the
/// company or `role` is not one of its roles; 422 when the change would leave
/// the company without an admin; or a query's error. Nothing changes on error.
pub async fn change_member_role(
    _reentered: &Reentered,
    company: Ulid,
    actor: i64,
    member: i64,
    role: Ulid,
) -> laravel::Result<()> {
    tenancy::within(company, async |tx| {
        start_change(tx, actor).await?;

        let old_role: Option<Ulid> = db::query!(
            tx,
            "SELECT role_id FROM memberships WHERE user_id = {member} FOR UPDATE"
        )
        .scalar()
        .await?;
        let Some(old_role) = old_role else {
            laravel::abort!(404)
        };
        let known: Option<Ulid> = db::query!(tx, "SELECT id FROM roles WHERE id = {role}")
            .scalar()
            .await?;
        if known.is_none() {
            laravel::abort!(404);
        }
        if old_role == role {
            return Ok(());
        }

        let entry = str::ulid();
        db::query!(
            tx,
            "INSERT INTO activity_log (company_id, id, actor_id, action, subject_type, subject_id, detail)
             SELECT {company}, {entry}, {actor}, 'member.role_changed', 'role', {role},
                    jsonb_build_object(
                        'user_id', {member}::bigint,
                        'old', (SELECT jsonb_build_object('role_id', id, 'name', name, 'abilities', to_jsonb(abilities))
                                FROM roles WHERE id = {old_role}),
                        'new', (SELECT jsonb_build_object('role_id', id, 'name', name, 'abilities', to_jsonb(abilities))
                                FROM roles WHERE id = {role}))"
        )
        .insert()
        .await?;
        db::query!(
            tx,
            "UPDATE memberships SET role_id = {role} WHERE user_id = {member}"
        )
        .update()
        .await?;

        keeps_an_admin(tx).await
    })
    .await
}

/// Set what the company role `role` allows.
///
/// # Errors
///
/// 403 when `actor` is not a company admin; 404 when `role` is not one of the
/// company's roles; 422 when the change would leave the company without an
/// admin; or a query's error. Nothing changes on error.
pub async fn change_abilities(
    _reentered: &Reentered,
    company: Ulid,
    actor: i64,
    role: Ulid,
    abilities: Abilities,
) -> laravel::Result<()> {
    tenancy::within(company, async |tx| {
        start_change(tx, actor).await?;

        let known: Option<Ulid> = db::query!(tx, "SELECT id FROM roles WHERE id = {role}")
            .scalar()
            .await?;
        if known.is_none() {
            laravel::abort!(404);
        }
        let rows = db::query!(
            tx,
            "SELECT unnest(abilities) AS ability FROM roles WHERE id = {role}"
        )
        .select()
        .await?;
        let old = Abilities::from_names(
            rows.iter()
                .map(|row| row.try_get::<String>("ability"))
                .collect::<laravel::Result<Vec<_>>>()?,
        )?;
        if old == abilities {
            return Ok(());
        }

        let new = serde_json::to_string(&abilities.names())
            .map_err(|error| laravel::Error::msg(error.to_string()))?;
        let entry = str::ulid();
        db::query!(
            tx,
            "INSERT INTO activity_log (company_id, id, actor_id, action, subject_type, subject_id, detail)
             SELECT {company}, {entry}, {actor}, 'role.abilities_changed', 'role', id,
                    jsonb_build_object('name', name, 'old', to_jsonb(abilities), 'new', {new}::jsonb)
             FROM roles WHERE id = {role}"
        )
        .insert()
        .await?;
        db::query!(
            tx,
            "UPDATE roles
             SET abilities = ARRAY(SELECT jsonb_array_elements_text({new}::jsonb)), updated_at = now()
             WHERE id = {role}"
        )
        .update()
        .await?;

        keeps_an_admin(tx).await
    })
    .await
}

/// Refuse unless `actor` is a company admin, then take the company's role
/// lock: concurrent changes in one company wait for each other, so the
/// last-admin check below sees every other change.
async fn start_change(tx: &mut Transaction<'_>, actor: i64) -> laravel::Result<()> {
    abilities::in_company(tx, actor)
        .await?
        .require(Ability::Admin)?;
    db::query!(tx, "SELECT id FROM roles FOR NO KEY UPDATE")
        .select()
        .await?;
    Ok(())
}

/// Fail (rolling the change back) if no member of the company holds `admin`.
async fn keeps_an_admin(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    let admins: Option<i64> = db::query!(
        tx,
        "SELECT count(*) FROM memberships m
         JOIN roles r ON r.company_id = m.company_id AND r.id = m.role_id
         WHERE 'admin' = ANY (r.abilities)"
    )
    .scalar()
    .await?;
    if admins.unwrap_or(0) == 0 {
        laravel::abort!(422, "The company must keep at least one admin.");
    }
    Ok(())
}
