//! D-122 criteria 1 and 2: resumable upload to quarantine, scan, move to clean.
//!
//! Needs an S3-compatible server at STORAGE_ENDPOINT (moto or MinIO; see the
//! spike README). Each test skips with a message when none is reachable,
//! unless REQUIRE_STORAGE=1 is set (as in CI): then a missing server fails
//! the test, so a skipped upload test can never look like a pass.

mod support;

use std::sync::LazyLock;

use app::jobs::{MakePictures, ScanUpload};
use app::models::User;
use app::storage::Storage;
use app::testing::fixtures;
use aws_sdk_s3::types::{CompletedMultipartUpload, CompletedPart};
use laravel::db;
use laravel::http::client;
use laravel::queue;
use laravel::str::Ulid;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::Value;
use sha2::{Digest, Sha256};
use support::storage::{app_with_storage, app_without_originals, pdf, put_part, storage_running};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const MIB: usize = 1024 * 1024;

async fn member() -> laravel::Result<User> {
    let user = fixtures::user("Alice", "alice@acme.test").await?;
    let company = fixtures::company("Acme Law", "acme").await?;
    fixtures::member(company, user.id, "Admin").await?;
    Ok(user)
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
        // Whoever comes by an address later cannot send with it.
        .inspect(|url| assert!(url.contains("X-Amz-Expires=900&"), "15 minutes: {url}"))
        .collect()
}

/// A part's address takes that part's bytes and no more, so nobody fills
/// our storage with one (Q6, D-177).
#[laravel::test(app = app_with_storage)]
async fn an_address_is_for_a_part_of_its_own_size(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let alice = member().await?;
    let started = app
        .post("/uploads")
        .acting_as(&alice)
        .json(json!({ "filename": "plan.pdf", "mime_type": "application/pdf", "size": 11 * MIB }))
        .await;
    let id = started.json()["id"].as_str().expect("id").to_owned();

    let urls = sign(&app, &alice, &id, &[1, 2, 3]).await;
    for (url, length) in urls.iter().zip([5 * MIB, 5 * MIB, MIB]) {
        for wrong in [length + 1, length - 1] {
            let refused = client::put(url)
                .body(pdf(wrong), "application/octet-stream")
                .await?;
            assert_eq!(refused.status(), 403, "{wrong} bytes: {url}");
        }
        put_part(url, pdf(length)).await?;
    }
    Ok(())
}

/// A file of 1 GB is taken, and one a byte larger is refused before anything
/// is sent (D-045, W3.2), wherever it is for.
#[laravel::test(app = app_with_storage)]
async fn a_file_over_1_gb_is_refused_before_it_is_sent(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let alice = member().await?;
    let start = async |size: usize| {
        app.post("/uploads")
            .acting_as(&alice)
            .json(json!({ "filename": "plans.pdf", "mime_type": "application/pdf", "size": size }))
            .await
    };
    let refused = start(1024 * MIB + 1).await;
    refused.assert_invalid(&["size"]);
    assert_eq!(
        refused.json()["errors"]["size"][0],
        "This file is too large. A file can be up to 1 GB."
    );
    let empty = start(0).await;
    empty.assert_invalid(&["size"]);
    assert_eq!(empty.json()["errors"]["size"][0], "This file is empty.");
    app.assert_database_count("uploads", 0).await;

    let started = start(1024 * MIB).await;
    started.assert_ok();
    // The tests send parts of 5 MB.
    assert_eq!(started.json()["part_count"], 205);
    Ok(())
}

