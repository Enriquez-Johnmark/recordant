//! `db:check-login`: is the database login the restricted role it should be
//! (W1.2)?
//!
//! In production the web app connects as `recordant_app` itself and the scan
//! worker as `recordant_worker` (W3.5, D-189), so nothing they run can switch
//! to a stronger role or turn row-level security off. Run this with the
//! production database URL before starting either, with `--worker` for the
//! scan worker's: it fails, listing each reason, when the login could escape
//! company isolation or is the other one's.

use laravel::console::{Console, command};
use laravel::db;

/// The only role the web server, its mail worker and the scheduler may log
/// in as.
pub const APP_ROLE: &str = "recordant_app";
/// The only role the scan worker may log in as (W3.5, D-189).
pub const WORKER_ROLE: &str = "recordant_worker";

/// Why `role` must not be the login of what logs in as `wanted`. Empty when
/// it is safe.
///
/// # Errors
///
/// Returns the query's error.
pub async fn login_problems(role: &str, wanted: &str) -> laravel::Result<Vec<String>> {
    let rows = db::query!(
        "WITH r AS (SELECT * FROM pg_roles WHERE rolname = {role})
         SELECT problem FROM (
             SELECT 1 AS n, 'does not exist' AS problem WHERE NOT EXISTS (SELECT 1 FROM r)
             UNION ALL SELECT 2, 'is not ' || {wanted}::text WHERE {role}::text <> {wanted}::text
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

/// Whether the database would write what people type in its own log: with a
/// slow statement it keeps the values, such as the words someone searched for
/// (W4.7, D-067). It writes no slow statement unless told to, and leaves the
/// values out with `log_parameter_max_length = 0`.
///
/// # Errors
///
/// Returns the query's error.
pub async fn log_problems() -> laravel::Result<Vec<String>> {
    let rows = db::query!(
        "SELECT problem FROM (
             SELECT 1 AS n, 'writes the values of statements in its log: set log_parameter_max_length to 0' AS problem
             WHERE current_setting('log_parameter_max_length') <> '0'
               AND (current_setting('log_min_duration_statement') <> '-1'
                    OR current_setting('log_min_duration_sample') <> '-1'
                    OR current_setting('log_transaction_sample_rate') <> '0'
                    OR current_setting('log_duration') = 'on'
                    OR current_setting('log_statement') <> 'none')
             UNION ALL
             SELECT 2, 'writes the values of failed statements in its log: set log_parameter_max_length_on_error to 0'
             WHERE current_setting('log_parameter_max_length_on_error') <> '0'
             UNION ALL
             SELECT 3, 'writes plans in its log, which hold the values of statements: set auto_explain.log_min_duration to -1'
             WHERE coalesce(current_setting('auto_explain.log_min_duration', true), '-1') <> '-1'
         ) problems
         ORDER BY n"
    )
    .select()
    .await?;
    rows.iter()
        .map(|row| row.try_get::<String>("problem"))
        .collect()
}

/// Check that this connection's database login is the restricted role, and
/// that the database writes nobody's words in its log.
#[command("db:check-login")]
pub async fn check_login(
    /// Check the login of the scan worker instead of the web server's.
    #[arg(long)]
    worker: bool,
    console: &mut Console,
) -> laravel::Result<u8> {
    let (wanted, name) = if worker {
        (WORKER_ROLE, "scan worker")
    } else {
        (APP_ROLE, "app")
    };
    let login: String = db::query!("SELECT session_user::text")
        .scalar()
        .await?
        .unwrap_or_default();
    let problems = login_problems(&login, wanted).await?;
    let logged = log_problems().await?;
    for problem in &logged {
        console.error(format!("The database {problem}."));
    }

    if problems.is_empty() {
        console.success(format!(
            "The database login {login} is the restricted {name} role: no special powers, no other roles, owns nothing."
        ));
        return Ok(u8::from(!logged.is_empty()));
    }

    for problem in &problems {
        console.error(format!("The database login {login} {problem}."));
    }
    console.note(
        format!("Not safe to run the {name}"),
        format!("The {name} must connect as {wanted}, provisioned by database/provision.sql."),
    );
    Ok(1)
}
