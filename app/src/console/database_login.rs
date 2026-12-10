//! `db:check-login`: is the database login the restricted app role (W1.2)?
//!
//! In production the web app and the worker connect as `recordant_app`
//! itself, so nothing they run can switch to a stronger role or turn
//! row-level security off. Run this with the production database URL before
//! starting the app: it fails, listing each reason, when the login could
//! escape company isolation.

use laravel::console::{Console, command};
use laravel::db;

/// The only role the app may log in as.
pub const APP_ROLE: &str = "recordant_app";

/// Why `role` must not be the app's database login. Empty when it is safe.
///
/// # Errors
///
/// Returns the query's error.
pub async fn login_problems(role: &str) -> laravel::Result<Vec<String>> {
    let rows = db::query!(
        "WITH r AS (SELECT * FROM pg_roles WHERE rolname = {role})
         SELECT problem FROM (
             SELECT 1 AS n, 'does not exist' AS problem WHERE NOT EXISTS (SELECT 1 FROM r)
             UNION ALL SELECT 2, 'is not ' || {APP_ROLE}::text WHERE {role}::text <> {APP_ROLE}::text
             UNION ALL SELECT 3, 'is a superuser' FROM r WHERE rolsuper
             UNION ALL SELECT 4, 'can bypass row-level security' FROM r WHERE rolbypassrls
             UNION ALL SELECT 5, 'can create roles' FROM r WHERE rolcreaterole
             UNION ALL SELECT 6, 'can create databases' FROM r WHERE rolcreatedb
             UNION ALL SELECT 7, 'is a member of role ' || g.rolname
                 FROM pg_auth_members m JOIN pg_roles g ON g.oid = m.roleid JOIN r ON r.oid = m.member
             UNION ALL SELECT 8, 'owns ' || count(*) || ' tables, views or sequences'
                 FROM pg_class c JOIN r ON r.oid = c.relowner
                 JOIN pg_namespace s ON s.oid = c.relnamespace
                 WHERE s.nspname NOT IN ('pg_catalog', 'information_schema') AND s.nspname NOT LIKE 'pg_toast%'
                   AND c.relkind IN ('r', 'p', 'v', 'm', 'S', 'f')
                 HAVING count(*) > 0
             UNION ALL SELECT 9, 'owns ' || count(*) || ' functions'
                 FROM pg_proc p JOIN r ON r.oid = p.proowner
                 JOIN pg_namespace s ON s.oid = p.pronamespace
                 WHERE s.nspname NOT IN ('pg_catalog', 'information_schema')
                 HAVING count(*) > 0
             UNION ALL SELECT 10, 'owns schema ' || s.nspname
                 FROM pg_namespace s JOIN r ON r.oid = s.nspowner
             UNION ALL SELECT 11, 'owns this database'
                 FROM pg_database d JOIN r ON r.oid = d.datdba WHERE d.datname = current_database()
         ) problems
         ORDER BY n, problem"
    )
    .select()
    .await?;

    rows.iter()
        .map(|row| row.try_get::<String>("problem"))
        .collect()
}

/// Check that this connection's database login is the restricted app role.
#[command("db:check-login")]
pub async fn check_login(console: &mut Console) -> laravel::Result<u8> {
    let login: String = db::query!("SELECT session_user::text")
        .scalar()
        .await?
        .unwrap_or_default();
    let problems = login_problems(&login).await?;

    if problems.is_empty() {
        console.success(format!(
            "The database login {login} is the restricted app role: no special powers, no other roles, owns nothing."
        ));
        return Ok(0);
    }

    for problem in &problems {
        console.error(format!("The database login {login} {problem}."));
    }
    console.note(
        "Not safe to run the app",
        format!("The app must connect as {APP_ROLE}, provisioned by database/provision.sql."),
    );
    Ok(1)
}
