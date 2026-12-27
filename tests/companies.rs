//! W1.1: companies as the database keeps them. Our staff work on companies
//! only through the console's functions, which run as `recordant_console`.
//! That role can read a company's own record, count its members and add up
//! its file sizes, and nothing that holds document content (D-095). Staff
//! accounts never belong to a company (D-139). A suspended company keeps
//! every row; its people simply find no company at sign-in.

use app::tenancy;
use app::testing::{fixtures, look_alike};
use laravel::db;
use laravel::str::{self, Ulid};
use laravel::testing::prelude::*;

/// The reason must be the expected one: any error is not enough.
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

/// Run `sql` as the test's own connection.
async fn run(sql: &'static str) -> laravel::Result<()> {
    db::transaction(async |tx| tx.query(sql).unprepared().await.map(|_| ())).await
}

/// Run `sql` as the console's role, as the console's functions do.
async fn as_console(sql: &'static str) -> laravel::Result<()> {
    db::transaction(async |tx| {
        db::query!(tx, "SET LOCAL ROLE recordant_console")
            .statement()
            .await?;
        tx.query(sql).unprepared().await?;
        // Each test runs in one outer transaction, so put the role back.
        db::query!(tx, "SET LOCAL ROLE NONE").statement().await?;
        Ok(())
    })
    .await
}

/// Run `sql` as the web app's role with no company set, as the console does.
async fn as_app(sql: &str) -> laravel::Result<Vec<db::Row>> {
    let sql = sql.to_owned();
    db::transaction(async move |tx| {
        db::query!(tx, "SET LOCAL ROLE recordant_app")
            .statement()
            .await?;
        let rows = tx.query(&*sql.leak()).select().await?;
        // Each test runs in one outer transaction, so put the role back.
        db::query!(tx, "SET LOCAL ROLE NONE").statement().await?;
        Ok(rows)
    })
    .await
}

#[laravel::test]
async fn the_console_role_cannot_read_document_content(_app: Application) -> laravel::Result<()> {
    look_alike::create().await?;

    for sql in [
        "SELECT title FROM documents",
        "SELECT document_type_id, folder_id FROM documents",
        "SELECT type_details FROM documents",
        "SELECT count(*) FROM documents",
        "SELECT sha256 FROM original_files",
        "SELECT media_type FROM original_files",
        "SELECT filename FROM original_files",
        "SELECT number FROM versions",
        "SELECT kind FROM derived_files",
        // Folders and who may open them (W2.7): the console adds a new
        // company's General Folder and its grants, and reads neither.
        "SELECT name FROM folders",
        "SELECT level FROM folder_grants",
        // Document types (W2.3): it adds a new company's presets and reads
        // none of them back.
        "SELECT name FROM document_types",
        "SELECT options FROM document_type_fields",
        "SELECT filename FROM uploads",
        "SELECT action FROM activity_log",
        "SELECT payload FROM activity_payloads",
        "SELECT email FROM users",
        // Invitation links (W1.4): the console sends its own, but never reads
        // a stored token or who sent a company admin's invitation.
        "SELECT token_hash FROM invitations",
        "SELECT invited_by FROM invitations",
    ] {
        let table = sql.rsplit(' ').next().unwrap_or_default();
        refused(
            as_console(sql).await,
            &format!("permission denied for table {table}"),
        );
    }

    // What it may read is its own business: names, counts and sizes. A file's
    // name in storage is random (D-188) and opens nothing: it tells whether
    // two Versions share one file, which is stored and counted once (D-207).
    as_console("SELECT id, name, status FROM companies").await?;
    as_console("SELECT company_id, storage_key, size_bytes FROM original_files").await?;

    Ok(())
}