/// One person cannot fill storage with uploads they never finish (D-191).
/// What a colleague began does not count, nor what storage dropped by now.
#[laravel::test(app = app_with_storage)]
async fn a_person_has_at_most_50_unfinished_uploads(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let alice = member().await?;
    let bob = fixtures::user("Bob", "bob@acme.test").await?;
    let company: Ulid = db::query!("SELECT id FROM companies")
        .scalar()
        .await?
        .expect("the company");
    fixtures::member(company, bob.id, "Admin").await?;
    let start = async |who: &User| {
        app.post("/uploads")
            .acting_as(who)
            .json(json!({ "filename": "a.pdf", "mime_type": "application/pdf", "size": 9 }))
            .await
    };
    start(&alice).await.assert_ok();
    start(&bob).await.assert_ok();
    let more = async |status: &'static str, days: i32, many: i32| {
        db::query!(
            "INSERT INTO uploads (company_id, id, user_id, filename, mime_type, size_bytes, storage_key, s3_upload_id, status, created_at)
             SELECT company_id, new_ulid(), user_id, filename, mime_type, size_bytes, storage_key || {status} || {days} || n, 'x', {status}, now() - make_interval(days => {days})
             FROM uploads, generate_series(1, {many}) n
             WHERE user_id = {alice.id} AND s3_upload_id <> 'x'"
        )
        .insert()
        .await
    };
    more("uploading", 8, 60).await?;
    more("rejected", 0, 60).await?;
    more("uploading", 6, 48).await?;
    start(&alice).await.assert_ok();

    let refused = start(&alice).await;
    refused.assert_invalid(&["size"]);
    assert_eq!(
        refused.json()["errors"]["size"][0],
        "Too many of your uploads are not finished. Finish or stop one first."
    );
    start(&bob).await.assert_ok();
    Ok(())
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

    // The clean copy is in the originals bucket, byte for byte.
    let config = laravel::config();
    let storage = config.section::<Storage>();
    let key: String = row.try_get("storage_key")?;
    let clean = storage
        .originals()?
        .get_object()
        .bucket(&storage.originals_bucket)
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

/// `alice` sends all of a small file, and has not finished: its id.
async fn sent(app: &Application, alice: &User, file: Vec<u8>) -> laravel::Result<String> {
    let started = app
        .post("/uploads")
        .acting_as(alice)
        .json(
            json!({ "filename": "lease.pdf", "mime_type": "application/pdf", "size": file.len() }),
        )
        .await;
    let id = started.json()["id"].as_str().expect("id").to_owned();
    let urls = sign(app, alice, &id, &[1]).await;
    put_part(&urls[0], file).await?;
    Ok(id)
}

async fn finish(app: &Application, alice: &User, id: &str) -> TestResponse {
    app.post(format!("/uploads/{id}/complete"))
        .acting_as(alice)
        .json(json!({}))
        .await
}

/// What storage knows the upload `id` by: its key and its own id for it.
async fn in_storage(id: &str) -> laravel::Result<(String, String)> {
    let row = db::query!("SELECT storage_key, s3_upload_id FROM uploads WHERE id = {id}")
        .select_one()
        .await?
        .expect("the upload");
    Ok((row.try_get("storage_key")?, row.try_get("s3_upload_id")?))
}

/// The answer to the first request is lost, or two tabs finish at once: the
/// file is checked once and becomes one Document (D-176).
#[laravel::test(app = app_with_storage)]
async fn an_upload_finished_twice_is_checked_once(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let alice = member().await?;
    for _ in 0..5 {
        let id = sent(&app, &alice, pdf(4096)).await?;
        let queue = queue::fake();
        let (one, two) = tokio::join!(finish(&app, &alice, &id), finish(&app, &alice, &id));
        for answer in [one, two] {
            answer.assert_ok().assert_json_path("status", "quarantined");
        }
        queue.assert_pushed_times::<ScanUpload>(1);
    }

    Ok(())
}

/// The address of [`storage_that_has_cleared_up`], a port of its own.
static CLEARED_UP: LazyLock<std::net::TcpListener> = LazyLock::new(|| {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
    listener.set_nonblocking(true).expect("a port");
    listener
});

fn app_with_storage_that_has_cleared_up() -> Application {
    let address = CLEARED_UP.local_addr().expect("its address");
    app::testing::configure()
        .with_envs([
            ("STORAGE_ENDPOINT", format!("http://{address}").as_str()),
            ("QUARANTINE_ACCESS_KEY_ID", "dev-tests-quarantine"),
            ("QUARANTINE_SECRET_ACCESS_KEY", "dev-tests-quarantine"),
            ("UPLOAD_PART_MIB", "5"),
        ])
        .create()
}

