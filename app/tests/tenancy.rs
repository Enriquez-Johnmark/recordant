//! D-122 criterion 6: two companies, one database, no leaks.
//! These run in the parallel suite: each test gets its own database copy.

use app::tenancy;
use laravel::db;
use laravel::testing::prelude::*;

struct Fixture {
    acme: i64,
    bravo: i64,
    alice: i64,
    bob: i64,
}

/// Two companies with one user each and one document each. Setup runs as the
/// migration owner (outside `tenancy::within`), the way provisioning would.
async fn two_companies() -> laravel::Result<Fixture> {
    let acme =
        db::query!("INSERT INTO companies (name, slug) VALUES ('Acme Law', 'acme') RETURNING id")
            .insert_returning_id()
            .await?
            .expect("company id");
    let bravo = db::query!(
        "INSERT INTO companies (name, slug) VALUES ('Bravo Builders', 'bravo') RETURNING id"
    )
    .insert_returning_id()
    .await?
    .expect("company id");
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

    db::query!("INSERT INTO memberships (company_id, user_id, role) VALUES ({acme}, {alice}, 'owner'), ({bravo}, {bob}, 'owner')")
        .insert()
        .await?;
    db::query!("INSERT INTO documents (company_id, title, created_by) VALUES ({acme}, 'Acme retainer', {alice}), ({bravo}, 'Bravo permit', {bob})")
        .insert()
        .await?;

    Ok(Fixture {
        acme,
        bravo,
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
    let bravo_doc: i64 = db::query!("SELECT id FROM documents WHERE company_id = {f.bravo}")
        .scalar()
        .await?
        .expect("bravo document");

    let seen = tenancy::within(f.acme, async |tx| {
        db::query!(tx, "SELECT title FROM documents WHERE id = {bravo_doc}")
            .select()
            .await
    })
    .await?;

    assert!(seen.is_empty(), "Acme must not see Bravo's document");

    Ok(())
}

#[laravel::test]
async fn without_a_company_nothing_is_visible(_app: Application) -> laravel::Result<()> {
    two_companies().await?;

    // Switch to the app role but set no company: the guard fails closed.
    let seen = db::transaction(async |tx| {
        db::query!(tx, "SET LOCAL ROLE recordant_app")
            .statement()
            .await?;
        let rows = db::query!(tx, "SELECT title FROM documents")
            .select()
            .await?;
        db::query!(tx, "SET LOCAL ROLE NONE").statement().await?;
        Ok(rows)
    })
    .await?;

    assert!(seen.is_empty());

    Ok(())
}

#[laravel::test]
async fn a_company_cannot_write_into_another_company(_app: Application) -> laravel::Result<()> {
    let f = two_companies().await?;

    let insert = tenancy::within(f.acme, async |tx| {
        db::query!(
            tx,
            "INSERT INTO documents (company_id, title) VALUES ({f.bravo}, 'Planted')"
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
    let bravo_doc: i64 = db::query!("SELECT id FROM documents WHERE company_id = {f.bravo}")
        .scalar()
        .await?
        .expect("bravo document");
    let hash = "0".repeat(64);

    let result = tenancy::within(f.acme, async |tx| {
        db::query!(
            tx,
            "INSERT INTO document_versions (company_id, document_id, version, storage_key, sha256, size_bytes, mime_type)
             VALUES ({f.acme}, {bravo_doc}, 1, 'k', {hash}, 1, 'application/pdf')"
        )
        .insert()
        .await
    })
    .await;

    refused(result, "foreign key");

    Ok(())
}

#[laravel::test]
async fn an_upload_cannot_point_at_another_companys_document(
    _app: Application,
) -> laravel::Result<()> {
    let f = two_companies().await?;
    let bravo_doc: i64 = db::query!("SELECT id FROM documents WHERE company_id = {f.bravo}")
        .scalar()
        .await?
        .expect("bravo document");

    let result = tenancy::within(f.acme, async |tx| {
        db::query!(
            tx,
            "INSERT INTO uploads (company_id, user_id, filename, mime_type, size_bytes, storage_key, s3_upload_id, status, document_id)
             VALUES ({f.acme}, {f.alice}, 'a.pdf', 'application/pdf', 1, 'k', 'u', 'clean', {bravo_doc})"
        )
        .insert()
        .await
    })
    .await;

    refused(result, "foreign key");

    Ok(())
}

#[laravel::test]
async fn file_versions_are_write_once(_app: Application) -> laravel::Result<()> {
    let f = two_companies().await?;
    let hash = "a".repeat(64);

    tenancy::within(f.acme, async |tx| {
        let doc: i64 = db::query!(tx, "SELECT id FROM documents").scalar().await?.expect("doc");
        db::query!(
            tx,
            "INSERT INTO document_versions (company_id, document_id, version, storage_key, sha256, size_bytes, mime_type)
             VALUES ({f.acme}, {doc}, 1, 'k', {hash}, 1, 'application/pdf')"
        )
        .insert()
        .await?;
        Ok(())
    })
    .await?;

    let update = tenancy::within(f.acme, async |tx| {
        db::query!(tx, "UPDATE document_versions SET size_bytes = 2")
            .update()
            .await
    })
    .await;
    let delete = tenancy::within(f.acme, async |tx| {
        db::query!(tx, "DELETE FROM document_versions")
            .delete()
            .await
    })
    .await;

    // The app role has no UPDATE or DELETE grant on versions.
    refused(update, "permission denied for table document_versions");
    refused(delete, "permission denied for table document_versions");

    // Not even the migration owner can change them: the trigger blocks everyone but purge.
    let owner_update = db::transaction(async |tx| {
        db::query!(tx, "UPDATE document_versions SET size_bytes = 3")
            .update()
            .await
    })
    .await;
    refused(
        owner_update,
        "document_versions is write-once: UPDATE is not allowed",
    );
    let owner_truncate =
        db::transaction(async |tx| tx.query("TRUNCATE document_versions").unprepared().await).await;
    refused(
        owner_truncate,
        "document_versions is write-once: TRUNCATE is not allowed",
    );

    Ok(())
}

#[laravel::test]
async fn the_log_is_insert_only_for_the_app(_app: Application) -> laravel::Result<()> {
    let f = two_companies().await?;

    tenancy::within(f.acme, async |tx| {
        db::query!(tx, "INSERT INTO audit_log (company_id, actor_id, action) VALUES ({f.acme}, {f.alice}, 'document.viewed')")
            .insert()
            .await?;
        Ok(())
    })
    .await?;

    let update = tenancy::within(f.acme, async |tx| {
        db::query!(tx, "UPDATE audit_log SET action = 'x'")
            .update()
            .await
    })
    .await;
    let delete = tenancy::within(f.acme, async |tx| {
        db::query!(tx, "DELETE FROM audit_log").delete().await
    })
    .await;
    refused(update, "permission denied for table audit_log");
    refused(delete, "permission denied for table audit_log");

    // Not even the migration owner can change, delete or empty the log.
    for (sql, op) in [
        ("UPDATE audit_log SET action = 'x'", "UPDATE"),
        ("DELETE FROM audit_log", "DELETE"),
        ("TRUNCATE audit_log", "TRUNCATE"),
    ] {
        let result = db::transaction(async |tx| tx.query(sql).unprepared().await).await;
        refused(
            result,
            &format!("audit_log is write-once: {op} is not allowed"),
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
        let n = db::query!(tx, "DELETE FROM audit_log").delete().await?;
        db::query!(tx, "SET LOCAL ROLE NONE").statement().await?;
        Ok(n)
    })
    .await?;
    assert_eq!(purged, 1);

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
            .map(|row| row.try_get::<i64>("company_id"))
            .collect::<laravel::Result<Vec<i64>>>()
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
