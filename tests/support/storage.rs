//! Uploads against the S3-compatible server at [`ENDPOINT`]. A test that
//! needs it asks [`storage_running`] first.

use std::io::Write;

use app::storage::{Folder, Marks, Storage};
use app::testing::fixtures;
use app::{tenancy, versions};
use laravel::http::client;
use laravel::str::Ulid;
use sha2::{Digest, Sha256};

use super::antivirus::stand_in;
use laravel::testing::prelude::*;

pub const ENDPOINT: &str = "http://127.0.0.1:9000";

/// One process plays the web app and the worker here, so its key to
/// quarantine may do what either may. `tests/storage.rs` tries each on its
/// own, and the browser flows run the two apart.
pub fn app_with_storage() -> Application {
    configure_with_storage().create()
}

pub fn configure_with_storage() -> laravel::foundation::ApplicationBuilder {
    app::testing::configure().with_envs([
        ("STORAGE_ENDPOINT", ENDPOINT),
        ("QUARANTINE_ACCESS_KEY_ID", "dev-tests-quarantine"),
        ("QUARANTINE_SECRET_ACCESS_KEY", "dev-tests-quarantine"),
        ("DERIVED_ACCESS_KEY_ID", "dev-tests-derived"),
        ("DERIVED_SECRET_ACCESS_KEY", "dev-tests-derived"),
        ("EXPORTS_ACCESS_KEY_ID", "dev-tests-exports"),
        ("EXPORTS_SECRET_ACCESS_KEY", "dev-tests-exports"),
        ("ORIGINALS_ACCESS_KEY_ID", "dev-worker-originals"),
        ("ORIGINALS_SECRET_ACCESS_KEY", "dev-worker-originals"),
        ("ORIGINALS_READ_ACCESS_KEY_ID", "dev-web-originals"),
        ("ORIGINALS_READ_SECRET_ACCESS_KEY", "dev-web-originals"),
        ("SCAN_MAIL_ACCESS_KEY_ID", "dev-tests-mail"),
        ("SCAN_MAIL_SECRET_ACCESS_KEY", "dev-tests-mail"),
        ("UPLOAD_PART_MIB", "5"),
        ("ANTIVIRUS_SOCKET", stand_in()),
    ])
}

/// The same storage, but an originals bucket that does not exist: every
/// write of a clean file fails, and every reading of one.
pub fn app_without_originals() -> Application {
    app::testing::configure()
        .with_envs([
            ("STORAGE_ENDPOINT", ENDPOINT),
            ("QUARANTINE_ACCESS_KEY_ID", "dev-tests-quarantine"),
            ("QUARANTINE_SECRET_ACCESS_KEY", "dev-tests-quarantine"),
            ("DERIVED_ACCESS_KEY_ID", "dev-tests-derived"),
            ("DERIVED_SECRET_ACCESS_KEY", "dev-tests-derived"),
            ("EXPORTS_ACCESS_KEY_ID", "dev-tests-exports"),
            ("EXPORTS_SECRET_ACCESS_KEY", "dev-tests-exports"),
            ("ORIGINALS_ACCESS_KEY_ID", "dev-worker-originals"),
            ("ORIGINALS_SECRET_ACCESS_KEY", "dev-worker-originals"),
            ("ORIGINALS_READ_ACCESS_KEY_ID", "dev-web-originals"),
            ("ORIGINALS_READ_SECRET_ACCESS_KEY", "dev-web-originals"),
            ("ORIGINALS_BUCKET", "recordant-no-such-bucket"),
            ("UPLOAD_PART_MIB", "5"),
            ("ANTIVIRUS_SOCKET", stand_in()),
        ])
        .create()
}

/// The same storage, and no virus scanner.
pub fn app_without_scanner() -> Application {
    app::testing::configure()
        .with_envs([
            ("STORAGE_ENDPOINT", ENDPOINT),
            ("QUARANTINE_ACCESS_KEY_ID", "dev-tests-quarantine"),
            ("QUARANTINE_SECRET_ACCESS_KEY", "dev-tests-quarantine"),
            ("DERIVED_ACCESS_KEY_ID", "dev-tests-derived"),
            ("DERIVED_SECRET_ACCESS_KEY", "dev-tests-derived"),
            ("EXPORTS_ACCESS_KEY_ID", "dev-tests-exports"),
            ("EXPORTS_SECRET_ACCESS_KEY", "dev-tests-exports"),
            ("ORIGINALS_ACCESS_KEY_ID", "dev-worker-originals"),
            ("ORIGINALS_SECRET_ACCESS_KEY", "dev-worker-originals"),
            ("ANTIVIRUS_SOCKET", "/nowhere/clamd.sock"),
        ])
        .create()
}

pub fn storage_running() -> bool {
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

/// A PDF-looking file of `size` bytes.
pub fn pdf(size: usize) -> Vec<u8> {
    let mut bytes = b"%PDF-1.7\n".to_vec();
    bytes.resize(size, b'x');
    bytes
}

pub async fn put_part(url: &str, bytes: Vec<u8>) -> laravel::Result<()> {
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

/// Store `bytes` as Version 1 of a new Document in `folder`.
pub async fn stored(company: Ulid, folder: Ulid, by: i64, bytes: &[u8]) -> laravel::Result<Ulid> {
    let document = fixtures::document(company, "Deed of sale", by).await?;
    fixtures::file(company, document, folder).await?;
    let room = tenancy::within(company, async |tx| Folder::of(tx, company).await).await?;
    let file = tempfile::NamedTempFile::new()?;
    file.as_file().write_all(bytes)?;
    let stored = laravel::config()
        .section::<Storage>()
        .put_original(
            (&room, document),
            file.path(),
            hex::encode(Sha256::digest(bytes)),
            i64::try_from(bytes.len())?,
            "application/pdf",
            Marks::clean(Some(false)),
        )
        .await?;
    tenancy::within(company, async |tx| {
        versions::add(
            tx,
            company,
            document,
            &stored,
            "Deed, Peña.pdf",
            Some(by),
            None,
        )
        .await
    })
    .await?;
    Ok(document)
}
