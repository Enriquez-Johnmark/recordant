//! W7.3 (D-083, D-200): a company leaves. From the end of its contract its
//! records are read-only, in the app and in the database; after 30 days all
//! of it is deleted, every row and every copy of every file, and nothing of
//! a look-alike company; the certificate says so. A restore from backup does
//! not bring it back.

mod support;

use std::collections::{BTreeMap, BTreeSet};

use app::leaving::Confirmed;
use app::ledger::{self, Item};
use app::mail::Alert;
use app::packs::Content;
use app::storage::{Folder, Kept, Marks, Storage};
use app::testing::fixtures;
use app::testing::look_alike;
use app::{leaving, tenancy, versions};
use laravel::db;
use laravel::mail;
use laravel::str::{self, Ulid};
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use support::folders::{Office, folder_named, in_a, office};
use support::security::rows;
use support::storage::{ENDPOINT, storage_running};
use support::trash::whole;
use tempfile::TempDir;

/// Whoever operates the servers: the web app's login with the worker's keys.
fn operator() -> Application {
    app::testing::configure()
        .with_envs([
            ("STORAGE_ENDPOINT", ENDPOINT),
            ("QUARANTINE_ACCESS_KEY_ID", "dev-worker-quarantine"),
            ("QUARANTINE_SECRET_ACCESS_KEY", "dev-worker-quarantine"),
            ("ORIGINALS_ACCESS_KEY_ID", "dev-worker-originals"),
            ("ORIGINALS_SECRET_ACCESS_KEY", "dev-worker-originals"),
            ("DIGESTS_ACCESS_KEY_ID", "dev-web-digests"),
            ("DIGESTS_SECRET_ACCESS_KEY", "dev-web-digests"),
            ("EXPORTS_ACCESS_KEY_ID", "dev-tests-exports"),
            ("EXPORTS_SECRET_ACCESS_KEY", "dev-tests-exports"),
            ("DERIVED_ACCESS_KEY_ID", "dev-tests-derived"),
            ("DERIVED_SECRET_ACCESS_KEY", "dev-tests-derived"),
            ("LEDGER_ACCESS_KEY_ID", "dev-web-ledger"),
            ("LEDGER_SECRET_ACCESS_KEY", "dev-web-ledger"),
            ("ALERTS_TO", "ops@recordant.test"),
        ])
        .create()
}

fn storage() -> Storage {
    laravel::config().section::<Storage>().clone()
}

/// Every table with rows of a company, from the catalog.
async fn tables() -> laravel::Result<Vec<String>> {
    db::query!(
        "SELECT c.relname::text AS name FROM pg_class c
         JOIN pg_attribute a ON a.attrelid = c.oid AND a.attname = 'company_id' AND NOT a.attisdropped
         WHERE c.relnamespace = 'public'::regnamespace AND c.relkind IN ('r', 'p') ORDER BY 1"
    )
    .select()
    .await?
    .iter()
    .map(|row| row.try_get("name"))
    .collect()
}

/// For each table, how many rows `company` has and a sum over all of them.
async fn everything(company: Ulid) -> laravel::Result<BTreeMap<String, (i64, Option<String>)>> {
    let mut found = BTreeMap::new();
    for table in tables().await? {
        let sql = format!(
            "SELECT count(*) AS rows, md5(string_agg(t::text, '|' ORDER BY t::text)) AS sum
             FROM {table} t WHERE t.company_id = '{company}'"
        );
        let row =
            db::transaction(async |tx| tx.query(db::AssertSqlSafe(sql.clone())).select().await)
                .await?;
        found.insert(table, (row[0].try_get("rows")?, row[0].try_get("sum")?));
    }
    Ok(found)
}

/// The contract of `company` ended this many days ago.
async fn ended(company: Ulid, days: i32) -> laravel::Result<()> {
    db::query!(
        "UPDATE companies SET leaving_at = now() - make_interval(days => {days}) WHERE id = {company}"
    )
    .update()
    .await?;
    Ok(())
}

async fn folder_of(company: Ulid) -> laravel::Result<Folder> {
    tenancy::within(company, async |tx| Folder::of(tx, company).await).await
}

/// A Version of `document` with a real file.
async fn stored(company: Ulid, document: Ulid, by: i64) -> laravel::Result<String> {
    let content = b"the Lease of 2026";
    let place = TempDir::new()?;
    let file = place.path().join("file");
    std::fs::write(&file, content)?;
    let stored = storage()
        .put_original(
            (&folder_of(company).await?, document),
            &file,
            hex::encode(Sha256::digest(content)),
            17,
            "application/pdf",
            Marks::clean(Some(false)),
        )
        .await?;
    let key = stored.key().to_owned();
    tenancy::within(company, async |tx| {
        versions::add(tx, company, document, &stored, "lease.pdf", Some(by), None).await
    })
    .await?;
    Ok(key)
}

/// A file in quarantine that nobody decided about.
async fn held(company: Ulid) -> laravel::Result<String> {
    let key = folder_of(company).await?.new_upload();
    let mut storage = storage();
    storage.quarantine_key = Some("dev-tests-quarantine".to_owned());
    storage.quarantine_secret = Some("dev-tests-quarantine".to_owned());
    storage
        .quarantine()?
        .put_object()
        .bucket(&storage.quarantine_bucket)
        .key(&key)
        .body(b"x".to_vec().into())
        .send()
        .await
        .expect("the tests' own key puts");
    Ok(key)
}

/// A searchable copy (W9.5), under the name its row has.
async fn copied(company: Ulid) -> laravel::Result<()> {
    let file = tempfile::NamedTempFile::new()?;
    let folder = folder_of(company).await?;
    storage()
        .put_derived((&folder, str::ulid()), file.path(), "application/pdf")
        .await?;
    Ok(())
}

async fn copies_of(company: Ulid) -> laravel::Result<usize> {
    let folder = folder_of(company).await?;
    let found = storage().files_in(&folder, Kept::Derived, None).await?;
    Ok(found.0.len())
}

/// An export the company made (W9.6), under the name its row has.
async fn exported(company: Ulid) -> laravel::Result<()> {
    let storage = storage();
    storage
        .exports()?
        .put_object()
        .bucket(&storage.exports_bucket)
        .key(format!("{}export.zip", folder_of(company).await?.prefix()))
        .body(b"x".to_vec().into())
        .send()
        .await
        .expect("the tests' own key puts");
    Ok(())
}

async fn exports_of(company: Ulid) -> laravel::Result<usize> {
    let storage = storage();
    let page = storage
        .exports()?
        .list_objects_v2()
        .bucket(&storage.exports_bucket)
        .prefix(folder_of(company).await?.prefix())
        .send()
        .await
        .expect("the worker's key lists");
    Ok(page.contents().len())
}

async fn quarantined(company: Ulid) -> laravel::Result<usize> {
    let storage = storage();
    let page = storage
        .quarantine()?
        .list_objects_v2()
        .bucket(&storage.quarantine_bucket)
        .prefix(folder_of(company).await?.prefix())
        .send()
        .await
        .expect("the worker's key lists");
    Ok(page.contents().len())
}

