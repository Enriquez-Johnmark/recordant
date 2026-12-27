//! D-122 criterion 6: two companies, one database, no leaks.
//! These run in the parallel suite: each test gets its own database copy.

use app::tenancy;
use app::testing::fixtures;
use laravel::db;
use laravel::str::Ulid;
use laravel::testing::prelude::*;

struct Fixture {
    acme: Ulid,
    bravo: Ulid,
    acme_doc: Ulid,
    bravo_doc: Ulid,
    alice: i64,
    bob: i64,
}

/// Two companies with one user each and one document each. Setup runs as the
/// migration owner (outside `tenancy::within`), the way provisioning would.
async fn two_companies() -> laravel::Result<Fixture> {
    let acme = fixtures::company("Acme Law", "acme").await?;
    let bravo = fixtures::company("Bravo Builders", "bravo").await?;
    let alice = db::query!(
        "INSERT INTO users (name, email, password, created_at, updated_at)
         VALUES ('Alice', 'alice@acme.test', 'x', now(), now()) RETURNING id"
    )
    .insert_returning_id()
    .await?
    .expect("user id");
    let bob = db::query!(
        "INSERT INTO users (name, email, password, created_at, updated_at)
         VALUES ('Bob', 'bob@bravo.test', 'x', now(), now()) RETURNING id"
    )
    .insert_returning_id()
    .await?
    .expect("user id");

    fixtures::member(acme, alice, "Admin").await?;
    fixtures::member(bravo, bob, "Admin").await?;
    let acme_doc = fixtures::document(acme, "Acme retainer", alice).await?;
    let bravo_doc = fixtures::document(bravo, "Bravo permit", bob).await?;

    Ok(Fixture {
        acme,
        bravo,
        acme_doc,
        bravo_doc,
        alice,
        bob,
    })
}

/// Assert that the database refused an operation, for the expected reason.
/// Any error is not enough: a typo in the SQL would also be an error.
#[track_caller]
fn refused<T: std::fmt::Debug>(result: laravel::Result<T>, reason: &str) {
    match result {
        Ok(value) => panic!("expected a refusal ({reason}), but it succeeded: {value:?}"),
        Err(error) => {
            let message = format!("{error:#}");
            assert!(
                message.contains(reason),
                "expected a refusal containing {reason:?}, got: {message}"
            );
        }
    }
}

async fn titles(tx: &mut db::Transaction<'_>) -> laravel::Result<Vec<String>> {
    let rows = db::query!(tx, "SELECT title FROM documents ORDER BY title")
        .select()
        .await?;
    rows.iter()
        .map(|row| row.try_get::<String>("title"))
        .collect()
}

#[laravel::test]
async fn each_company_sees_only_its_own_documents(_app: Application) -> laravel::Result<()> {
    let f = two_companies().await?;

    let acme = tenancy::within(f.acme, async |tx| titles(tx).await).await?;
    let bravo = tenancy::within(f.bravo, async |tx| titles(tx).await).await?;

    assert_eq!(acme, ["Acme retainer"]);
    assert_eq!(bravo, ["Bravo permit"]);

    Ok(())
}

#[laravel::test]
async fn a_company_cannot_read_another_companys_row_by_id(
    _app: Application,
) -> laravel::Result<()> {
    let f = two_companies().await?;
    let bravo_doc = f.bravo_doc;

    let seen = tenancy::within(f.acme, async |tx| {
        db::query!(tx, "SELECT title FROM documents WHERE id = {bravo_doc}")
            .select()
            .await
    })
    .await?;

    assert!(seen.is_empty(), "Acme must not see Bravo's document");

    Ok(())
}

/// Run `sql` as the web app's role with no company set.
async fn as_app_without_a_company(sql: &'static str) -> laravel::Result<()> {
    db::transaction(async |tx| {
        db::query!(tx, "SET LOCAL ROLE recordant_app")
            .statement()
            .await?;
        tx.query(sql).unprepared().await?;
        Ok(())
    })
    .await
}