#[laravel::test]
async fn the_console_lists_companies_with_members_and_storage(
    _app: Application,
) -> laravel::Result<()> {
    // Each side has two members and four Original files of 10 bytes; the
    // first gets one more member and a 4,000-byte Original file. Derived
    // files are ours and do not count (D-149).
    let pair = look_alike::create().await?;
    let a = pair.a.company;
    let extra = fixtures::user("Ana", "ana@delacruz.test").await?;
    fixtures::member(a, extra.id, "Viewer").await?;
    let document = fixtures::document(a, "Lease", extra.id).await?;
    let version = laravel::str::ulid();
    db::query!(
        "INSERT INTO original_files (company_id, version_id, storage_key, sha256, size_bytes, media_type, filename)
         VALUES ({a}, {version}, (SELECT storage_folder || '/k1' FROM companies WHERE id = {a}), repeat('a', 64), 4000, 'application/pdf', 'lease.pdf')"
    )
    .insert()
    .await?;
    db::query!(
        "INSERT INTO versions (company_id, id, document_id) VALUES ({a}, {version}, {document})"
    )
    .insert()
    .await?;
    let preview = laravel::str::ulid();
    db::query!(
        "INSERT INTO derived_files (company_id, id, version_id, kind, storage_key, sha256, size_bytes, media_type)
         VALUES ({a}, {preview}, {version}, 'preview', (SELECT storage_folder || '/p1' FROM companies WHERE id = {a}), repeat('b', 64), 900, 'image/png')"
    )
    .insert()
    .await?;

    let rows = as_app("SELECT id, members, stored_bytes FROM console_companies()").await?;
    let mut found: Vec<(Ulid, i64, i64)> = rows
        .iter()
        .map(|row| {
            Ok((
                row.try_get::<Ulid>("id")?,
                row.try_get::<i64>("members")?,
                row.try_get::<i64>("stored_bytes")?,
            ))
        })
        .collect::<laravel::Result<_>>()?;
    found.sort();
    let mut expected = vec![(a, 3, 4040), (pair.b.company, 2, 40)];
    expected.sort();
    assert_eq!(found, expected);

    Ok(())
}

#[laravel::test]
async fn the_console_creates_a_company_with_its_preset_roles(
    _app: Application,
) -> laravel::Result<()> {
    let id = str::ulid();
    let created = as_app(&format!(
        "SELECT console_create_company('{id}', 'Dela Cruz Trading', 'Dela Cruz Trading Corporation', '123456789000', 'dela-cruz-trading') AS created"
    ))
    .await?;
    assert!(created[0].try_get::<bool>("created")?);

    let row = db::query!("SELECT name, legal_name, tin, status FROM companies WHERE id = {id}")
        .select_one()
        .await?
        .expect("the company exists");
    assert_eq!(row.try_get::<String>("name")?, "Dela Cruz Trading");
    assert_eq!(
        row.try_get::<String>("legal_name")?,
        "Dela Cruz Trading Corporation"
    );
    assert_eq!(row.try_get::<String>("tin")?, "123456789000");
    assert_eq!(row.try_get::<String>("status")?, "active");

    let roles = tenancy::within(id, async |tx| {
        let rows = db::query!(tx, "SELECT name FROM roles ORDER BY name")
            .select()
            .await?;
        rows.iter()
            .map(|row| row.try_get::<String>("name"))
            .collect::<laravel::Result<Vec<_>>>()
    })
    .await?;
    assert_eq!(roles, ["Admin", "Staff", "Viewer"]);

    // And its own copy of the 22 presets with their fields (W2.3, D-153),
    // written by the console's role, which reads none of them back.
    let (types, fields, aliases) = tenancy::within(id, async |tx| {
        let types: Option<i64> =
            db::query!(tx, "SELECT count(*) FROM document_types WHERE preset_key IS NOT NULL")
                .scalar()
                .await?;
        let fields: Option<i64> = db::query!(tx, "SELECT count(*) FROM document_type_fields")
            .scalar()
            .await?;
        let aliases: Option<String> = db::query!(
            tx,
            "SELECT array_to_string(aliases, ', ') FROM document_types WHERE preset_key = 'payment_receipt'"
        )
        .scalar()
        .await?;
        Ok((types, fields, aliases))
    })
    .await?;
    assert_eq!(types, Some(22));
    assert_eq!(fields, Some(81));
    assert_eq!(
        aliases.as_deref(),
        Some("Official Receipt, OR, Collection Receipt, Acknowledgement Receipt")
    );

    // The same short name again is refused, and nothing is written.
    let again = as_app(&format!(
        "SELECT console_create_company('{}', 'Dela Cruz Trading', NULL, NULL, 'dela-cruz-trading') AS created",
        str::ulid()
    ))
    .await?;
    assert!(!again[0].try_get::<bool>("created")?);
    let count = db::query!("SELECT count(*) AS n FROM companies")
        .select_one()
        .await?
        .expect("a count");
    assert_eq!(count.try_get::<i64>("n")?, 1);

    Ok(())
}