/// Our staff end the contract and take it back; the company's people see it.
#[laravel::test]
async fn staff_end_a_contract_and_take_it_back(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let sam = fixtures::staff("Sam Cruz", "sam@recordant.test").await?;
    let staff = fixtures::sign_in(&app, &sam, fixtures::PASSWORD).await?;
    let inbox = async || {
        app.get("/inbox")
            .acting_as(&office.jose)
            .with_session(in_a(&office))
            .await
    };
    inbox()
        .await
        .assert_inertia()
        .equals("auth.company.readable_until", Value::Null);

    app.post(format!("/console/companies/{a}/end-contract"))
        .with_cookies_from(&staff)
        .await
        .assert_redirect_to("/console");
    let page = inbox().await;
    let page = page.assert_inertia();
    let until = page.prop("auth.company.readable_until");
    let day = laravel::now().timestamp().as_second() + 30 * 86_400;
    let expected = [day - 60, day].map(app::mail::manila);
    assert!(
        expected.iter().any(|day| until == Some(&json!(day))),
        "{until:?}"
    );
    let list = app.get("/console").acting_as(&sam).await;
    list.assert_inertia()
        .has("companies.0.readable_until")
        .equals("companies.1.readable_until", Value::Null);

    // Once more changes nothing: the day it ended stays.
    ended(a, 3).await?;
    assert!(leaving::set(a, true).await?);
    let still: Option<bool> =
        db::query!("SELECT leaving_at < now() - interval '2 days' FROM companies WHERE id = {a}")
            .scalar()
            .await?;
    assert_eq!(still, Some(true));

    app.post(format!("/console/companies/{a}/continue-contract"))
        .acting_as(&sam)
        .await
        .assert_redirect_to("/console");
    inbox()
        .await
        .assert_inertia()
        .equals("auth.company.readable_until", Value::Null);
    let events: Vec<_> = rows()
        .await?
        .into_iter()
        .filter(|row| row.event.starts_with("console.contract"))
        .map(|row| (row.event, row.actor, row.company))
        .collect();
    let row = |event: &str| (event.to_owned(), Some(sam.id), Some(a));
    assert_eq!(
        events,
        [
            row("console.contract_continued"),
            row("console.contract_ended")
        ]
    );

    // Only by someone who typed their password a moment ago.
    app.travel(11.minutes());
    app.post(format!("/console/companies/{a}/end-contract"))
        .with_cookies_from(&staff)
        .await
        .assert_invalid(&["reentry"]);
    inbox()
        .await
        .assert_inertia()
        .equals("auth.company.readable_until", Value::Null);

    let staff = fixtures::sign_in(&app, &sam, fixtures::PASSWORD).await?;
    let nobody = str::ulid();
    for what in ["end-contract", "continue-contract"] {
        app.post(format!("/console/companies/{nobody}/{what}"))
            .with_cookies_from(&staff)
            .await
            .assert_not_found();
        app.post(format!("/console/companies/{a}/{what}"))
            .acting_as(&office.pair.both)
            .await
            .assert_not_found();
    }
    Ok(())
}