/// A forgotten company guard must be an error the moment a row is touched,
/// not an empty page that looks like "no documents yet" (W1.2, F1.8).
#[laravel::test]
async fn without_a_company_every_query_fails(_app: Application) -> laravel::Result<()> {
    let f = two_companies().await?;
    let reason = "no company is set for this transaction";

    refused(
        as_app_without_a_company("SELECT title FROM documents").await,
        reason,
    );
    refused(
        as_app_without_a_company("SELECT id FROM companies").await,
        reason,
    );
    refused(
        as_app_without_a_company("UPDATE documents SET title = 'x'").await,
        reason,
    );
    refused(
        as_app_without_a_company("DELETE FROM memberships").await,
        reason,
    );
    refused(
        as_app_without_a_company(
            "INSERT INTO activity_log (company_id, id, action) VALUES ('01KC0000000000000000000ACM', '01KC0000000000000000000LOG', 'x')",
        )
        .await,
        reason,
    );

    // Nothing was changed by the refused writes.
    let acme = tenancy::within(f.acme, async |tx| titles(tx).await).await?;
    assert_eq!(acme, ["Acme retainer"]);

    Ok(())
}

/// The schema owner runs migrations, not company work: with the company
/// policies limited to the app and purge roles, it sees no company rows even
/// with a company set (forced row-level security, no policy for it).
#[laravel::test]
async fn the_schema_owner_sees_no_company_rows(_app: Application) -> laravel::Result<()> {
    let f = two_companies().await?;
    owned_by_an_ordinary_role().await?;

    let company = f.acme.to_string();
    let seen = db::transaction(async |tx| {
        let owner: String = db::query!(tx, "SELECT 'recordant_probe_' || pg_backend_pid()")
            .scalar()
            .await?
            .expect("owner name");
        db::query!(
            tx,
            "SELECT set_config('app.company_id', {company}::text, true)"
        )
        .select()
        .await?;
        tx.query(&*format!("SET LOCAL ROLE {owner}").leak())
            .statement()
            .await?;
        let mut seen = Vec::new();
        for table in [
            "companies",
            "memberships",
            "documents",
            "activity_log",
            "activity_payloads",
            "activity_chain",
            "uploads",
        ] {
            let n: i64 = tx
                .query(&*format!("SELECT count(*) FROM {table}").leak())
                .scalar()
                .await?
                .expect("a count");
            seen.push((table, n));
        }
        Ok(seen)
    })
    .await?;

    assert!(
        seen.iter().all(|(_, n)| *n == 0),
        "the owner sees company rows: {seen:?}"
    );

    Ok(())
}

#[laravel::test]
async fn a_company_cannot_write_into_another_company(_app: Application) -> laravel::Result<()> {
    let f = two_companies().await?;

    let planted = laravel::str::ulid();
    let insert = tenancy::within(f.acme, async |tx| {
        db::query!(
            tx,
            "INSERT INTO documents (company_id, id, title) VALUES ({f.bravo}, {planted}, 'Planted')"
        )
        .insert()
        .await
    })
    .await;
    refused(insert, "violates row-level security policy");

    let moved = tenancy::within(f.acme, async |tx| {
        db::query!(tx, "UPDATE documents SET company_id = {f.bravo}")
            .update()
            .await
    })
    .await;
    refused(moved, "violates row-level security policy");

    let bravo = tenancy::within(f.bravo, async |tx| titles(tx).await).await?;
    assert_eq!(bravo, ["Bravo permit"]);

    Ok(())
}

