//! Schema and privilege rules, read from PostgreSQL's own catalog (Q5).
//! These check the database as built by the migrations, so a new table or
//! function that breaks a rule fails here even before it has its own tests.

use laravel::db;
use laravel::testing::prelude::*;

/// A security-definer function runs with its owner's rights. If the owner is
/// a superuser or may bypass row-level security, the function silently skips
/// company isolation, and it also behaves differently on managed PostgreSQL
/// (where the owner is an ordinary role). Every such function must have an
/// owner without those powers.
#[laravel::test]
async fn security_definer_functions_have_an_unprivileged_owner(
    _app: Application,
) -> laravel::Result<()> {
    let rows = db::query!(
        "SELECT p.oid::regprocedure::text AS function, r.rolname AS owner
         FROM pg_proc p
         JOIN pg_namespace n ON n.oid = p.pronamespace
         JOIN pg_roles r ON r.oid = p.proowner
         WHERE n.nspname = 'public' AND p.prosecdef AND (r.rolsuper OR r.rolbypassrls)
         ORDER BY 1"
    )
    .select()
    .await?;
    let offending: Vec<String> = rows
        .iter()
        .map(|row| {
            Ok(format!(
                "{} (owner {})",
                row.try_get::<String>("function")?,
                row.try_get::<String>("owner")?
            ))
        })
        .collect::<laravel::Result<_>>()?;

    assert!(
        offending.is_empty(),
        "security-definer functions owned by a superuser or BYPASSRLS role: {offending:?}"
    );

    Ok(())
}