/// Its people read, download and keep someone out, and change nothing else.
#[laravel::test]
async fn nothing_changes_while_a_company_is_leaving(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, b) = (office.pair.a.company, office.pair.b.company);
    ended(a, 1).await?;
    let before = everything(a).await?;
    let refused = app
        .post("/folders")
        .acting_as(&office.pair.both)
        .with_session(in_a(&office))
        .header("X-Inertia", "true")
        .header("Referer", "/folders")
        .form([("name", "Another")])
        .await;
    refused.assert_invalid_messages(&[("leaving", leaving::read_only())]);
    // Trash can be searched, and nothing in it put back.
    let refused = app
        .post(format!("/trash/documents/{}/restore", str::ulid()))
        .acting_as(&office.pair.both)
        .with_session(in_a(&office))
        .header("X-Inertia", "true")
        .header("Referer", "/trash")
        .await;
    refused.assert_invalid_messages(&[("leaving", leaving::read_only())]);
    let refused = app
        .post("/uploads")
        .acting_as(&office.jose)
        .with_session(in_a(&office))
        .json(json!({ "filename": "a.pdf", "size": 10, "mime_type": "application/pdf" }))
        .await;
    refused.assert_status(403);
    assert!(refused.text().contains(leaving::read_only()));
    assert!(leaving::read_only().contains("can be read and downloaded, but not changed"));
    assert_eq!(everything(a).await?, before);
    assert_eq!(folder_named(a, "Another").await?, None);

    // Whoever should no longer get in can still be kept out.
    app.post(format!("/people/{}/deactivated", office.pia.id))
        .acting_as(&office.pair.both)
        .with_session(json!({
            "company_id": a.to_string(),
            "reentry.confirmed_at": laravel::now().timestamp().as_second(),
        }))
        .form([("deactivated", "true")])
        .await
        .assert_redirect_to("/people");
    let out: Option<bool> = db::query!(
        "SELECT deactivated_at IS NOT NULL FROM memberships WHERE user_id = {office.pia.id} /* deactivated_at: either */"
    )
    .scalar()
    .await?;
    assert_eq!(out, Some(true));

    // An admin still takes the Activity log along, and whoever works in
    // another company too can go there.
    let file = app
        .post("/activity/export")
        .acting_as(&office.pair.both)
        .with_session(json!({
            "company_id": a.to_string(),
            "reentry.confirmed_at": laravel::now().timestamp().as_second(),
        }))
        .await;
    file.assert_ok();
    assert!(file.text().contains(&office.pia.name), "{}", file.text());
    // And a report (W10.7).
    app.post("/reports/export")
        .acting_as(&office.pair.both)
        .with_session(json!({
            "company_id": a.to_string(),
            "reentry.confirmed_at": laravel::now().timestamp().as_second(),
        }))
        .await
        .assert_ok();
    // Searching is reading, though it is sent as a form.
    for page in ["/search", "/trash"] {
        app.post(page)
            .acting_as(&office.pair.both)
            .with_session(in_a(&office))
            .form([("text", "lease")])
            .await
            .assert_ok();
    }
    app.post(format!("/companies/{b}/switch"))
        .acting_as(&office.pair.both)
        .with_session(in_a(&office))
        .form([("code", "123456")])
        .await
        .assert_invalid(&["code"]);

    // The database refuses by itself, table by table; what is not in this
    // list is refused too, so a new table is read-only from the start.
    let still_changes = BTreeSet::from([
        "activity_chain",
        "activity_log",
        "activity_payloads",
        // None is made, as is asked below; one that is there still reads, and
        // can be ended (W15.1).
        "connections",
        // They can still export their records (W9.6).
        "company_exports",
        "deletions_due",
        // What a Fact means changes nothing of it (W14.18).
        "fact_meanings",
        "fixity_checks",
        "fixity_notices",
        // Storage still learns which files to keep (W11.2).
        "held_files",
        // None is started, as is asked below; one that was still ends, and
        // its report goes (W15.4).
        "import_files",
        "imports",
        "invitations",
        "memberships",
        // No address is made and no sender approved, as is asked below, and
        // no mail arrives any more (tests/scan_mail.rs); what is there can be
        // stopped and removed (W10.4).
        "mail_addresses",
        "mail_files",
        "mail_messages",
        "mail_senders",
        // People read theirs, and choose when to have them by email (W10.5).
        "notifications",
        // What a file says changes nothing of it (W4.1).
        "page_places",
        "page_texts",
        "pages_read",
        // Nothing is sent to AI for it, as is asked in tests/ai.rs (W14.1).
        "ai_calls",
        "ai_months",
        // Searching still works, and is counted (W4.7).
        "search_counts",
        "security_log",
        // None is made and none opens anything, as is asked below and in
        // tests/sharing.rs; one that is there can be ended (W12.1).
        "share_link_openings",
        "share_links",
        "shared_files",
        // The same of links through which someone sends (W12.3).
        "upload_links",
        // Nothing more is made from a template, and what was asked for goes
        // with its upload (W14.10).
        "upload_templates",
        "uploads",
        "version_texts",
        // What the scanner finds in a stored file changes nothing of it (W16.8).
        "virus_checks",
        // No address is given, as is asked below; one that is there is still
        // told, and can be taken away (W15.2).
        "webhook_events",
        "webhooks",
    ]);
    // Asked in one statement: after an error the test's transaction is over.
    let grant = tables().await?.join(", ");
    let ask = format!(
        "GRANT DELETE ON {grant} TO recordant_app;
         CREATE FUNCTION pg_temp.refusing(p_tables text[]) RETURNS text LANGUAGE plpgsql AS $$
         DECLARE
             v_table text;
             v_refusing text[] := '{{}}';
         BEGIN
             FOREACH v_table IN ARRAY p_tables LOOP
                 BEGIN
                     EXECUTE format('DELETE FROM %I WHERE false', v_table);
                 EXCEPTION WHEN insufficient_privilege THEN
                     v_refusing := v_refusing || v_table;
                 END;
             END LOOP;
             RETURN array_to_string(v_refusing, ' ');
         END
         $$"
    );
    db::transaction(async |tx| tx.query(db::AssertSqlSafe(ask)).unprepared().await).await?;
    let refusing = async |company: Ulid| -> laravel::Result<BTreeSet<String>> {
        let names = tables().await?.join(" ");
        let found: Option<String> = tenancy::within(company, async |tx| {
            db::query!(
                tx,
                "SELECT pg_temp.refusing(string_to_array({names}::text, ' '))"
            )
            .scalar()
            .await
        })
        .await?;
        let found = found.unwrap_or_default();
        Ok(found.split_whitespace().map(ToOwned::to_owned).collect())
    };
    let expected: BTreeSet<String> = tables()
        .await?
        .into_iter()
        .filter(|table| !still_changes.contains(table.as_str()))
        .collect();
    assert_eq!(refusing(a).await?, expected);
    // 6 stands for a trigger before a row is added.
    let not_started: Option<i64> = db::query!(
        "SELECT count(*) FROM pg_trigger
         WHERE tgfoid = 'refuse_while_leaving'::regproc AND tgtype = 6 AND tgenabled = 'O'
           AND tgrelid IN ('imports'::regclass, 'import_files'::regclass, 'connections'::regclass, 'webhooks'::regclass,
                           'share_links'::regclass, 'share_link_openings'::regclass,
                           'upload_links'::regclass, 'mail_addresses'::regclass, 'mail_senders'::regclass)"
    )
    .scalar()
    .await?;
    assert_eq!(not_started, Some(9));
    // Deleting was tried. Adding and changing are refused by the same trigger:
    // 4, 8 and 16 stand for a row added, deleted and changed.
    let whole: Option<String> = db::query!(
        "SELECT string_agg(tgrelid::regclass::text, ' ') FROM pg_trigger
         WHERE tgfoid = 'refuse_while_leaving'::regproc AND tgtype & 28 = 28 AND tgenabled = 'O'"
    )
    .scalar()
    .await?;
    let whole = whole.unwrap_or_default();
    let whole: BTreeSet<String> = whole.split_whitespace().map(ToOwned::to_owned).collect();
    assert_eq!(whole, expected);
    assert_eq!(refusing(b).await?, BTreeSet::new());
    let settings = async |company: Ulid| {
        tenancy::within(company, async |tx| {
            db::query!(tx, "UPDATE companies SET idle_minutes = 20")
                .update()
                .await
        })
        .await
    };
    assert_eq!(settings(b).await?, 1);
    let read_only = |error: &laravel::Error| {
        let error = format!("{error:#}");
        assert!(error.contains("its records are read-only"), "{error}");
    };
    read_only(&settings(a).await.expect_err("read-only"));
    let word = tenancy::within(a, async |tx| {
        db::query!(
            tx,
            "UPDATE companies SET project_word = 'Matter', project_words = 'Matters'"
        )
        .update()
        .await
    })
    .await;
    read_only(&word.expect_err("read-only"));
    let emails = tenancy::within(a, async |tx| {
        db::query!(tx, "UPDATE companies SET fingerprint_emails = false")
            .update()
            .await
    })
    .await;
    read_only(&emails.expect_err("read-only"));
    let sharing = tenancy::within(a, async |tx| {
        db::query!(tx, "UPDATE companies SET share_links = 'nobody'")
            .update()
            .await
    })
    .await;
    read_only(&sharing.expect_err("read-only"));
    let ai = tenancy::within(a, async |tx| {
        db::query!(tx, "UPDATE companies SET ai = true")
            .update()
            .await
    })
    .await;
    read_only(&ai.expect_err("read-only"));
    let receiving = tenancy::within(a, async |tx| {
        db::query!(tx, "UPDATE companies SET upload_links = true")
            .update()
            .await
    })
    .await;
    read_only(&receiving.expect_err("read-only"));
    let id = str::ulid();
    let upload = tenancy::within(a, async |tx| {
        db::query!(
            tx,
            "INSERT INTO uploads (company_id, id, user_id, filename, mime_type, size_bytes, storage_key, s3_upload_id)
             SELECT {a}, {id}, {office.jose.id}, 'a.pdf', 'application/pdf', 1, storage_folder || '/a', 'u'
             FROM companies"
        )
        .insert()
        .await
    })
    .await;
    read_only(&upload.expect_err("read-only"));
    Ok(())
}