#[laravel::test]
async fn a_company_record_holds_only_valid_values(_app: Application) -> laravel::Result<()> {
    let id = fixtures::company("Acme", "acme").await?;

    for (sql, reason) in [
        (
            "UPDATE companies SET tin = '12345' WHERE slug = 'acme'",
            "companies_tin_check",
        ),
        (
            "UPDATE companies SET tin = '123-456-789' WHERE slug = 'acme'",
            "companies_tin_check",
        ),
        (
            "UPDATE companies SET name = ' Acme' WHERE slug = 'acme'",
            "companies_name_check",
        ),
        (
            "UPDATE companies SET legal_name = '' WHERE slug = 'acme'",
            "companies_legal_name_check",
        ),
        (
            "UPDATE companies SET status = 'closed' WHERE slug = 'acme'",
            "companies_status_check",
        ),
        // A company may shorten the idle time to 15 minutes, never lengthen
        // it past the standard 60 (W1.7, D-141).
        (
            "UPDATE companies SET idle_minutes = 14 WHERE slug = 'acme'",
            "companies_idle_minutes_check",
        ),
        (
            "UPDATE companies SET idle_minutes = 61 WHERE slug = 'acme'",
            "companies_idle_minutes_check",
        ),
        (
            "UPDATE companies SET status = 'suspended' WHERE slug = 'acme'",
            "companies_suspended_at_check",
        ),
    ] {
        refused(run(sql).await, reason);
    }

    // Head office and branch numbers of both lengths are accepted.
    for tin in ["123456789", "123456789000", "12345678900000"] {
        db::query!("UPDATE companies SET tin = {tin} WHERE id = {id}")
            .update()
            .await?;
    }
    // Both ends of the idle range, and the standard (empty), are accepted.
    for minutes in [Some(15_i16), Some(60), None] {
        db::query!("UPDATE companies SET idle_minutes = {minutes} WHERE id = {id}")
            .update()
            .await?;
    }

    Ok(())
}

#[laravel::test]
async fn a_staff_account_never_belongs_to_a_company(_app: Application) -> laravel::Result<()> {
    let acme = fixtures::company("Acme", "acme").await?;
    let staff = fixtures::staff("Sam", "sam@recordant.test").await?;
    let member = fixtures::user("Mia", "mia@acme.test").await?;
    fixtures::member(acme, member.id, "Staff").await?;

    // Joining a company as staff is refused, by the app inside the company.
    let staff_id = staff.id;
    refused(
        tenancy::within(acme, async |tx| {
            db::query!(
                tx,
                "INSERT INTO memberships (company_id, user_id, role_id)
                 SELECT company_id, {staff_id}, id FROM roles WHERE name = 'Viewer'"
            )
            .insert()
            .await
        })
        .await,
        "a staff account cannot belong to a company",
    );

    // Moving a membership onto a staff account is refused too.
    let member_id = member.id;
    refused(
        tenancy::within(acme, async |tx| {
            db::query!(
                tx,
                "UPDATE memberships SET user_id = {staff_id} WHERE user_id = {member_id}"
            )
            .update()
            .await
        })
        .await,
        "a staff account cannot belong to a company",
    );

    // And a company member cannot be made staff.
    refused(
        as_app(&format!(
            "UPDATE users SET is_staff = true WHERE id = {member_id} RETURNING id"
        ))
        .await,
        "a company member cannot be made staff",
    );

    Ok(())
}