#[laravel::test]
async fn a_version_cannot_point_at_another_companys_document(
    _app: Application,
) -> laravel::Result<()> {
    let f = two_companies().await?;
    let bravo_doc = f.bravo_doc;
    let version = laravel::str::ulid();

    // The Document gives the number, and Acme's company sees no Document of
    // Bravo's: the Version is refused before its reference is checked, and
    // the reference includes the company anyway (tests/schema.rs).
    let result = tenancy::within(f.acme, async |tx| {
        db::query!(
            tx,
            "INSERT INTO versions (company_id, id, document_id) VALUES ({f.acme}, {version}, {bravo_doc})"
        )
        .insert()
        .await
    })
    .await;

    refused(result, "no Document");

    Ok(())
}

/// Roles are per company (W1.8): a company sees only its own roles, cannot
/// give a member another company's role, and cannot invent an ability.
#[laravel::test]
async fn a_member_gets_only_a_role_of_their_own_company(_app: Application) -> laravel::Result<()> {
    let f = two_companies().await?;
    let bravo_admin: String =
        db::query!("SELECT id FROM roles WHERE company_id = {f.bravo} AND name = 'Admin'")
            .scalar()
            .await?
            .expect("Bravo has an Admin role");

    // Acme sees its three presets and none of Bravo's.
    let names = tenancy::within(f.acme, async |tx| {
        let rows = db::query!(tx, "SELECT name FROM roles ORDER BY name")
            .select()
            .await?;
        rows.iter()
            .map(|row| row.try_get::<String>("name"))
            .collect::<laravel::Result<Vec<_>>>()
    })
    .await?;
    assert_eq!(names, ["Admin", "Staff", "Viewer"]);

    // Bravo's role, named by id from Acme: the composite key refuses it.
    let result = tenancy::within(f.acme, async |tx| {
        db::query!(
            tx,
            "UPDATE memberships SET role_id = {bravo_admin} WHERE user_id = {f.alice}"
        )
        .update()
        .await
    })
    .await;
    refused(result, "memberships_role_fkey");

    // An ability that does not exist.
    let role = laravel::str::ulid();
    let result = tenancy::within(f.acme, async |tx| {
        db::query!(
            tx,
            "INSERT INTO roles (company_id, id, name, abilities) VALUES ({f.acme}, {role}, 'Root', ARRAY['use', 'superuser'])"
        )
        .insert()
        .await
    })
    .await;
    refused(result, "roles_abilities_check");

    // Two roles with the same name, whatever the case.
    let result = tenancy::within(f.acme, async |tx| {
        db::query!(
            tx,
            "INSERT INTO roles (company_id, id, name, abilities) VALUES ({f.acme}, {role}, 'admin', ARRAY['use'])"
        )
        .insert()
        .await
    })
    .await;
    refused(result, "roles_name_unique");

    // A role still held by someone cannot be removed.
    let clerk = fixtures::role(f.acme, "Clerk", &["use"]).await?;
    let result = tenancy::within(f.acme, async |tx| {
        db::query!(tx, "UPDATE memberships SET role_id = {clerk}")
            .update()
            .await?;
        db::query!(tx, "DELETE FROM roles WHERE name = 'Clerk'")
            .delete()
            .await
    })
    .await;
    refused(result, "memberships_role_fkey");

    Ok(())
}

#[laravel::test]
async fn an_upload_cannot_point_at_another_companys_document(
    _app: Application,
) -> laravel::Result<()> {
    let f = two_companies().await?;
    let bravo_doc = f.bravo_doc;
    let upload = laravel::str::ulid();

    let result = tenancy::within(f.acme, async |tx| {
        db::query!(
            tx,
            "INSERT INTO uploads (company_id, id, user_id, filename, mime_type, size_bytes, storage_key, s3_upload_id, status, document_id)
             VALUES ({f.acme}, {upload}, {f.alice}, 'a.pdf', 'application/pdf', 1, (SELECT storage_folder || '/k' FROM companies WHERE id = {f.acme}), 'u', 'clean', {bravo_doc})"
        )
        .insert()
        .await
    })
    .await;

    refused(result, "foreign key");

    Ok(())
}