/// Storage as the second of two requests meets it when the first's file is
/// checked in between: it lists the parts, then knows of no upload and no
/// file. The check is written down just before it says so.
async fn storage_that_has_cleared_up(upload: Ulid) -> laravel::Result<()> {
    let listener = tokio::net::TcpListener::from_std(CLEARED_UP.try_clone()?)?;
    loop {
        let (mut stream, _) = listener.accept().await?;
        let mut asked = Vec::new();
        while !asked.windows(4).any(|end| end == b"\r\n\r\n") {
            stream.read_buf(&mut asked).await?;
        }
        let lists_the_bucket = asked
            .windows(b"list-type=2".len())
            .any(|part| part == b"list-type=2");
        let (status, body) = if lists_the_bucket {
            db::query!("UPDATE uploads SET status = 'clean' WHERE id = {upload}")
                .update()
                .await?;
            ("200 OK", "<ListBucketResult></ListBucketResult>")
        } else if asked.starts_with(b"GET") {
            (
                "200 OK",
                "<ListPartsResult><Part><PartNumber>1</PartNumber><ETag>a</ETag><Size>10</Size></Part></ListPartsResult>",
            )
        } else {
            ("404 Not Found", "<Error><Code>NoSuchUpload</Code></Error>")
        };
        let length = body.len();
        let answer = format!(
            "HTTP/1.1 {status}\r\ncontent-length: {length}\r\nconnection: close\r\n\r\n{body}"
        );
        stream.write_all(answer.as_bytes()).await?;
    }
}

/// The second request meets a file already checked and cleared away: it is
/// told so, never to send the file again (D-176).
#[laravel::test(app = app_with_storage_that_has_cleared_up)]
async fn an_upload_checked_during_the_second_finish_says_so(
    app: Application,
) -> laravel::Result<()> {
    let alice = member().await?;
    let company: Ulid = db::query!("SELECT company_id FROM memberships WHERE user_id = {alice.id}")
        .scalar()
        .await?
        .expect("acme");
    let upload = fixtures::upload(company, alice.id, "lease.pdf", "uploading", None).await?;
    let id = upload.to_string();

    tokio::select! {
        answer = finish(&app, &alice, &id) => {
            answer.assert_ok().assert_json_path("status", "clean");
        }
        stopped = storage_that_has_cleared_up(upload) => stopped?,
    }

    Ok(())
}

/// We stopped between storage making the whole file and our writing it down:
/// the browser finds every part there, finishes again, and it is checked.
#[laravel::test(app = app_with_storage)]
async fn an_upload_storage_finished_and_we_did_not_goes_on(
    app: Application,
) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let alice = member().await?;
    let id = sent(&app, &alice, pdf(4096)).await?;
    let (key, upload) = in_storage(&id).await?;
    let config = laravel::config();
    let storage = config.section::<Storage>();
    let quarantine = storage.quarantine()?;
    let listed = quarantine
        .list_parts()
        .bucket(&storage.quarantine_bucket)
        .key(&key)
        .upload_id(&upload)
        .send()
        .await
        .expect("the part");
    let part = CompletedPart::builder()
        .part_number(1)
        .set_e_tag(listed.parts()[0].e_tag().map(str::to_owned))
        .build();
    quarantine
        .complete_multipart_upload()
        .bucket(&storage.quarantine_bucket)
        .key(&key)
        .upload_id(&upload)
        .multipart_upload(CompletedMultipartUpload::builder().parts(part).build())
        .send()
        .await
        .expect("storage finishes");

    // A file of another size than was announced is not the one we wait for.
    for (size, found) in [(4097, false), (4096, true)] {
        db::query!("UPDATE uploads SET size_bytes = {size} WHERE id = {id}")
            .update()
            .await?;
        let seen = app
            .get(format!("/uploads/{id}"))
            .acting_as(&alice)
            .header("accept", "application/json")
            .await;
        assert_eq!(seen.status() == 200, found, "{size} bytes");
    }
    app.get(format!("/uploads/{id}"))
        .acting_as(&alice)
        .header("accept", "application/json")
        .await
        .assert_ok()
        .assert_json_path("uploaded", json!([1]));
    finish(&app, &alice, &id).await.assert_ok();
    app.assert_database_has("uploads", json!({ "id": id, "status": "clean" }))
        .await;
    app.assert_database_count("documents", 1).await;

    Ok(())
}

/// Storage dropped the parts: the browser is told there is nothing to carry
/// on with, and starts again, and finishing says so instead of failing.
#[laravel::test(app = app_with_storage)]
async fn an_upload_storage_dropped_starts_again(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let alice = member().await?;
    let id = sent(&app, &alice, pdf(4096)).await?;
    let (key, upload) = in_storage(&id).await?;
    let config = laravel::config();
    let storage = config.section::<Storage>();
    storage
        .quarantine()?
        .abort_multipart_upload()
        .bucket(&storage.quarantine_bucket)
        .key(&key)
        .upload_id(&upload)
        .send()
        .await
        .expect("storage drops it");

    app.get(format!("/uploads/{id}"))
        .acting_as(&alice)
        .header("accept", "application/json")
        .await
        .assert_not_found();
    finish(&app, &alice, &id).await.assert_invalid(&["parts"]);
    // Cancelling one storage no longer knows still takes it away.
    app.delete(format!("/uploads/{id}"))
        .acting_as(&alice)
        .await
        .assert_ok()
        .assert_json_path("status", "aborted");
    app.assert_database_missing("uploads", json!({ "id": id }))
        .await;

    Ok(())
}

