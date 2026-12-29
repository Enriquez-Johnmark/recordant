//! W2.10 (D-155, D-041, D-082): deleting what is in Trash permanently,
//! through the app's routes, in a look-alike pair of companies: who may (an
//! admin who manages the Folder, after a password re-entry), the category
//! and reason it needs, what goes and what stays, the one entry it leaves
//! and who reads it, what a data-subject erasure blanks, and the job that
//! removes the files once the rows are gone.

mod support;

use app::http::handlers::trash::{CATEGORY_NEEDED, REASON_NEEDED};
use app::jobs::RemoveFiles;
use app::models::User;
use app::storage::{Folder, Marks, Storage};
use app::testing::{fixtures, reentered};
use app::{abilities, activity, details, folders, reentry};
use laravel::db;
use laravel::queue;
use laravel::str::{self, Ulid};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::folders::{Office, in_a, logged, office, refused};
use support::trash::{filed, lease, left_of, trash_document, trash_version, whole};

/// Working in company A with the password typed a moment ago.
fn reentered_in_a(office: &Office) -> Value {
    json!({
        "company_id": office.pair.a.company.to_string(),
        "reentry.confirmed_at": laravel::now().timestamp().as_second(),
    })
}

/// Delete `item` (`documents/…` or `versions/…`) permanently, as `person`.
async fn delete(
    app: &Application,
    office: &Office,
    person: &User,
    item: &str,
    category: &str,
    reason: &str,
) -> TestResponse {
    app.delete(format!("/trash/{item}"))
        .acting_as(person)
        .with_session(reentered_in_a(office))
        .form([("category", category), ("reason", reason)])
        .await
}

/// The permanent-delete entries `person` can read, as (subject, payload).
async fn read_by(company: Ulid, person: i64) -> laravel::Result<Vec<(Ulid, Option<Value>)>> {
    let held = abilities::of(company, person).await?;
    Ok(activity::entries(company, person, held, 100)
        .await?
        .into_iter()
        .filter(|entry| entry.action.ends_with(".permanently_deleted"))
        .filter_map(|entry| Some((entry.subject_id?, entry.payload)))
        .collect())
}

const SHA: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

#[laravel::test]
async fn a_document_is_deleted_with_everything_of_it(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let office = office().await?;
    let a = office.pair.a.company;
    let maria = &office.pair.both;
    let (document, v1, v2) = lease(&office);
    fixtures::upload(a, maria.id, "lease.pdf", "clean", Some(document)).await?;
    let preview = str::ulid();
    db::query!(
        "INSERT INTO derived_files (company_id, id, version_id, kind, storage_key, sha256, size_bytes, media_type)
         VALUES ({a}, {preview}, {v1}, 'preview', (SELECT storage_folder || '/preview-k' FROM companies WHERE id = {a}), repeat('b', 64), 5, 'image/webp')"
    )
    .insert()
    .await?;
    let kept = filed(a, office.contracts, "Deed of sale", maria.id).await?;
    let theirs = *office.pair.b.documents.last().expect("B's Lease");
    // The words of every Version (W4.1).
    db::query!(
        "WITH read AS (INSERT INTO version_texts (company_id, version_id, state, pages, pages_done)
             SELECT company_id, version_id, 'read', 1, 1 FROM original_files RETURNING company_id, version_id)
         INSERT INTO page_texts (company_id, version_id, page, body, read_from)
         SELECT company_id, version_id, 1, 'What it says', 'file' FROM read"
    )
    .insert()
    .await?;
    // What people were told of it, and of what is kept (W10.5).
    db::query!(
        "INSERT INTO notifications (company_id, id, user_id, kind, document_id, version_id)
         SELECT {a}, '01J' || upper(substr(md5(v.id), 1, 23)), {maria.id}, 'version_added', v.document_id, v.id
         FROM versions v WHERE v.document_id IN ({document}, {kept})"
    )
    .insert()
    .await?;
    let others = (whole(kept).await?, whole(theirs).await?);
    assert!(others.0.contains("What it says"), "{}", others.0);

    trash_version(a, v2, maria.id).await?;
    trash_document(a, document, maria.id).await?;
    delete(
        &app,
        &office,
        maria,
        &format!("documents/{document}"),
        "clean_up",
        "  Filed twice  ",
    )
    .await
    .assert_redirect_to("/trash");

    assert_eq!(left_of(document, &[v1, v2]).await?, 0);
    let told: Option<i64> = db::query!("SELECT count(*) FROM notifications")
        .scalar()
        .await?;
    assert_eq!(told, Some(1));
    assert_eq!((whole(kept).await?, whole(theirs).await?), others);
    assert_eq!(
        logged(a, "document.permanently_deleted").await?,
        vec![(
            document,
            maria.id,
            json!({
                "folder_id": office.contracts.to_string(),
                "category": "clean_up",
                "reason": "Filed twice",
                "title": "Lease contract",
                "versions": [
                    { "number": 1, "sha256": SHA, "size": 10 },
                    { "number": 2, "sha256": SHA, "size": 10 },
                ],
            })
        )]
    );
    // The files go by a job on the worker, once the rows are gone.
    queue.assert_pushed_times::<RemoveFiles>(1);
    let files = [v1.to_string(), v2.to_string(), "preview-k".to_owned()];
    queue.assert_pushed_where::<RemoveFiles>(|job| {
        let mut names: Vec<_> = job.keys.iter().filter_map(|k| k.split_once('/')).collect();
        names.sort_unstable_by_key(|(_, name)| *name);
        // A mistake can be undone, so no copy goes for good (D-188).
        job.company_id == a
            && names
                .iter()
                .map(|(_, name)| *name)
                .eq(files.iter().map(String::as_str))
            && !job.every_copy
            && job.erased_document.is_none()
            && job.queue() == "scan"
    });

    // A second time there is nothing to delete.
    delete(
        &app,
        &office,
        maria,
        &format!("documents/{document}"),
        "clean_up",
        "Again",
    )
    .await
    .assert_not_found();
    Ok(())
}

