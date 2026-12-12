//! D-122 criteria 1 and 2: resumable upload to quarantine, scan, move to clean.
//!
//! Needs an S3-compatible server at STORAGE_ENDPOINT (moto or MinIO; see the
//! spike README). Each test skips with a message when none is reachable,
//! unless REQUIRE_STORAGE=1 is set (as in CI): then a missing server fails
//! the test, so a skipped upload test can never look like a pass.

use app::jobs::check_file;
use app::models::User;
use app::storage::Storage;
use app::testing::fixtures;
use laravel::db;
use laravel::http::client;
use laravel::str::Ulid;
use laravel::testing::prelude::*;
use serde_json::Value;
use sha2::{Digest, Sha256};

const ENDPOINT: &str = "http://127.0.0.1:9000";
const MIB: usize = 1024 * 1024;

fn app_with_storage() -> Application {
    app::testing::configure()
        .with_envs([
            ("STORAGE_ENDPOINT", ENDPOINT),
            ("QUARANTINE_ACCESS_KEY_ID", "test"),
            ("QUARANTINE_SECRET_ACCESS_KEY", "test"),
            ("DOCUMENTS_ACCESS_KEY_ID", "test"),
            ("DOCUMENTS_SECRET_ACCESS_KEY", "test"),
            ("UPLOAD_PART_MIB", "5"),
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

async fn member() -> laravel::Result<User> {
    let user = fixtures::user("Alice", "alice@acme.test").await?;
    let company = fixtures::company("Acme Law", "acme").await?;
    fixtures::member(company, user.id, "Admin").await?;
    Ok(user)
}

/// A PDF-looking file of `size` bytes.
fn pdf(size: usize) -> Vec<u8> {
    let mut bytes = b"%PDF-1.7\n".to_vec();
    bytes.resize(size, b'x');
    bytes
}

async fn put_part(url: &str, bytes: Vec<u8>) -> laravel::Result<()> {
    let response = client::put(url)
        .body(bytes, "application/octet-stream")
        .await?;
    assert!(
        response.status().is_success(),
        "storage refused part: {}",
        response.status()
    );
    Ok(())
}

async fn sign(app: &Application, user: &User, id: &str, parts: &[i32]) -> Vec<String> {
    let response = app
        .post(format!("/uploads/{id}/parts"))
        .acting_as(user)
        .json(json!({ "parts": parts }))
        .await;
    response.assert_ok();
    let body: Value = response.json();
    body["parts"]
        .as_array()
        .expect("parts")
        .iter()
        .map(|p| p["url"].as_str().expect("url").to_owned())
        .collect()
}

#[laravel::test(app = app_with_storage)]
async fn an_interrupted_upload_resumes_and_becomes_a_document(
    app: Application,
) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let alice = member().await?;
    let file = pdf(5 * MIB + 1234);
    let sha256 = hex::encode(Sha256::digest(&file));

    let started = app
        .post("/uploads")
        .acting_as(&alice)
        .json(json!({ "filename": "retainer.pdf", "mime_type": "application/pdf", "size": file.len() }))
        .await;
    started.assert_ok();
    let started: Value = started.json();
    let id = started["id"].as_str().expect("id").to_owned();
    assert_eq!(started["part_count"], 2);

    // First part arrives, then the connection "drops".
    let urls = sign(&app, &alice, &id, &[1]).await;
    put_part(&urls[0], file[..5 * MIB].to_vec()).await?;

    // Completing now is refused: part 2 is missing.
    app.post(format!("/uploads/{id}/complete"))
        .acting_as(&alice)
        .json(json!({}))
        .await
        .assert_invalid(&["parts"]);

    // Resume: storage reports what it already holds.
    let status = app
        .get(format!("/uploads/{id}"))
        .acting_as(&alice)
        .header("accept", "application/json")
        .await;
    status.assert_ok();
    let status: Value = status.json();
    assert_eq!(status["uploaded"], json!([1]));

    let urls = sign(&app, &alice, &id, &[2]).await;
    put_part(&urls[0], file[5 * MIB..].to_vec()).await?;

    app.post(format!("/uploads/{id}/complete"))
        .acting_as(&alice)
        .json(json!({}))
        .await
        .assert_ok()
        .assert_json_path("status", "quarantined");

    // QUEUE_CONNECTION=sync in tests, so the scan has run by now.
    let row = db::query!(
        "SELECT u.status, u.sha256, v.number, d.versions_made, o.storage_key, o.sha256 AS stored_sha256,
                o.size_bytes, o.media_type, o.filename, d.title
         FROM uploads u JOIN documents d ON d.company_id = u.company_id AND d.id = u.document_id
         JOIN versions v ON v.company_id = d.company_id AND v.document_id = d.id
         JOIN original_files o ON o.company_id = v.company_id AND o.version_id = v.id
         WHERE u.id = {id}"
    )
    .select_one()
    .await?
    .expect("the upload became a document");
    assert_eq!(row.try_get::<String>("status")?, "clean");
    assert_eq!(row.try_get::<String>("sha256")?, sha256);
    assert_eq!(
        row.try_get::<i64>("size_bytes")?,
        i64::try_from(file.len()).unwrap()
    );
    assert_eq!(row.try_get::<String>("media_type")?, "application/pdf");
    // Version 1 of its Document, with the file as received (W2.1, D-149).
    assert_eq!(row.try_get::<i32>("number")?, 1);
    assert_eq!(row.try_get::<i32>("versions_made")?, 1);
    assert_eq!(row.try_get::<String>("stored_sha256")?, sha256);
    assert_eq!(row.try_get::<String>("filename")?, "retainer.pdf");
    assert_eq!(row.try_get::<String>("title")?, "retainer.pdf");

    // The clean copy is in the documents bucket, byte for byte.
    let config = laravel::config();
    let storage = config.section::<Storage>();
    let key: String = row.try_get("storage_key")?;
    let clean = storage
        .documents()?
        .get_object()
        .bucket(&storage.documents_bucket)
        .key(&key)
        .send()
        .await
        .expect("clean copy");
    let bytes = clean.body.collect().await.expect("body").into_bytes();
    assert_eq!(hex::encode(Sha256::digest(&bytes)), sha256);

    app.assert_database_has("activity_log", json!({ "action": "document.uploaded" }))
        .await;

    Ok(())
}

#[laravel::test(app = app_with_storage)]
async fn a_disguised_program_is_rejected(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let alice = member().await?;
    let mut file = b"MZ\x90\x00\x03\x00\x00\x00\x04\x00\x00\x00\xff\xff".to_vec();
    file.resize(4096, 0);

    let started = app
        .post("/uploads")
        .acting_as(&alice)
        .json(json!({ "filename": "invoice.pdf", "mime_type": "application/pdf", "size": file.len() }))
        .await;
    let id = started.json()["id"].as_str().expect("id").to_owned();
    let urls = sign(&app, &alice, &id, &[1]).await;
    put_part(&urls[0], file).await?;
    app.post(format!("/uploads/{id}/complete"))
        .acting_as(&alice)
        .json(json!({}))
        .await
        .assert_ok();

    let status: Option<String> = db::query!("SELECT status FROM uploads WHERE id = {id}")
        .scalar()
        .await?;
    assert_eq!(status.as_deref(), Some("rejected"));
    app.assert_database_count("documents", 0).await;

    Ok(())
}

/// The same storage, but a documents bucket that does not exist: every
/// write of a clean file fails.
fn app_without_a_documents_bucket() -> Application {
    app::testing::configure()
        .with_envs([
            ("STORAGE_ENDPOINT", ENDPOINT),
            ("QUARANTINE_ACCESS_KEY_ID", "test"),
            ("QUARANTINE_SECRET_ACCESS_KEY", "test"),
            ("DOCUMENTS_ACCESS_KEY_ID", "test"),
            ("DOCUMENTS_SECRET_ACCESS_KEY", "test"),
            ("DOCUMENTS_BUCKET", "recordant-no-such-bucket"),
            ("UPLOAD_PART_MIB", "5"),
        ])
        .create()
}

/// Object before row (D-075, D-149): when storage refuses the clean file,
/// no Version, Original file or Document is recorded, and the upload stays
/// in quarantine for the job to try again.
#[laravel::test(app = app_without_a_documents_bucket)]
async fn a_file_storage_refuses_is_never_recorded(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let alice = member().await?;
    let file = pdf(4096);

    let started = app
        .post("/uploads")
        .acting_as(&alice)
        .json(json!({ "filename": "deed.pdf", "mime_type": "application/pdf", "size": file.len() }))
        .await;
    let id = started.json()["id"].as_str().expect("id").to_owned();
    let urls = sign(&app, &alice, &id, &[1]).await;
    put_part(&urls[0], file).await?;
    // The scan runs now (QUEUE_CONNECTION=sync) and fails at the clean copy.
    let _ = app
        .post(format!("/uploads/{id}/complete"))
        .acting_as(&alice)
        .json(json!({}))
        .await;

    let status: Option<String> = db::query!("SELECT status FROM uploads WHERE id = {id}")
        .scalar()
        .await?;
    assert_eq!(status.as_deref(), Some("quarantined"));
    for table in ["documents", "versions", "original_files"] {
        app.assert_database_count(table, 0).await;
    }

    Ok(())
}

#[laravel::test(app = app_with_storage)]
async fn a_user_without_a_company_cannot_use_uploads(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let alice = member().await?;
    let mallory = fixtures::user("Mallory", "mallory@other.test").await?;

    let started = app
        .post("/uploads")
        .acting_as(&alice)
        .json(json!({ "filename": "a.pdf", "mime_type": "application/pdf", "size": 10 }))
        .await;
    let id = started.json()["id"].as_str().expect("id").to_owned();

    // Mallory has no company: refused before the upload is even looked up.
    app.post(format!("/uploads/{id}/parts"))
        .acting_as(&mallory)
        .json(json!({ "parts": [1] }))
        .await
        .assert_forbidden();

    Ok(())
}

#[laravel::test]
fn the_web_process_cannot_write_clean_files(_app: Application) {
    // The default test env, like the web env, has no documents keys.
    let config = laravel::config();
    assert!(config.section::<Storage>().documents().is_err());
}

#[laravel::test]
fn file_checks_use_content_not_names() {
    assert_eq!(check_file(b"%PDF-1.7\n....", 13, 13), Ok("application/pdf"));
    assert!(
        check_file(b"MZ\x90\x00", 4, 4).is_err(),
        "Windows programs are refused"
    );
    assert!(
        check_file(b"%PDF-1.7", 8, 9).is_err(),
        "a short file is refused"
    );
    assert_eq!(check_file(b"Plain notes", 11, 11), Ok("text/plain"));
}

/// A user who belongs to the company `company_id`.
async fn user_in(name: &str, email: &str, company_id: Ulid) -> laravel::Result<User> {
    let user = fixtures::user(name, email).await?;
    fixtures::member(company_id, user.id, "Staff").await?;
    Ok(user)
}

#[laravel::test(app = app_with_storage)]
async fn colleagues_and_other_companies_cannot_touch_my_upload(
    app: Application,
) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let alice = member().await?;
    let acme: Ulid = db::query!("SELECT company_id FROM memberships WHERE user_id = {alice.id}")
        .scalar()
        .await?
        .expect("acme");
    let bravo = fixtures::company("Bravo", "bravo").await?;
    let bob = user_in("Bob", "bob@acme.test", acme).await?;
    let mallory = user_in("Mallory", "mallory@bravo.test", bravo).await?;

    let started = app
        .post("/uploads")
        .acting_as(&alice)
        .json(json!({ "filename": "a.pdf", "mime_type": "application/pdf", "size": 10 }))
        .await;
    started.assert_ok();
    let id = started.json()["id"].as_str().expect("id").to_owned();

    // A colleague in the same company, and a user in another company, get
    // "not found" on every route: they cannot even learn that it exists.
    for intruder in [&bob, &mallory] {
        app.get(format!("/uploads/{id}"))
            .acting_as(intruder)
            .await
            .assert_not_found();
        app.post(format!("/uploads/{id}/parts"))
            .acting_as(intruder)
            .json(json!({ "parts": [1] }))
            .await
            .assert_not_found();
        app.post(format!("/uploads/{id}/complete"))
            .acting_as(intruder)
            .json(json!({}))
            .await
            .assert_not_found();
        app.delete(format!("/uploads/{id}"))
            .acting_as(intruder)
            .await
            .assert_not_found();
    }
    app.assert_database_has("uploads", json!({ "id": id, "status": "uploading" }))
        .await;

    // The owner can abort it: the row goes and the upload is no longer found.
    app.delete(format!("/uploads/{id}"))
        .acting_as(&alice)
        .await
        .assert_ok()
        .assert_json_path("status", "aborted");
    app.assert_database_missing("uploads", json!({ "id": id }))
        .await;
    app.get(format!("/uploads/{id}"))
        .acting_as(&alice)
        .await
        .assert_not_found();

    Ok(())
}