/// Versions and their Original files never change (W2.1, D-149): the app
/// role has no right to, and the trigger stops even the schema owner. Only
/// the purge role may remove them (D-101).
#[laravel::test]
async fn versions_and_original_files_are_write_once(_app: Application) -> laravel::Result<()> {
    let f = two_companies().await?;
    let hash = "a".repeat(64);
    let version = laravel::str::ulid();

    tenancy::within(f.acme, async |tx| {
        let doc = f.acme_doc;
        db::query!(
            tx,
            "INSERT INTO original_files (company_id, version_id, storage_key, sha256, size_bytes, media_type, filename)
             VALUES ({f.acme}, {version}, (SELECT storage_folder || '/k' FROM companies WHERE id = {f.acme}), {hash}, 1, 'application/pdf', 'permit.pdf')"
        )
        .insert()
        .await?;
        db::query!(
            tx,
            "INSERT INTO versions (company_id, id, document_id) VALUES ({f.acme}, {version}, {doc})"
        )
        .insert()
        .await?;
        Ok(())
    })
    .await?;

    for (table, update, delete) in [
        (
            "versions",
            tenancy::within(f.acme, async |tx| {
                db::query!(tx, "UPDATE versions SET created_by = NULL")
                    .update()
                    .await
            })
            .await,
            tenancy::within(f.acme, async |tx| {
                db::query!(tx, "DELETE FROM versions").delete().await
            })
            .await,
        ),
        (
            "original_files",
            tenancy::within(f.acme, async |tx| {
                db::query!(tx, "UPDATE original_files SET size_bytes = 2")
                    .update()
                    .await
            })
            .await,
            tenancy::within(f.acme, async |tx| {
                db::query!(tx, "DELETE FROM original_files").delete().await
            })
            .await,
        ),
    ] {
        // The app role has no UPDATE or DELETE grant on either.
        refused(update, &format!("permission denied for table {table}"));
        refused(delete, &format!("permission denied for table {table}"));
    }

    // Not even the migration owner can change them: the trigger blocks
    // everyone but purge.
    let owner_update = db::transaction(async |tx| {
        db::query!(tx, "UPDATE versions SET created_by = NULL")
            .update()
            .await
    })
    .await;
    refused(
        owner_update,
        "versions is write-once: UPDATE is not allowed",
    );
    let owner_delete =
        db::transaction(async |tx| db::query!(tx, "DELETE FROM original_files").delete().await)
            .await;
    refused(
        owner_delete,
        "original_files is write-once: DELETE is not allowed",
    );
    // The test's transaction never commits, so the commit-time check of the
    // Original file's Version is still pending; run it first, as a commit
    // would.
    for truncate in [
        db::transaction(async |tx| {
            tx.query("SET CONSTRAINTS ALL IMMEDIATE; TRUNCATE versions CASCADE")
                .unprepared()
                .await
        })
        .await,
        db::transaction(async |tx| {
            tx.query("SET CONSTRAINTS ALL IMMEDIATE; TRUNCATE original_files CASCADE")
                .unprepared()
                .await
        })
        .await,
    ] {
        refused(truncate, "is write-once: TRUNCATE is not allowed");
    }

    Ok(())
}