#[laravel::test]
async fn a_single_version_is_deleted_and_the_document_stays(
    app: Application,
) -> laravel::Result<()> {
    let queue = queue::fake();
    let office = office().await?;
    let a = office.pair.a.company;
    let maria = &office.pair.both;
    let (document, v1, v2) = lease(&office);
    trash_version(a, v2, maria.id).await?;

    delete(
        &app,
        &office,
        maria,
        &format!("versions/{v2}"),
        "disposal",
        "Kept long enough",
    )
    .await
    .assert_redirect_to("/trash");
    assert_eq!(
        logged(a, "version.permanently_deleted").await?,
        vec![(
            v2,
            maria.id,
            json!({
                "document_id": document.to_string(),
                "folder_id": office.contracts.to_string(),
                "category": "disposal",
                "reason": "Kept long enough",
                "title": "Lease contract",
                "number": 2,
                "sha256": SHA,
                "size": 10,
            })
        )]
    );
    queue.assert_pushed_times::<RemoveFiles>(1);
    // Version 1 stays, and the number 2 is not given again.
    app.assert_database_has("versions", json!({ "id": v1.to_string(), "number": 1 }))
        .await;
    app.assert_database_missing("versions", json!({ "id": v2.to_string() }))
        .await;
    let v3 = fixtures::version(a, document, maria.id).await?;
    app.assert_database_has("versions", json!({ "id": v3.to_string(), "number": 3 }))
        .await;
    Ok(())
}