/// Nobody deletes a company that is not leaving, too soon, by another name,
/// or without an export it did not decline.
#[laravel::test(app = operator)]
async fn a_company_is_deleted_only_in_its_time(app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let a = pair.a.company;
    let place = TempDir::new()?;
    let file = place.path().join("certificate.txt");
    let file = file.to_str().expect("UTF-8");
    let name: Option<String> = db::query!("SELECT name FROM companies WHERE id = {a}")
        .scalar()
        .await?;
    let name = name.expect("a name");
    let before = everything(a).await?;
    let refused = async |name: &str, more: &str, why: &str| -> laravel::Result<()> {
        app.command(&format!("company:delete {a} \"{name}\" {file}{more}"))
            .await
            .assert_exit_code(1)
            .assert_error_output_contains(why);
        assert!(!std::path::Path::new(file).exists(), "no certificate");
        Ok(())
    };
    let all = " --without-export";
    refused(&name, all, "Its contract has not ended").await?;
    ended(a, 29).await?;
    refused(
        &name,
        all,
        "Its people can read and download its records until",
    )
    .await?;
    // To the second: once the thirty days are over, the next reason shows.
    let since: Option<Timestamp> = db::query!("SELECT leaving_at FROM companies WHERE id = {a}")
        .scalar()
        .await?;
    let until = leaving::last_day(since.expect("it is leaving"))?;
    app.travel_to(until);
    refused(&name, "", "No export was made since its contract ended.").await?;
    app.travel_back();
    ended(a, 31).await?;
    refused("Another", all, "is called \"Another\"").await?;
    refused(&name, "", "No export was made since its contract ended.").await?;
    // One from before does not count.
    let entry = str::ulid();
    db::query!(
        "INSERT INTO activity_log (company_id, id, actor_id, action, subject_type, subject_id, occurred_at)
         VALUES ({a}, {entry}, {pair.both.id}, 'company.exported', 'company', {a}, now() - interval '32 days')"
    )
    .insert()
    .await?;
    refused(&name, "", "No export was made since its contract ended.").await?;
    // Nor does one that an admin only asked for (W9.6): it is theirs once
    // they fetched it.
    let entry = str::ulid();
    db::query!(
        "SELECT activity_add({a}, {entry}, {pair.both.id}, 'company.export_asked', 'company', NULL, '{{}}'::jsonb)"
    )
    .select()
    .await?;
    refused(&name, "", "No export was made since its contract ended.").await?;
    let entry = str::ulid();
    db::query!(
        "SELECT activity_add({a}, {entry}, {pair.both.id}, 'company.exported', 'company', {a}, '{{}}'::jsonb)"
    )
    .select()
    .await?;
    std::fs::write(file, "another certificate")?;
    app.command(&format!("company:delete {a} \"{name}\" {file}"))
        .await
        .assert_exit_code(1)
        .assert_error_output_contains("cannot be written");
    assert_eq!(std::fs::read_to_string(file)?, "another certificate");
    let now: i64 = everything(a).await?.values().map(|(rows, _)| rows).sum();
    let then: i64 = before.values().map(|(rows, _)| rows).sum();
    assert!(now >= then);

    // The database has the last word.
    for (days, may) in [(29, false), (30, true)] {
        ended(a, days).await?;
        let id = str::ulid();
        let gone = db::transaction(async |_| {
            db::query!(
                "INSERT INTO deletions_due (company_id, id, kind, item_id, category)
                 VALUES ({a}, {id}, 'company', {a}, 'disposal')"
            )
            .insert()
            .await?;
            tenancy::within(a, async |tx| {
                db::query!(tx, "SELECT delete_this_company()")
                    .select()
                    .await
            })
            .await?;
            Err::<(), _>(laravel::Error::msg("undo"))
        })
        .await;
        let why = format!("{:#}", gone.expect_err("undone"));
        let expected = if may { "undo" } else { "and no sooner" };
        assert!(why.contains(expected), "{days}: {why}");
    }
    // A table that the delete does not know of stops all of it.
    let left = db::transaction(async |tx| {
        let table = format!(
            "CREATE TABLE forgotten (company_id varchar(26));
             GRANT SELECT ON forgotten TO recordant_purge;
             INSERT INTO forgotten VALUES ('{a}');
             INSERT INTO deletions_due (company_id, id, kind, item_id, category)
             VALUES ('{a}', '{}', 'company', '{a}', 'disposal')",
            str::ulid()
        );
        tx.query(db::AssertSqlSafe(table)).unprepared().await?;
        tenancy::within(a, async |tx| {
            db::query!(tx, "SELECT delete_this_company()")
                .select()
                .await
        })
        .await
    })
    .await;
    let why = format!("{:#}", left.expect_err("stopped"));
    assert!(why.contains("is left in forgotten"), "{why}");
    if storage_running() {
        std::fs::remove_file(file)?;
        app.command(&format!("company:delete {a} \"{name}\" {file}"))
            .await
            .assert_successful();
    }
    Ok(())
}

/// Every row, every copy of every file; and nothing of the other company.
#[laravel::test(app = operator)]
async fn all_of_it_goes_and_nothing_of_another_company(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let office = office().await?;
    let pair = &office.pair;
    let (a, b, maria) = (pair.a.company, pair.b.company, pair.both.id);
    let lease = *pair.a.documents.last().expect("the Lease");
    let theirs = *pair.b.documents.last().expect("B's Lease");
    let removed = stored(a, lease, maria).await?;
    storage().remove(&removed).await?;
    stored(a, lease, maria).await?;
    held(a).await?;
    stored(b, theirs, maria).await?;
    held(b).await?;
    copied(a).await?;
    copied(b).await?;
    exported(a).await?;
    exported(b).await?;
    more_rows(&office).await?;
    let before = everything(a).await?;
    let none: Vec<_> = before
        .iter()
        .filter(|(_, (rows, _))| *rows == 0)
        .map(|(table, _)| table.as_str())
        .collect();
    assert_eq!(none, ["deletions_due"], "these prove nothing");
    let (other, their_lease) = (everything(b).await?, whole(theirs).await?);
    let their_people = people(b).await?;
    db::query!(
        "UPDATE companies SET tin = '123456789000', idle_minutes = 20, project_word = 'Matter',
                project_words = 'Matters', sign_in_provider = 'google', sign_in_organisation = 'a.test'
         WHERE id = {a}"
    )
    .update()
    .await?;
    // Three emails could not be sent.
    for (id, about) in [
        ("of the company", a.to_string()),
        ("to Jose", office.jose.email.clone()),
        ("of another", b.to_string()),
    ] {
        db::query!(
            "INSERT INTO failed_jobs (job_id, connection, queue, payload, error, failed_at)
             VALUES ({id}, 'database', 'default', '{{\"to\":\"' || {about}::text || '\"}}', 'refused', now())"
        )
        .insert()
        .await?;
    }
    ended(a, 31).await?;

    let place = TempDir::new()?;
    let file = place.path().join("certificate.txt");
    let run = format!(
        "company:delete {a} \"{}\" {} --without-export",
        name_of(a).await?,
        file.to_str().expect("UTF-8")
    );
    // What is on legal hold goes only when the company knows of it (W11.2).
    app.command(&run)
        .await
        .assert_exit_code(1)
        .assert_error_output_contains("never released: Cruz case.");
    assert!(!file.exists(), "no certificate");
    assert_eq!(everything(a).await?["documents"], before["documents"]);
    app.command(&format!("{run} --despite-holds"))
        .await
        .assert_successful();
    for (table, (rows, _)) in everything(a).await? {
        // Our own log, and what waits for the ledger.
        assert!(
            rows == 0 || table == "security_log" || table == "deletions_due",
            "{table} has {rows}"
        );
    }
    let mut now = everything(b).await?;
    // Maria's sign-ins and the like are the same; only our log may grow.
    now.insert("security_log".to_owned(), other["security_log"].clone());
    assert_eq!(now, other);
    assert_eq!(whole(theirs).await?, their_lease);
    assert_eq!(people(b).await?, their_people);

    let prefix = folder_of(a).await?.prefix();
    assert!(storage().every_name(&prefix).await?.is_empty());
    assert_eq!(quarantined(a).await?, 0);
    assert_eq!(exports_of(a).await?, 0);
    assert_eq!(copies_of(a).await?, 0);
    let prefix = folder_of(b).await?.prefix();
    assert_eq!(storage().every_name(&prefix).await?.len(), 1);
    assert_eq!(quarantined(b).await?, 1);
    assert_eq!(exports_of(b).await?, 1);
    assert_eq!(copies_of(b).await?, 1);

    accounts_are_empty(&office, &app).await?;
    let said: Option<bool> = db::query!(
        "SELECT num_nonnulls(tin, idle_minutes, project_word, project_words, sign_in_provider, sign_in_organisation) = 0 FROM companies WHERE id = {a}"
    )
    .scalar()
    .await?;
    assert_eq!(
        said,
        Some(true),
        "nothing it told us of itself but its name"
    );
    let unsent: Option<String> = db::query!("SELECT string_agg(job_id, ',') FROM failed_jobs")
        .scalar()
        .await?;
    assert_eq!(unsent.as_deref(), Some("of another"));
    let certificate = std::fs::read_to_string(&file)?;
    for (list, said) in [
        ("documents", "Documents:"),
        ("versions", "Versions and files:"),
        ("contacts", "Contacts:"),
        ("projects", "Projects:"),
        ("memberships", "People with access:"),
        ("activity_log", "Activity log entries:"),
    ] {
        let line = certificate.lines().find(|line| line.contains(said));
        let number = line.and_then(|line| line.rsplit(' ').next());
        assert_eq!(number, Some(before[list].0.to_string().as_str()), "{list}");
    }
    let expires = laravel::now().timestamp().as_second() + 120 * 86_400;
    let day = app::mail::manila(expires);
    let day = day.rsplit_once(", ").expect("a time").0;
    assert!(certificate.contains(day), "it says until {day}");
    assert!(certificate.contains(&name_of(a).await?));

    // Again: nothing more happens, and it says the same.
    std::fs::remove_file(&file)?;
    app.command(&run).await.assert_successful();
    assert_eq!(std::fs::read_to_string(&file)?, certificate);
    let deleted: Vec<_> = rows()
        .await?
        .into_iter()
        .filter(|row| row.event == "company.deleted")
        .map(|row| row.company)
        .collect();
    assert_eq!(deleted, [Some(a)], "our own log has it, once");
    Ok(())
}