#[laravel::test]
async fn the_log_is_insert_only_for_the_app(_app: Application) -> laravel::Result<()> {
    let f = two_companies().await?;
    let entry = laravel::str::ulid();

    tenancy::within(f.acme, async |tx| {
        db::query!(tx, "INSERT INTO activity_log (company_id, id, actor_id, action) VALUES ({f.acme}, {entry}, {f.alice}, 'document.viewed')")
            .insert()
            .await?;
        Ok(())
    })
    .await?;

    let update = tenancy::within(f.acme, async |tx| {
        db::query!(tx, "UPDATE activity_log SET action = 'x'")
            .update()
            .await
    })
    .await;
    let delete = tenancy::within(f.acme, async |tx| {
        db::query!(tx, "DELETE FROM activity_log").delete().await
    })
    .await;
    refused(update, "permission denied for table activity_log");
    refused(delete, "permission denied for table activity_log");

    // Not even the migration owner can change, delete or empty the log.
    for (sql, op) in [
        ("UPDATE activity_log SET action = 'x'", "UPDATE"),
        ("DELETE FROM activity_log", "DELETE"),
        // With its payloads and its chain: the foreign keys would refuse the
        // log alone. The check of its link waits for the commit; run it first.
        (
            "SET CONSTRAINTS ALL IMMEDIATE; TRUNCATE activity_log, activity_payloads, activity_chain",
            "TRUNCATE",
        ),
    ] {
        let result = db::transaction(async |tx| tx.query(sql).unprepared().await).await;
        refused(
            result,
            &format!("activity_log is write-once: {op} is not allowed"),
        );
    }

    // The purge role (D-101) may delete; it is used only by ops commands.
    let purged = db::transaction(async |tx| {
        db::query!(tx, "SET LOCAL ROLE recordant_purge")
            .statement()
            .await?;
        let company = f.acme.to_string();
        db::query!(
            tx,
            "SELECT set_config('app.company_id', {company}::text, true)"
        )
        .select()
        .await?;
        let n = db::query!(tx, "DELETE FROM activity_log").delete().await?;
        db::query!(tx, "SET LOCAL ROLE NONE").statement().await?;
        Ok(n)
    })
    .await?;
    assert_eq!(purged, 1);

    Ok(())
}

/// A log entry's payload (D-061, D-147) can only be added to, except that
/// the purge role may blank it on a client's instruction, or delete it with
/// its entry when a company leaves (D-101). Blanking leaves the entry as it
/// was.
#[laravel::test]
async fn a_payload_can_only_be_blanked_and_only_by_the_purge_role(
    _app: Application,
) -> laravel::Result<()> {
    let f = two_companies().await?;
    let entry = laravel::str::ulid();
    tenancy::within(f.acme, async |tx| {
        db::query!(
            tx,
            "INSERT INTO activity_log (company_id, id, actor_id, action) VALUES ({f.acme}, {entry}, {f.alice}, 'member.role_changed')"
        )
        .insert()
        .await?;
        db::query!(
            tx,
            "INSERT INTO activity_payloads (company_id, entry_id, payload) VALUES ({f.acme}, {entry}, '{{\"name\": \"Alice\"}}')"
        )
        .insert()
        .await?;
        Ok(())
    })
    .await?;

    // The app may not change or delete it.
    let update = tenancy::within(f.acme, async |tx| {
        db::query!(tx, "UPDATE activity_payloads SET payload = '{{}}'")
            .update()
            .await
    })
    .await;
    let delete = tenancy::within(f.acme, async |tx| {
        db::query!(tx, "DELETE FROM activity_payloads")
            .delete()
            .await
    })
    .await;
    refused(update, "permission denied for table activity_payloads");
    refused(delete, "permission denied for table activity_payloads");

    // Nor may the migration owner.
    for (sql, op) in [
        (
            "UPDATE activity_payloads SET payload = '{}', redacted_at = now()",
            "UPDATE",
        ),
        ("DELETE FROM activity_payloads", "DELETE"),
    ] {
        let result = db::transaction(async |tx| tx.query(sql).unprepared().await).await;
        refused(
            result,
            &format!("activity_payloads is write-once: {op} is not allowed"),
        );
    }

    // The purge role may not rewrite it, only blank it.
    let as_purge = |sql: &'static str| async move {
        let company = f.acme.to_string();
        db::transaction(async |tx| {
            tx.query("SET LOCAL ROLE recordant_purge")
                .statement()
                .await?;
            db::query!(
                tx,
                "SELECT set_config('app.company_id', {company}::text, true)"
            )
            .select()
            .await?;
            tx.query(sql).update().await
        })
        .await
    };
    refused(
        as_purge(
            "UPDATE activity_payloads SET payload = '{\"name\": \"Bob\"}', redacted_at = now()",
        )
        .await,
        "a payload can only be blanked",
    );
    refused(
        as_purge("UPDATE activity_payloads SET payload = '{}'").await,
        "a payload can only be blanked",
    );
    assert_eq!(
        as_purge("UPDATE activity_payloads SET payload = '{}', redacted_at = now()").await?,
        1
    );

    let row = db::query!(
        "SELECT p.payload::text AS payload, p.redacted_at IS NOT NULL AS redacted, l.action
         FROM activity_payloads p JOIN activity_log l ON l.company_id = p.company_id AND l.id = p.entry_id
         WHERE p.entry_id = {entry}"
    )
    .select_one()
    .await?
    .expect("the entry and its payload");
    assert_eq!(row.try_get::<String>("payload")?, "{}");
    assert!(row.try_get::<bool>("redacted")?);
    assert_eq!(row.try_get::<String>("action")?, "member.role_changed");

    Ok(())
}