/// An admin who manages the Folder, with the password typed again, a
/// category and a reason: without any of them, nothing is deleted.
#[laravel::test]
async fn a_permanent_delete_needs_all_of_it(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let office = office().await?;
    let (a, b) = (office.pair.a.company, office.pair.b.company);
    let maria = &office.pair.both;
    let (document, v1, _) = lease(&office);
    let deed = filed(a, office.contracts, "Deed of sale", maria.id).await?;
    let draft = fixtures::version(a, deed, maria.id).await?;
    trash_document(a, document, maria.id).await?;
    trash_version(a, draft, maria.id).await?;
    fixtures::grant_person(a, office.contracts, office.jose.id, "manage").await?;
    let items = [format!("documents/{document}"), format!("versions/{draft}")];
    let before = (whole(document).await?, whole(deed).await?);

    for item in &items {
        // Jose manages the Folder but is no admin.
        delete(&app, &office, &office.jose, item, "clean_up", "Filed twice")
            .await
            .assert_forbidden();

        // No re-entry in the last ten minutes.
        app.delete(format!("/trash/{item}"))
            .acting_as(maria)
            .with_session(in_a(&office))
            .form([("category", "clean_up"), ("reason", "Filed twice")])
            .await
            .assert_invalid_messages(&[("reentry", reentry::NEEDED)]);

        for (category, reason, wrong) in [
            ("", "Filed twice", ("category", CATEGORY_NEEDED)),
            ("other", "Filed twice", ("category", CATEGORY_NEEDED)),
            ("clean_up", "", ("reason", REASON_NEEDED)),
            ("clean_up", "   ", ("reason", REASON_NEEDED)),
        ] {
            delete(&app, &office, maria, item, category, reason)
                .await
                .assert_invalid_messages(&[wrong]);
        }
        delete(&app, &office, maria, item, "clean_up", &"x".repeat(1001))
            .await
            .assert_invalid(&["reason"]);
    }

    // What is not in Trash is not there to delete: a Document, its Official
    // Version (D-041), or a Version of a Document in Trash.
    for item in [format!("documents/{deed}"), format!("versions/{v1}")] {
        delete(&app, &office, maria, &item, "clean_up", "Filed twice")
            .await
            .assert_not_found();
    }

    // Another company's, though she is an admin there too.
    let their_v2 = *office.pair.b.versions.last().expect("B's Draft");
    trash_version(b, their_v2, maria.id).await?;
    delete(
        &app,
        &office,
        maria,
        &format!("versions/{their_v2}"),
        "clean_up",
        "Filed twice",
    )
    .await
    .assert_not_found();
    let theirs = *office.pair.b.documents.last().expect("B's Lease");
    trash_document(b, theirs, maria.id).await?;
    let theirs_before = whole(theirs).await?;
    delete(
        &app,
        &office,
        maria,
        &format!("documents/{theirs}"),
        "clean_up",
        "Filed twice",
    )
    .await
    .assert_not_found();
    assert_eq!(whole(theirs).await?, theirs_before);

    // An admin without a grant on a Confidential folder, and with View only.
    let contract = filed(a, office.personnel, "Employment contract", office.jose.id).await?;
    trash_document(a, contract, office.jose.id).await?;
    let item = format!("documents/{contract}");
    delete(&app, &office, maria, &item, "erasure", "She asked")
        .await
        .assert_not_found();
    fixtures::grant_person(a, office.personnel, maria.id, "view").await?;
    delete(&app, &office, maria, &item, "erasure", "She asked")
        .await
        .assert_forbidden();
    assert_eq!(
        refused("folder:manage").await?,
        vec![(Some(maria.id), Some(a))]
    );

    assert_eq!((whole(document).await?, whole(deed).await?), before);
    queue.assert_nothing_pushed();
    for action in [
        "document.permanently_deleted",
        "version.permanently_deleted",
    ] {
        app.assert_database_missing("activity_log", json!({ "action": action }))
            .await;
    }
    Ok(())
}