/// Rows in the tables a look-alike company has none in.
async fn more_rows(office: &Office) -> laravel::Result<()> {
    let (a, maria) = (office.pair.a.company, office.pair.both.id);
    let version: Option<Ulid> = db::query!(
        "SELECT version_id FROM original_files WHERE company_id = {a} ORDER BY version_id DESC LIMIT 1"
    )
    .scalar()
    .await?;
    let version = version.expect("a Version");
    let connection = fixtures::connection(a, maria, "read").await?;
    fixtures::webhook(a, connection).await?;
    let shared = fixtures::share_link(a, version, "Atty. Reyes", maria).await?;
    fixtures::upload_link(a, "Ana Reyes", maria).await?;
    fixtures::mail_address(a, maria).await?;
    fixtures::mail_sender(a, "copier@reyes.test", maria, maria).await?;
    let mail = fixtures::held_mail(a, "new@reyes.test").await?;
    db::query!(
        "INSERT INTO mail_files (company_id, upload_id, message_id, number)
         SELECT {a}, max(id), {mail}, 0 FROM uploads WHERE company_id = {a}"
    )
    .insert()
    .await?;
    let client = fixtures::user("Nina Uy", "nina@client.test").await?;
    let client = fixtures::outside(a, &client, maria).await?;
    fixtures::open_outside(a, office.contracts, client, (true, maria)).await?;
    db::query!(
        "INSERT INTO share_link_openings (company_id, link_id, visitor, bucket, opened_at)
         VALUES ({a}, {shared}, {shared}, '2026-12-29T02:10:00Z', '2026-12-29T02:12:30Z')"
    )
    .insert()
    .await?;
    db::query!(
        "INSERT INTO fixity_checks (company_id, version_id, checked_at, outcome) VALUES ({a}, {version}, now(), 'sound')"
    )
    .insert()
    .await?;
    db::query!(
        "WITH read AS (INSERT INTO version_texts (company_id, version_id, state, pages, pages_done)
             VALUES ({a}, {version}, 'read', 1, 1) RETURNING company_id, version_id)
         INSERT INTO page_texts (company_id, version_id, page, body, read_from)
         SELECT company_id, version_id, 1, 'What it says', 'file' FROM read"
    )
    .insert()
    .await?;
    db::query!(
        "INSERT INTO page_places (company_id, version_id, page, places) VALUES ({a}, {version}, 1, '[]')"
    )
    .insert()
    .await?;
    db::query!(
        "INSERT INTO previews (company_id, version_id, pages, ready) VALUES ({a}, {version}, 1, 1)"
    )
    .insert()
    .await?;
    db::query!("INSERT INTO searchable_copies (company_id, version_id) VALUES ({a}, {version})")
        .insert()
        .await?;
    support::findings::found(a, version, Some("OR-1"), None).await?;
    db::query!(
        "INSERT INTO unlockings (company_id, version_id, sealed, asked_by)
         SELECT company_id, id, 'x', created_by FROM versions WHERE id = {version}"
    )
    .insert()
    .await?;
    db::query!("INSERT INTO ai_months (company_id, month) VALUES ({a}, date '2026-12-01')")
        .insert()
        .await?;
    db::query!("UPDATE companies SET ai = true WHERE id = {a}")
        .update()
        .await?;
    let call = str::ulid();
    // As the worker, for whom the database asks whether it may be sent.
    tenancy::within_for_worker(a, async |tx| {
        db::query!(
            tx,
            "INSERT INTO ai_calls (company_id, id, version_id, asked_by, feature, month)
             SELECT company_id, {call}, id, created_by, 'details', date '2026-12-01' FROM versions WHERE id = {version}"
        )
        .insert()
        .await
    })
    .await?;
    db::query!(
        "INSERT INTO ai_readings (company_id, version_id, feature, asked_by)
         SELECT company_id, id, 'details', created_by FROM versions WHERE id = {version}"
    )
    .insert()
    .await?;
    fixtures::proposal(a, version, "Lessor", "R. Ang").await?;
    db::query!("INSERT INTO virus_checks (company_id, version_id, checked_at) VALUES ({a}, {version}, now())")
        .insert()
        .await?;
    let news = laravel::str::ulid();
    db::query!(
        "INSERT INTO notifications (company_id, id, user_id, kind, document_id, version_id)
         SELECT {a}, {news}, created_by, 'version_added', document_id, id FROM versions WHERE id = {version}"
    )
    .insert()
    .await?;
    db::query!(
        "INSERT INTO reminders (company_id, document_id, kind, day, days_before)
         SELECT {a}, document_id, 'expiry', '2027-01-31', 30 FROM versions WHERE id = {version}"
    )
    .insert()
    .await?;
    db::query!("INSERT INTO pages_read (company_id, month, pages) VALUES ({a}, '2026-12-01', 1)")
        .insert()
        .await?;
    db::query!(
        "INSERT INTO search_counts (company_id, day, searches) VALUES ({a}, '2026-12-01', 1)"
    )
    .insert()
    .await?;
    let folder = folder_of(a).await?.prefix();
    db::query!(
        "INSERT INTO derived_files (company_id, id, version_id, kind, storage_key, sha256, size_bytes, media_type)
         VALUES ({a}, new_ulid(), {version}, 'preview', {folder} || 'preview', repeat('a', 64), 1, 'image/webp')"
    )
    .insert()
    .await?;
    // Someone of our staff was let in (W9.1).
    let ours = fixtures::staff("Rey Ocampo", "rey@recordant.test").await?;
    fixtures::support(a, ours.id, Some((&office.pair.a.folders, 60))).await?;
    let link = str::ulid();
    // A legal hold that was never released (W11.2).
    let lease = *office.pair.a.documents.last().expect("the Lease");
    fixtures::hold(a, "Cruz case", "document", lease, maria).await?;
    // One that is kept longer (W11.1).
    db::query!(
        "INSERT INTO kept_longer (company_id, document_id, keep_until, reason, kept_by)
         VALUES ({a}, {lease}, '2099-01-01', 'An audit', {maria})"
    )
    .insert()
    .await?;
    // An industry pack it took (W13.1).
    let content: Content = serde_json::from_value(json!({
        "name": "Firms", "about": "", "word": null, "types": [], "folders": []
    }))?;
    let pack = fixtures::pack(&content, maria).await?;
    fixtures::publish(pack, &content, maria).await?;
    let taken = fixtures::preset_type(a, "contract").await?;
    fixtures::has_pack(a, pack, ("contract", taken)).await?;
    // A disposal nobody approved (W11.3).
    fixtures::disposal(a, lease, maria).await?;
    db::query!("INSERT INTO held_files (company_id, storage_key) VALUES ({a}, 'one')")
        .insert()
        .await?;
    for sql in [
        format!(
            "WITH made AS (INSERT INTO checklists (company_id, id, name, is_for, created_by)
                 VALUES ('{a}', '{link}', 'Supplier', 'contact', {maria}) RETURNING company_id, id),
             listed AS (INSERT INTO checklist_types (company_id, checklist_id, document_type_id)
                 SELECT company_id, id, (SELECT max(id) FROM document_types WHERE company_id = '{a}') FROM made)
             INSERT INTO record_checklists (company_id, checklist_id, contact_id)
             SELECT company_id, id, (SELECT max(id) FROM contacts WHERE company_id = '{a}') FROM made"
        ),
        format!(
            "INSERT INTO document_requests (company_id, id, contact_id, document_type_id, asked_of, asked_by)
             SELECT '{a}', '{link}', max(id), (SELECT max(id) FROM document_types WHERE company_id = '{a}'), {maria}, {maria}
             FROM contacts WHERE company_id = '{a}'"
        ),
        format!(
            "WITH said AS (INSERT INTO comments (company_id, id, document_id, author_id, body)
                 SELECT '{a}', '{link}', max(id), {maria}, 'Is it paid?' FROM documents WHERE company_id = '{a}'
                 RETURNING company_id, id)
             INSERT INTO comment_mentions (company_id, comment_id, user_id) SELECT company_id, id, {maria} FROM said"
        ),
        format!(
            "INSERT INTO document_links (company_id, id, document_id, type_id, contact_id, created_by)
             SELECT '{a}', '{link}', (SELECT max(id) FROM documents WHERE company_id = '{a}'),
                    (SELECT max(id) FROM link_types WHERE company_id = '{a}'),
                    (SELECT max(id) FROM contacts WHERE company_id = '{a}'), {maria}"
        ),
        // What a Document says of a Contact (W14.12).
        format!(
            "WITH said AS (INSERT INTO facts (company_id, id, contact_id, name, kind, text_value, recorded_by, source_version_id, source_page)
                 SELECT '{a}', '{link}', max(id), 'Owner', 'text', 'R. Ang', {maria},
                        (SELECT max(version_id) FROM version_states WHERE company_id = '{a}' AND state = 'official'), 1
                 FROM contacts WHERE company_id = '{a}'
                 RETURNING company_id, id, source_version_id)
             INSERT INTO fact_sources (company_id, fact_id, version_id, page, added_by)
             SELECT company_id, id, source_version_id, 1, {maria} FROM said"
        ),
        format!(
            "INSERT INTO document_relations (company_id, id, kind, from_id, to_id, created_by)
             SELECT '{a}', '{link}', 'amends', min(id), max(id), {maria} FROM documents WHERE company_id = '{a}'"
        ),
        // Who approves a type, and one asked for (W10.1).
        format!(
            "WITH asked AS (INSERT INTO approvals (company_id, id, version_id, document_type_id, asked_by)
                 SELECT v.company_id, '{link}', v.id, d.document_type_id, {maria}
                 FROM versions v JOIN documents d ON d.company_id = v.company_id AND d.id = v.document_id
                 WHERE v.company_id = '{a}' AND d.document_type_id IS NOT NULL ORDER BY v.id DESC LIMIT 1
                 RETURNING company_id, id, document_type_id),
             steps AS (INSERT INTO document_type_steps (company_id, type_id, position, user_id)
                 SELECT company_id, document_type_id, 1, {maria} FROM asked)
             INSERT INTO approval_steps (company_id, approval_id, position, user_id) SELECT company_id, id, 1, {maria} FROM asked"
        ),
        format!(
            "INSERT INTO invitations (company_id, id, email, name, role_id, token_hash, sent_at, expires_at, invited_by)
             SELECT '{a}', '{link}', 'new@example.test', 'New', max(id), repeat('c', 64), now(), now() + interval '7 days', {maria}
             FROM roles WHERE company_id = '{a}'"
        ),
        format!("INSERT INTO fixity_notices (company_id, since) VALUES ('{a}', now())"),
        format!(
            "INSERT INTO shared_files (company_id, document_id, storage_key)
             SELECT '{a}', max(id), '{folder}shared' FROM documents WHERE company_id = '{a}'"
        ),
        format!(
            "INSERT INTO scan_parts (company_id, id, upload_id, scan_sha256, pages, split_by)
             SELECT '{a}', '{link}', max(id), repeat('d', 64), '1-4', {maria} FROM uploads WHERE company_id = '{a}'"
        ),
        format!(
            "INSERT INTO upload_attachments (company_id, upload_id, link_type_id, contact_id)
             SELECT '{a}', (SELECT max(id) FROM uploads WHERE company_id = '{a}'),
                    (SELECT max(id) FROM link_types WHERE company_id = '{a}'),
                    (SELECT max(id) FROM contacts WHERE company_id = '{a}')"
        ),
        format!(
            "WITH import AS (INSERT INTO imports (company_id, id, started_by, folder_id)
                 SELECT '{a}', '{link}', {maria}, max(id) FROM folders WHERE company_id = '{a}' RETURNING company_id, id, folder_id)
             INSERT INTO import_files (company_id, import_id, number, path, size_bytes, folder_id, upload_id)
             SELECT company_id, id, 1, 'One.pdf', 1, folder_id, (SELECT max(id) FROM uploads WHERE company_id = '{a}') FROM import"
        ),
        format!(
            "INSERT INTO upload_templates (company_id, upload_id, template_id, number, says, link_type_id, project_id)
             SELECT '{a}', (SELECT max(id) FROM uploads WHERE company_id = '{a}'), '{link}', 1, '{{}}',
                    (SELECT max(id) FROM link_types WHERE company_id = '{a}'),
                    (SELECT max(id) FROM projects WHERE company_id = '{a}')"
        ),
        format!(
            "INSERT INTO document_type_folders (company_id, type_id, folder_id)
             SELECT '{a}', (SELECT max(id) FROM document_types WHERE company_id = '{a}'),
                    (SELECT max(id) FROM folders WHERE company_id = '{a}')
             ON CONFLICT DO NOTHING"
        ),
    ] {
        db::transaction(async |tx| tx.query(db::AssertSqlSafe(sql)).unprepared().await).await?;
    }
    db::query!(
        "INSERT INTO recovery_codes (user_id, code_hash)
         SELECT {office.jose.id}, repeat('a', 64) UNION ALL SELECT {maria}, repeat('b', 64)"
    )
    .insert()
    .await?;
    db::query!(
        "INSERT INTO sign_in_accounts (user_id, provider, subject)
         VALUES ({office.jose.id}, 'google', 'a'), ({maria}, 'google', 'b')"
    )
    .insert()
    .await?;
    let (key, other) = (str::ulid(), str::ulid());
    db::query!(
        "INSERT INTO passkeys (id, user_id, credential_id, name, credential)
         VALUES ({key}, {office.jose.id}, 'of-jose', 'Phone', '{{}}'::jsonb),
                ({other}, {maria}, 'of-maria', 'Phone', '{{}}'::jsonb)"
    )
    .insert()
    .await?;
    db::query!(
        "UPDATE users SET remember_token = 'remembered', mfa_secret = 'a secret', mfa_confirmed_at = now(),
                mfa_last_step = 1
         WHERE id = {office.jose.id}"
    )
    .update()
    .await?;
    db::query!(
        "INSERT INTO sessions (id, user_id, payload, last_activity)
         VALUES ('of-jose', {office.jose.id}, '{{}}', now()), ('of-maria', {maria}, '{{}}', now())"
    )
    .insert()
    .await?;
    let entry = str::ulid();
    tenancy::within(a, async |tx| {
        db::query!(
            tx,
            "SELECT activity_add({a}, {entry}, {maria}, 'folder.renamed', 'folder', NULL, '{{\"new\": \"Deeds\"}}'::jsonb)"
        )
        .select()
        .await
    })
    .await?;
    app::security::record(app::security::Event::CompanyExported { company: a }).await
}