/// Cancelled while it is finished: either it is gone and nothing is checked,
/// or it is checked and its record stays (D-176).
#[laravel::test(app = app_with_storage)]
async fn an_upload_is_cancelled_or_checked_never_both(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let alice = member().await?;
    // A little later each time, so that it meets every step of finishing.
    for later in 0..20 {
        let id = sent(&app, &alice, pdf(4096)).await?;
        let queue = queue::fake();
        let cancel = async {
            tokio::time::sleep(std::time::Duration::from_millis(later)).await;
            app.delete(format!("/uploads/{id}")).acting_as(&alice).await
        };
        let (finished, cancelled) = tokio::join!(finish(&app, &alice, &id), cancel);
        let kept: Option<String> = db::query!("SELECT status FROM uploads WHERE id = {id}")
            .scalar()
            .await?;
        if kept.is_some() {
            assert_eq!(kept.as_deref(), Some("quarantined"));
            finished.assert_ok();
            cancelled
                .assert_ok()
                .assert_json_path("status", "quarantined");
            queue.assert_pushed_times::<ScanUpload>(1);
        } else {
            // moto trips over a file finished and dropped at once, and then
            // answers with no error in it; real storage names one.
            assert!(
                finished.status().is_client_error() || finished.text().contains("no root element"),
                "{}",
                finished.text()
            );
            cancelled.assert_ok().assert_json_path("status", "aborted");
            queue.assert_nothing_pushed();
        }
    }

    Ok(())
}

/// Two runs of the job over one file it refuses: one refusal is written.
#[laravel::test(app = app_with_storage)]
async fn a_file_refused_by_two_runs_is_refused_once(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let alice = member().await?;
    let company_id: Ulid =
        db::query!("SELECT company_id FROM memberships WHERE user_id = {alice.id}")
            .scalar()
            .await?
            .expect("acme");
    let id = sent(&app, &alice, b"MZ\x90\x00\x03 not a document".to_vec()).await?;
    let queue = queue::fake();
    finish(&app, &alice, &id).await.assert_ok();
    drop(queue);

    let run = || ScanUpload {
        company_id,
        upload_id: id.parse().expect("an id"),
    };
    let (one, two) = tokio::join!(app.job(run()), app.job(run()));
    one.assert_succeeded();
    two.assert_succeeded();
    app.assert_database_has("uploads", json!({ "id": id, "status": "rejected" }))
        .await;
    app.assert_database_count("activity_log", 1).await;

    Ok(())
}

/// Once a file is accepted, another job makes what is shown of it (W3.6). One
/// that is refused is never opened for that.
#[laravel::test(app = app_with_storage)]
async fn only_an_accepted_file_is_prepared_to_be_shown(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let alice = member().await?;
    let program = b"MZ\x90\x00\x03 not a document".to_vec();
    for (file, asked) in [(program, 0), (pdf(4096), 1)] {
        let id = sent(&app, &alice, file).await?;
        let company_id: Ulid = db::query!("SELECT company_id FROM uploads WHERE id = {id}")
            .scalar()
            .await?
            .expect("acme");
        let queue = queue::fake();
        finish(&app, &alice, &id).await.assert_ok();
        let upload_id = id.parse().expect("an id");
        let check = ScanUpload {
            company_id,
            upload_id,
        };
        app.job(check).await.assert_succeeded();
        queue.assert_pushed_times::<MakePictures>(asked);
        let version: Option<Ulid> = db::query!(
            "SELECT v.id FROM versions v JOIN uploads u ON u.document_id = v.document_id
             WHERE u.id = {id}"
        )
        .scalar()
        .await?;
        for job in queue.pushed::<MakePictures>() {
            assert_eq!(
                (job.company_id, Some(job.version_id)),
                (company_id, version)
            );
        }
    }

    Ok(())
}

/// Object before row (D-075, D-149): when storage refuses the clean file,
/// no Version, Original file or Document is recorded, and the upload stays
/// in quarantine for the job to try again.
#[laravel::test(app = app_without_originals)]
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
    assert!(config.section::<Storage>().originals().is_err());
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