/// Admins who manage the Folder read what was deleted from it; everyone
/// else, and every older entry about it, stays in the dark (D-056).
#[laravel::test]
async fn the_entry_is_read_by_admins_who_manage_the_folder(
    app: Application,
) -> laravel::Result<()> {
    let _queue = queue::fake();
    let office = office().await?;
    let a = office.pair.a.company;
    let maria = &office.pair.both;
    let ana = fixtures::user("Ana Lim", "ana@delacruz.test").await?;
    fixtures::member(a, ana.id, "Admin").await?;
    fixtures::grant_person(a, office.contracts, office.pia.id, "manage").await?;
    fixtures::grant_person(a, office.personnel, ana.id, "manage").await?;
    let (document, ..) = lease(&office);
    trash_document(a, document, maria.id).await?;
    delete(
        &app,
        &office,
        maria,
        &format!("documents/{document}"),
        "clean_up",
        "Filed twice",
    )
    .await
    .assert_redirect();

    let subjects = async |person: i64| -> laravel::Result<Vec<Ulid>> {
        Ok(read_by(a, person)
            .await?
            .into_iter()
            .map(|(subject, _)| subject)
            .collect())
    };
    assert_eq!(subjects(maria.id).await?, [document]);
    assert_eq!(subjects(ana.id).await?, [document]);
    // Pia manages the Folder and is no admin; Jose and Vera neither.
    for person in [&office.pia, &office.jose, &office.vera] {
        assert_eq!(subjects(person.id).await?, [], "{}", person.email);
    }
    // In the other company she sees none of it.
    assert_eq!(read_by(office.pair.b.company, maria.id).await?, vec![]);

    // From a Confidential folder: only the admin with a grant there.
    let contract = filed(a, office.personnel, "Employment contract", office.jose.id).await?;
    trash_document(a, contract, office.jose.id).await?;
    delete(
        &app,
        &office,
        &ana,
        &format!("documents/{contract}"),
        "disposal",
        "Kept long enough",
    )
    .await
    .assert_redirect();
    assert_eq!(subjects(ana.id).await?, [contract, document]);
    assert_eq!(subjects(maria.id).await?, [document]);

    // Once a Folder is gone, admins read it, unless it was Confidential.
    folders::delete(a, ana.id, office.personnel).await?;
    assert_eq!(subjects(maria.id).await?, [document]);
    assert_eq!(subjects(ana.id).await?, [document]);
    let deeds = fixtures::folder(a, None, "Deeds", false).await?;
    let deed = filed(a, deeds, "Deed of sale", maria.id).await?;
    trash_document(a, deed, maria.id).await?;
    delete(
        &app,
        &office,
        maria,
        &format!("documents/{deed}"),
        "clean_up",
        "Filed twice",
    )
    .await
    .assert_redirect();
    folders::delete(a, maria.id, deeds).await?;
    assert_eq!(subjects(ana.id).await?, [deed, document]);
    assert_eq!(subjects(office.pia.id).await?, []);
    Ok(())
}