async fn name_of(company: Ulid) -> laravel::Result<String> {
    let name: Option<String> = db::query!("SELECT name FROM companies WHERE id = {company}")
        .scalar()
        .await?;
    Ok(name.expect("a name"))
}

async fn people(company: Ulid) -> laravel::Result<Option<String>> {
    db::query!(
        "SELECT md5(string_agg(u::text, '|' ORDER BY u.id)) FROM users u
         WHERE u.id IN (SELECT user_id FROM memberships WHERE company_id = {company} /* deactivated_at: either */)"
    )
    .scalar()
    .await
}

/// Those who worked nowhere else have no account any more; Maria, who works
/// in the other company too, keeps hers.
async fn accounts_are_empty(office: &Office, app: &Application) -> laravel::Result<()> {
    let (jose, maria) = (&office.jose, &office.pair.both);
    let row = db::query!(
        "SELECT name, email, mfa_secret IS NULL AND mfa_confirmed_at IS NULL AND mfa_last_step IS NULL
                AND remember_token IS NULL AND email_verified_at IS NULL AS empty,
                password <> {jose.password} AS other
         FROM users WHERE id = {jose.id}"
    )
    .select()
    .await?;
    assert_eq!(row[0].try_get::<String>("name")?, "Former member");
    let email: String = row[0].try_get("email")?;
    assert_eq!(email, format!("left-{}@recordant.invalid", jose.id));
    assert!(row[0].try_get::<bool>("empty")? && row[0].try_get::<bool>("other")?);
    for (table, column) in [
        ("recovery_codes", "code_hash"),
        ("sign_in_accounts", "subject"),
        ("sessions", "id"),
        ("passkeys", "id"),
    ] {
        let sql = format!(
            "SELECT {column}::text AS id FROM {table} WHERE user_id IN ({}, {})",
            jose.id, maria.id
        );
        let left =
            db::transaction(async |tx| tx.query(db::AssertSqlSafe(sql.clone())).select().await)
                .await?;
        assert_eq!(left.len(), 1, "{table}");
    }
    app.post("/login")
        .form([("email", email.as_str()), ("password", fixtures::PASSWORD)])
        .await
        .assert_invalid(&["email"]);
    Ok(())
}

