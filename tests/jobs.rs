//! W1.2: a queued job carries its company and does all its work inside the
//! company guard. `company_id: Ulid` is not optional, so a job cannot be built
//! or read back from the queue without a company; and a job with the wrong
//! company finds nothing under the guard and touches nothing.

use app::jobs::ScanUpload;
use app::testing::fixtures;
use laravel::db;
use laravel::model::create;
use laravel::str::{self, Ulid};
use laravel::testing::prelude::*;

use app::models::User;

/// A scan job pointed at another company's upload finds nothing under the
/// guard and changes nothing: no document, no version, no log entry, and the
/// upload stays in quarantine for the right company's job.
#[laravel::test]
async fn a_scan_job_for_the_wrong_company_touches_nothing(app: Application) -> laravel::Result<()> {
    let alice = create!(User {
        name: "Alice",
        email: "alice@acme.test",
        password: "correct horse battery"
    })
    .await?;
    let acme = fixtures::company("Acme", "acme").await?;
    let bravo = fixtures::company("Bravo", "bravo").await?;
    fixtures::member(acme, alice.id, "Admin").await?;
    let upload: Ulid = str::ulid();
    db::query!(
        "INSERT INTO uploads (company_id, id, user_id, filename, mime_type, size_bytes, storage_key, s3_upload_id, status)
         VALUES ({acme}, {upload}, {alice.id}, 'a.pdf', 'application/pdf', 10, 'k', 'u', 'quarantined')"
    )
    .insert()
    .await?;

    app.job(ScanUpload {
        company_id: bravo,
        upload_id: upload,
    })
    .await
    .assert_succeeded();

    app.assert_database_has(
        "uploads",
        json!({ "id": upload.to_string(), "status": "quarantined", "document_id": null }),
    )
    .await;
    app.assert_database_empty("documents").await;
    app.assert_database_empty("document_versions").await;
    app.assert_database_empty("audit_log").await;

    Ok(())
}