/// A data-subject erasure blanks what every earlier entry says about the
/// Document, its Versions and those deleted before it, and leaves an entry
/// without a title. The other categories blank nothing.
#[laravel::test]
async fn an_erasure_blanks_every_earlier_entry(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let office = office().await?;
    let a = office.pair.a.company;
    let maria = &office.pair.both;
    let (document, v1, v2) = lease(&office);
    let deed = filed(a, office.contracts, "Deed of sale", maria.id).await?;
    let post = async |uri: String, form: &[(&'static str, String)]| {
        app.post(uri)
            .acting_as(maria)
            .with_session(in_a(&office))
            .form(form)
            .await
            .assert_redirect();
    };
    // A history with values in it: details changed (W2.5), moved, marked, a
    // Version deleted.
    let revision = details::of(a, maria.id, document).await?.revision;
    let contract = fixtures::preset_type(a, "contract").await?;
    post(
        format!("/documents/{document}/details"),
        &[
            ("revision", revision.to_string()),
            ("title", "Lease of Juan Dela Cruz".to_owned()),
            ("document_type", contract.to_string()),
        ],
    )
    .await;
    for id in [document, deed] {
        post(
            format!("/documents/{id}/move"),
            &[("folder", office.general.to_string())],
        )
        .await;
    }
    post(
        format!("/versions/{v2}/official"),
        &[("note", "For Juan Dela Cruz".to_owned())],
    )
    .await;
    post(format!("/versions/{v1}/trash"), &[("note", String::new())]).await;
    delete(
        &app,
        &office,
        maria,
        &format!("versions/{v1}"),
        "clean_up",
        "Old scan",
    )
    .await
    .assert_redirect();

    let blanked = async || -> laravel::Result<Vec<(String, bool)>> {
        db::query!(
            "SELECT l.action, p.payload = '{{}}'::jsonb AND p.redacted_at IS NOT NULL AS blank
             FROM activity_log l
             JOIN activity_payloads p ON p.company_id = l.company_id AND p.entry_id = l.id
             WHERE l.company_id = {a}
             ORDER BY (SELECT c.position FROM activity_chain c WHERE c.company_id = l.company_id AND c.entry_id = l.id)"
        )
        .select()
        .await?
        .iter()
        .map(|row| Ok((row.try_get("action")?, row.try_get("blank")?)))
        .collect()
    };
    let before = blanked().await?;
    assert!(
        before.iter().all(|(_, blank)| !blank),
        "a clean-up blanked something: {before:?}"
    );
    assert!(
        before
            .iter()
            .any(|(action, _)| action == "document.details_changed"),
        "the details never changed: {before:?}"
    );
    assert!(
        before.len() >= 6,
        "too short a history to mean anything: {before:?}"
    );

    post(
        format!("/documents/{document}/trash"),
        &[("note", String::new())],
    )
    .await;
    delete(
        &app,
        &office,
        maria,
        &format!("documents/{document}"),
        "erasure",
        "Request 12, received by email",
    )
    .await
    .assert_redirect();
    let after = blanked().await?;
    let kept: Vec<&str> = after
        .iter()
        .filter(|(_, blank)| !blank)
        .map(|(action, _)| action.as_str())
        .collect();
    // The other Document's move, and the erasure's own entry.
    assert_eq!(
        kept,
        ["document.moved", "document.permanently_deleted"],
        "{after:?}"
    );
    assert_eq!(after.len(), before.len() + 1);

    let erased = logged(a, "document.permanently_deleted").await?;
    assert_eq!(erased.len(), 1);
    assert_eq!(erased[0].2["title"], Value::Null);
    assert_eq!(erased[0].2["category"], "erasure");
    assert_eq!(erased[0].2["reason"], "Request 12, received by email");
    // The blanked entry of Version 1 names no Folder any more: nobody
    // reads it. The erasure's own is read as any other.
    let read: Vec<Ulid> = read_by(a, maria.id)
        .await?
        .into_iter()
        .map(|(subject, _)| subject)
        .collect();
    assert_eq!(read, [document]);
    Ok(())
}

/// A single Version's erasure blanks its own entries and its upload's,
/// which holds the file's name, and leaves the Document's others.
#[laravel::test]
async fn a_versions_erasure_blanks_only_its_own_entries(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let office = office().await?;
    let a = office.pair.a.company;
    let maria = &office.pair.both;
    let (document, v1, _) = lease(&office);
    let v3 = app::tenancy::within(a, async |tx| {
        for (upload, sha) in [
            ("lease.pdf", SHA.to_owned()),
            ("juan-dela-cruz.pdf", "c".repeat(64)),
        ] {
            let event = activity::Event::DocumentUploaded {
                document,
                upload: str::ulid(),
                filename: upload,
                sha256: &sha,
                size: 10,
                template: None,
                scan: None,
            };
            activity::record(tx, a, Some(maria.id), &event).await?;
        }
        let file = app::testing::stored(tx, a, &"c".repeat(64), 10).await?;
        app::versions::add(
            tx,
            a,
            document,
            &file,
            "juan-dela-cruz.pdf",
            Some(maria.id),
            None,
        )
        .await
    })
    .await?;
    // Revision labels are typed too, and go with their Version (W2.6).
    for (version, label) in [(v1, "Rev KEPT"), (v3.id, "Rev ERASED")] {
        app.post(format!("/versions/{version}/labels"))
            .acting_as(maria)
            .with_session(in_a(&office))
            .form([("revision_label", label)])
            .await
            .assert_redirect();
    }
    for version in [v1, v3.id] {
        app.post(format!(
            "/versions/{version}/{}",
            if version == v1 { "withdraw" } else { "trash" }
        ))
        .acting_as(maria)
        .with_session(in_a(&office))
        .form([("reason", "Signed in error")])
        .await
        .assert_redirect();
    }
    delete(
        &app,
        &office,
        maria,
        &format!("versions/{}", v3.id),
        "erasure",
        "Request 12",
    )
    .await
    .assert_redirect();

    let text: Option<String> = db::query!(
        "SELECT string_agg(payload::text, ' ') FROM activity_payloads WHERE company_id = {a}"
    )
    .scalar()
    .await?;
    let text = text.expect("payloads");
    assert!(
        !text.contains("juan-dela-cruz"),
        "the file's name is still in the log: {text}"
    );
    assert!(
        !text.contains("Rev ERASED") && text.contains("Rev KEPT"),
        "one label goes, the other stays: {text}"
    );
    assert!(
        text.contains("lease.pdf"),
        "another upload's entry was blanked"
    );
    assert!(
        text.contains("Signed in error"),
        "another Version's entry was blanked"
    );
    let own = logged(a, "version.permanently_deleted").await?;
    assert_eq!(
        (&own[0].2["title"], &own[0].2["number"]),
        (&Value::Null, &json!(3))
    );
    assert_eq!(logged(a, "version.trashed").await?[0].2, json!({}));
    Ok(())
}

// The file job, with an S3-compatible server on 127.0.0.1:9000 as in
// `tests/uploads.rs`: skipped without one unless REQUIRE_STORAGE=1 (CI).

const ENDPOINT: &str = "http://127.0.0.1:9000";

fn worker() -> Application {
    app::testing::configure()
        .with_envs([
            ("STORAGE_ENDPOINT", ENDPOINT),
            ("ORIGINALS_ACCESS_KEY_ID", "dev-worker-originals"),
            ("ORIGINALS_SECRET_ACCESS_KEY", "dev-worker-originals"),
            ("DERIVED_ACCESS_KEY_ID", "dev-worker-derived"),
            ("DERIVED_SECRET_ACCESS_KEY", "dev-worker-derived"),
        ])
        .create()
}

fn storage_running() -> bool {
    let up = std::net::TcpStream::connect("127.0.0.1:9000").is_ok();
    if !up {
        assert!(
            std::env::var("REQUIRE_STORAGE").as_deref() != Ok("1"),
            "REQUIRE_STORAGE=1 but no S3-compatible server at {ENDPOINT}"
        );
        eprintln!("skipped: no S3-compatible server at {ENDPOINT}");
    }
    up
}

/// Put a small file of a made-up Document of `company` in storage and give a
/// receipt for it.
async fn put(storage: &Storage, company: Ulid) -> laravel::Result<app::storage::Stored> {
    let folder = app::tenancy::within(company, async |tx| Folder::of(tx, company).await).await?;
    let file = std::env::temp_dir().join(format!("recordant-{}", str::ulid()));
    std::fs::write(&file, b"%PDF-1.7").expect("a temporary file");
    let stored = storage
        .put_original(
            (&folder, str::ulid()),
            &file,
            SHA.to_owned(),
            8,
            "application/pdf",
            Marks::clean(Some(false)),
        )
        .await;
    std::fs::remove_file(&file).ok();
    stored
}

/// The job removes the files the deleted rows named, keeps one another
/// Version still names, never touches another company's, and finds nothing
/// to complain about when it runs again.
#[laravel::test(app = worker)]
async fn the_job_removes_the_files_no_version_names(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let office = office().await?;
    let (a, b) = (office.pair.a.company, office.pair.b.company);
    let config = laravel::config();
    let storage = config.section::<Storage>();
    let (document, ..) = lease(&office);
    let gone_file = put(storage, a).await?;
    let shared_file = put(storage, a).await?;
    let their_file = put(storage, b).await?;
    // Another Version still names the shared file.
    app::tenancy::within(a, async |tx| {
        app::versions::add(
            tx,
            a,
            document,
            &shared_file,
            "copy.pdf",
            Some(office.pair.both.id),
            None,
        )
        .await
    })
    .await?;

    for _ in 0..2 {
        app.job(RemoveFiles {
            company_id: a,
            keys: vec![gone_file.key().to_owned(), shared_file.key().to_owned()],
            every_copy: false,
            erased_document: None,
        })
        .await
        .assert_succeeded();
        assert!(
            storage.still_there(&gone_file).await.is_err(),
            "the file is still there"
        );
        storage.still_there(&shared_file).await?;
    }

    app.job(RemoveFiles {
        company_id: a,
        keys: vec![their_file.key().to_owned()],
        every_copy: false,
        erased_document: None,
    })
    .await
    .assert_failed();
    storage.still_there(&their_file).await?;
    Ok(())
}

/// Rows before files (D-075): the deletion stands when the files cannot be
/// removed, and the job is what fails and is tried again. Here the process
/// has no keys to the originals bucket, as the web app never does.
#[laravel::test]
async fn a_failed_removal_never_brings_the_rows_back(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    let maria = &office.pair.both;
    let (document, v1, v2) = lease(&office);
    trash_document(a, document, maria.id).await?;
    // QUEUE_CONNECTION=sync in tests: the job runs, and fails, right away.
    app::trash::delete_document(
        &reentered(),
        a,
        maria.id,
        abilities::of(a, maria.id).await?,
        document,
        app::trash::Category::CleanUp,
        "Filed twice",
    )
    .await?;
    assert_eq!(left_of(document, &[v1, v2]).await?, 0);

    let folder = app::tenancy::within(a, async |tx| Folder::of(tx, a).await).await?;
    app.job(RemoveFiles {
        company_id: a,
        keys: vec![folder.new_file(document)],
        every_copy: false,
        erased_document: None,
    })
    .await
    .assert_failed();
    Ok(())
}