/// Someone with only the client portal of a company has their account from it
/// like the people who work there: it goes with that company, and stays when
/// they belong to another (D-261).
#[laravel::test(app = operator)]
async fn clients_go_with_their_only_company_and_with_no_other(
    app: Application,
) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let pair = look_alike::create().await?;
    let (a, b, maria) = (pair.a.company, pair.b.company, pair.both.id);
    // Whether they work in A and in B, and whether they have the client
    // portal of each: none, open, or ended.
    let cases = [
        ("a client", [false, false], [Some(true), None], false),
        (
            "a former client",
            [false, false],
            [Some(false), None],
            false,
        ),
        (
            "B's former client",
            [false, false],
            [Some(true), Some(false)],
            false,
        ),
        (
            "worked in A, B's former client",
            [true, false],
            [None, Some(false)],
            false,
        ),
        (
            "works in A, B's client",
            [true, false],
            [None, Some(true)],
            true,
        ),
        (
            "a client of both",
            [false, false],
            [Some(true), Some(true)],
            true,
        ),
        (
            "a client who works in B",
            [false, true],
            [Some(true), None],
            true,
        ),
        ("B's client", [false, false], [None, Some(true)], true),
    ];
    let mut people = Vec::new();
    for (number, (who, works, client, stays)) in cases.into_iter().enumerate() {
        let user = fixtures::user(who, &format!("person{number}@client.test")).await?;
        for (company, works, client) in [(a, works[0], client[0]), (b, works[1], client[1])] {
            if works {
                fixtures::member(company, user.id, "Staff").await?;
            }
            if let Some(open) = client {
                let id = fixtures::outside(company, &user, maria).await?;
                if !open {
                    db::query!("UPDATE outside_people SET ended_at = now() WHERE id = {id}")
                        .update()
                        .await?;
                }
            }
        }
        fixtures::sign_in(&app, &user, fixtures::PASSWORD).await?;
        db::query!(
            "INSERT INTO sessions (id, user_id, payload, last_activity) VALUES ({who}, {user.id}, '{{}}', now())"
        )
        .insert()
        .await?;
        db::query!(
            "INSERT INTO failed_jobs (job_id, connection, queue, payload, error, failed_at)
             VALUES ({who}, 'database', 'default', '{{\"to\":\"' || {user.email}::text || '\"}}', 'refused', now())"
        )
        .insert()
        .await?;
        people.push((who, user, stays));
    }
    ended(a, 31).await?;
    leaving::delete(
        a,
        &storage(),
        Confirmed {
            without_export: true,
            despite_holds: false,
        },
    )
    .await?
    .expect("in its time");

    for (who, user, stays) in people {
        let row = db::query!(
            "SELECT name = {user.name} AND email = {user.email} AND password = {user.password}
                    AND mfa_secret IS NOT NULL AS whole,
                    name = 'Former member' AND email = 'left-' || id || '@recordant.invalid'
                    AND password <> {user.password} AND mfa_secret IS NULL AS empty,
                    EXISTS (SELECT 1 FROM sessions WHERE user_id = {user.id}) AS signed_in,
                    EXISTS (SELECT 1 FROM failed_jobs WHERE job_id = {who}) AS unsent
             FROM users WHERE id = {user.id}"
        )
        .select()
        .await?;
        let is = |what: &str| row[0].try_get::<bool>(what);
        let found = (is("whole")?, is("empty")?, is("signed_in")?, is("unsent")?);
        assert_eq!(found, (stays, !stays, stays, stays), "{who}");
    }
    Ok(())
}