#[laravel::test]
async fn a_suspended_company_is_hidden_from_sign_in_and_keeps_its_data(
    _app: Application,
) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let first = pair.a.company;
    let only_first = user_id(pair.a.colleague_email).await?;
    let both = pair.both.id;
    let before = snapshot(first).await?;

    let suspend = format!("SELECT console_set_company_status('{first}', 'suspended') AS found");
    assert!(as_app(&suspend).await?[0].try_get::<bool>("found")?);

    assert_eq!(tenancy::company_ids_for(only_first).await?, []);
    assert_eq!(tenancy::company_ids_for(both).await?, [pair.b.company]);
    assert!(suspended(only_first).await?);
    assert!(!suspended(both).await?);

    // Nothing of the company changed but its status.
    assert_eq!(snapshot(first).await?, before);

    // Suspending twice keeps the first time; reactivating clears it.
    let at = suspended_at(first).await?;
    assert!(at.is_some());
    as_app(&suspend).await?;
    assert_eq!(suspended_at(first).await?, at);
    as_app(&format!(
        "SELECT console_set_company_status('{first}', 'active')"
    ))
    .await?;
    assert_eq!(suspended_at(first).await?, None);
    assert_eq!(tenancy::company_ids_for(only_first).await?, [first]);

    // An unknown company is reported, not created.
    let unknown = as_app(&format!(
        "SELECT console_set_company_status('{}', 'suspended') AS found",
        str::ulid()
    ))
    .await?;
    assert!(!unknown[0].try_get::<bool>("found")?);

    Ok(())
}

async fn suspended(user_id: i64) -> laravel::Result<bool> {
    let rows = as_app(&format!("SELECT user_is_suspended({user_id}) AS s")).await?;
    rows[0].try_get::<bool>("s")
}

async fn suspended_at(company: Ulid) -> laravel::Result<Option<String>> {
    let row = db::query!("SELECT suspended_at::text AS at FROM companies WHERE id = {company}")
        .select_one()
        .await?
        .expect("the company exists");
    row.try_get::<Option<String>>("at")
}

async fn user_id(email: &str) -> laravel::Result<i64> {
    let id: Option<i64> = db::query!("SELECT id FROM users WHERE email = {email}")
        .scalar()
        .await?;
    id.ok_or_else(|| laravel::Error::msg("no such user"))
}

/// Everything a company holds, as text, to show a suspension changes none of it.
async fn snapshot(company: Ulid) -> laravel::Result<String> {
    let state: Option<String> = db::query!(
        "SELECT json_build_object(
            'documents', (SELECT json_agg(d ORDER BY d.id) FROM documents d WHERE d.company_id = {company}),
            'versions', (SELECT json_agg(v ORDER BY v.id) FROM versions v WHERE v.company_id = {company}),
            'originals', (SELECT json_agg(o ORDER BY o.version_id) FROM original_files o WHERE o.company_id = {company}),
            'derived', (SELECT json_agg(f ORDER BY f.id) FROM derived_files f WHERE f.company_id = {company}),
            'uploads', (SELECT json_agg(u ORDER BY u.id) FROM uploads u WHERE u.company_id = {company}),
            'log', (SELECT json_agg(l ORDER BY l.id) FROM activity_log l WHERE l.company_id = {company}),
            'payloads', (SELECT json_agg(p ORDER BY p.entry_id) FROM activity_payloads p WHERE p.company_id = {company}),
            'chain', (SELECT json_agg(h ORDER BY h.position) FROM activity_chain h WHERE h.company_id = {company}),
            'members', (SELECT json_agg(m ORDER BY m.user_id) FROM memberships m WHERE m.company_id = {company}),
            'roles', (SELECT json_agg(r ORDER BY r.id) FROM roles r WHERE r.company_id = {company})
         )::text"
    )
    .scalar()
    .await?;
    Ok(state.expect("a snapshot"))
}