#[laravel::test]
async fn memberships_are_listed_per_user(_app: Application) -> laravel::Result<()> {
    let f = two_companies().await?;

    assert_eq!(tenancy::company_ids_for(f.alice).await?, [f.acme]);
    assert_eq!(tenancy::company_ids_for(f.bob).await?, [f.bravo]);

    Ok(())
}

/// Hand every table and function in `public` that the current (superuser)
/// connection owns to an ordinary role with no SUPERUSER and no BYPASSRLS.
/// That is how the schema looks on managed PostgreSQL, where the user that
/// runs migrations is never a superuser. Rolled back with the test.
async fn owned_by_an_ordinary_role() -> laravel::Result<()> {
    db::query!(
        "DO $$
        DECLARE
            owner text := 'recordant_probe_' || pg_backend_pid();
            me oid := (SELECT oid FROM pg_roles WHERE rolname = current_user);
            obj record;
        BEGIN
            EXECUTE format('CREATE ROLE %I NOLOGIN NOSUPERUSER NOBYPASSRLS', owner);
            FOR obj IN
                SELECT c.oid::regclass AS name FROM pg_class c
                JOIN pg_namespace n ON n.oid = c.relnamespace
                WHERE n.nspname = 'public' AND c.relkind IN ('r', 'p') AND c.relowner = me
            LOOP
                EXECUTE format('ALTER TABLE %s OWNER TO %I', obj.name, owner);
            END LOOP;
            FOR obj IN
                SELECT p.oid::regprocedure AS name FROM pg_proc p
                JOIN pg_namespace n ON n.oid = p.pronamespace
                WHERE n.nspname = 'public' AND p.proowner = me
            LOOP
                EXECUTE format('ALTER FUNCTION %s OWNER TO %I', obj.name, owner);
            END LOOP;
        END
        $$"
    )
    .statement()
    .await?;

    Ok(())
}

/// Sign-in finds a user's companies before any company is set. This must work
/// when the schema is owned by an ordinary role, not only under a superuser
/// (which skips row-level security and so hid this in development and CI).
#[laravel::test]
async fn memberships_are_found_when_an_ordinary_role_owns_the_schema(
    _app: Application,
) -> laravel::Result<()> {
    let f = two_companies().await?;
    owned_by_an_ordinary_role().await?;

    // As the web app's role, with another company set, as at sign-in.
    let alice = f.alice;
    let found = tenancy::within(f.bravo, async |tx| {
        let rows = db::query!(tx, "SELECT company_id FROM user_company_ids({alice})")
            .select()
            .await?;
        rows.iter()
            .map(|row| row.try_get::<Ulid>("company_id"))
            .collect::<laravel::Result<Vec<Ulid>>>()
    })
    .await?;
    assert_eq!(found, [f.acme]);

    Ok(())
}

