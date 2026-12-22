//! Uploads against the S3-compatible server at [`ENDPOINT`]. A test that
//! needs it asks [`storage_running`] first.

use laravel::http::client;
use laravel::testing::prelude::*;

pub const ENDPOINT: &str = "http://127.0.0.1:9000";

pub fn app_with_storage() -> Application {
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

/// The same storage, but a documents bucket that does not exist: every
/// write of a clean file fails, and every reading of one.
pub fn app_without_a_documents_bucket() -> Application {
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