/// The company is gone from the console's work and from every check, its
/// name can be used again, and nothing brings it back.
#[laravel::test(app = operator)]
async fn a_deleted_company_stays_closed(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let pair = look_alike::create().await?;
    let a = pair.a.company;
    let sam = fixtures::staff("Sam Cruz", "sam@recordant.test").await?;
    let name = name_of(a).await?;
    app.command("activity:verify --keep")
        .await
        .assert_successful();
    ended(a, 36).await?;
    assert!(leaving::one_is_overdue().await?);
    leaving::delete(
        a,
        &storage(),
        Confirmed {
            without_export: true,
            despite_holds: false,
        },
    )
    .await?
    .expect("in its time");
    assert!(
        !leaving::one_is_overdue().await?,
        "nothing is late any more"
    );

    // The nightly check has no log to look for.
    app.command("activity:verify --keep")
        .await
        .assert_successful();
    app.command(&format!("activity:verify {a}"))
        .await
        .assert_exit_code(1)
        .assert_error_output_contains("No company has the id");
    let place = TempDir::new()?;
    let folder = place.path().to_str().expect("UTF-8");
    app.command(&format!(
        "company:export {a} {folder} maria@example.test Why"
    ))
    .await
    .assert_exit_code(1)
    .assert_error_output_contains("No company has the id");
    for command in ["fixity:check", "storage:sweep"] {
        app.command(&format!("{command} {a}"))
            .await
            .assert_exit_code(1);
    }

    let staff = fixtures::sign_in(&app, &sam, fixtures::PASSWORD).await?;
    for what in ["reactivate", "suspend", "end-contract", "continue-contract"] {
        app.post(format!("/console/companies/{a}/{what}"))
            .with_cookies_from(&staff)
            .await
            .assert_not_found();
    }
    // Nor is the name on its row corrected any more (D-264).
    app.post(format!("/console/companies/{a}/correct"))
        .with_cookies_from(&staff)
        .form([("name", "New"), ("legal_name", "New"), ("reason", "Why")])
        .await
        .assert_not_found();
    app.get("/console")
        .acting_as(&sam)
        .await
        .assert_inertia()
        .has("companies.0.deleted_at")
        .equals("companies.0.tin", Value::Null)
        .equals("companies.0.status", "suspended");
    app.post("/console/companies")
        .acting_as(&sam)
        .form([("name", name.as_str()), ("legal_name", "The same again")])
        .await
        .assert_redirect_to("/console");
    Ok(())
}

/// A backup from before brings all of it back, and finishing the restore
/// deletes it again, whether or not the contract had ended at the backup.
#[laravel::test(app = operator)]
async fn a_restore_does_not_bring_it_back(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let pair = look_alike::create().await?;
    let (a, b) = (pair.a.company, pair.b.company);
    let backup = Timestamp::from_second(laravel::now().timestamp().as_second() - 60)?;
    let before = everything(b).await?;
    let restored = db::transaction(async |_| {
        ended(a, 31).await?;
        leaving::delete(
            a,
            &storage(),
            Confirmed {
                without_export: true,
                despite_holds: false,
            },
        )
        .await?
        .expect("in its time");
        assert_eq!(ledger::copy_outside(&storage()).await?, 1);
        Err::<(), _>(laravel::Error::msg("the restore"))
    })
    .await;
    assert!(restored.is_err());
    let there = ledger::since(&storage(), a, backup).await?;
    assert_eq!(there.len(), 1);
    assert_eq!(there[0].item, Item::Company(a));
    assert!(everything(a).await?["documents"].0 > 0, "it is back");

    let finish = format!("restore:finish {backup} \"A disk failed\"");
    app.command(&finish)
        .await
        .assert_successful()
        .assert_output_contains(&format!("({a}): 1 item deleted again"))
        .assert_output_contains(&format!("({b}): 0 items deleted again"));
    let left = everything(a).await?;
    assert_eq!((left["documents"].0, left["activity_log"].0), (0, 0));
    app.command(&finish)
        .await
        .assert_successful()
        .assert_output_contains(&format!("({b}): 0 items"))
        .assert_output_missing(&a.to_string());
    let now = everything(b).await?;
    assert_eq!(now["documents"], before["documents"]);
    assert!(!leaving::delete_again(a).await?);
    app.command(&finish).await.assert_successful();
    Ok(())
}

/// What was deleted from a company that is only leaving goes again too.
#[laravel::test(app = operator)]
async fn a_restore_deletes_again_from_a_company_that_is_leaving(
    _app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let (_, _, draft) = support::trash::lease(&office);
    let a = office.pair.a.company;
    ended(a, 3).await?;
    let _queue = laravel::queue::fake();
    let again = app::trash::delete_again(a, Item::Version(draft), app::trash::Category::Disposal);
    assert_eq!(again.await?, app::trash::Again::Deleted);
    let company = Item::Company(a);
    let whole = app::trash::delete_again(a, company, app::trash::Category::Disposal);
    assert_eq!(whole.await?, app::trash::Again::Stays);
    // Only then: the next change is refused again.
    let refused = tenancy::within(a, async |tx| {
        db::query!(tx, "UPDATE documents SET title = 'Another'")
            .update()
            .await
    })
    .await;
    assert!(refused.is_err());
    Ok(())
}

/// We are told five days after the thirty, once, and once when it is done.
#[laravel::test(app = operator)]
async fn a_company_nobody_deleted_is_told(app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let a = pair.a.company;
    let mail = mail::fake();
    let watch = async || {
        app.command("company:watch").await.assert_successful();
    };
    watch().await;
    ended(a, 34).await?;
    watch().await;
    mail.assert_queued_times::<Alert>(0);
    ended(a, 36).await?;
    watch().await;
    watch().await;
    mail.assert_queued_times::<Alert>(1);
    mail.assert_queued_where::<Alert>(|email| {
        email.mailable().subject == "A company that left is still there"
    });
    ended(a, 1).await?;
    watch().await;
    mail.assert_queued_times::<Alert>(2);
    app.command("schedule:list")
        .await
        .assert_output_contains("company:watch")
        .assert_output_contains("queue:flush --hours=168");
    Ok(())
}