#[laravel::test]
async fn the_app_role_is_not_privileged(_app: Application) -> laravel::Result<()> {
    let row =
        db::query!("SELECT rolsuper, rolbypassrls FROM pg_roles WHERE rolname = 'recordant_app'")
            .select_one()
            .await?
            .expect("recordant_app exists");

    assert!(!row.try_get::<bool>("rolsuper")?);
    assert!(!row.try_get::<bool>("rolbypassrls")?);

    Ok(())
}

async fn emails(tx: &mut db::Transaction<'_>, sql: &'static str) -> laravel::Result<Vec<String>> {
    let rows = tx.query(sql).select().await?;
    rows.iter()
        .map(|row| row.try_get::<String>("email"))
        .collect()
}

/// W1.11: `users` has no `company_id`, because one person can belong to
/// several companies. Inside a company's transaction the app role sees only
/// that company's members: other people cannot be listed, read, counted or
/// changed. Outside one (sign-in, before a company is chosen) it still finds
/// any user, as sign-in needs.
#[laravel::test]
async fn a_company_sees_only_its_own_users(_app: Application) -> laravel::Result<()> {
    let f = two_companies().await?;
    let carol = db::query!(
        "INSERT INTO users (name, email, password, created_at, updated_at)
         VALUES ('Carol', 'carol@both.test', 'x', now(), now()) RETURNING id"
    )
    .insert_returning_id()
    .await?
    .expect("user id");
    fixtures::member(f.acme, carol, "Staff").await?;
    fixtures::member(f.bravo, carol, "Staff").await?;

    let all = "SELECT email FROM users ORDER BY email";
    let acme = tenancy::within(f.acme, async |tx| emails(tx, all).await).await?;
    assert_eq!(acme, ["alice@acme.test", "carol@both.test"]);
    let bravo = tenancy::within(f.bravo, async |tx| emails(tx, all).await).await?;
    assert_eq!(bravo, ["bob@bravo.test", "carol@both.test"]);

    let bob = f.bob;
    let (by_id, counted, renamed) = tenancy::within(f.acme, async |tx| {
        let by_id = db::query!(tx, "SELECT email FROM users WHERE id = {bob}")
            .select()
            .await?
            .len();
        let counted: Option<i64> = db::query!(tx, "SELECT count(*) FROM users")
            .scalar()
            .await?;
        let renamed = db::query!(tx, "UPDATE users SET name = 'Taken' WHERE id = {bob}")
            .update()
            .await?;
        Ok((by_id, counted, renamed))
    })
    .await?;
    assert_eq!((by_id, counted, renamed), (0, Some(2), 0));

    // As the app role with no company set, as at sign-in.
    let found = db::transaction(async |tx| {
        tx.query("SET LOCAL ROLE recordant_app")
            .unprepared()
            .await?;
        emails(tx, "SELECT email FROM users WHERE email = 'bob@bravo.test'").await
    })
    .await?;
    assert_eq!(found, ["bob@bravo.test"]);

    let name: Option<String> = db::query!("SELECT name FROM users WHERE id = {bob}")
        .scalar()
        .await?;
    assert_eq!(name.as_deref(), Some("Bob"));

    Ok(())
}

/// Every query is planned for the company it is asked in, and none is
/// compiled first (Q5, D-174): with 100,000 Documents, the one plan
/// PostgreSQL would keep for any company let the Activity page time out.
#[laravel::test]
async fn queries_are_planned_for_the_company_they_are_asked_in(
    _app: Application,
) -> laravel::Result<()> {
    let fixture = two_companies().await?;
    let settings: Option<String> = tenancy::within(fixture.acme, async |tx| {
        db::query!(
            tx,
            "SELECT current_setting('plan_cache_mode') || ', jit ' || current_setting('jit')"
        )
        .scalar()
        .await
    })
    .await?;
    assert_eq!(settings.as_deref(), Some("force_custom_plan, jit off"));
    Ok(())
}
