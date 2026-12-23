//! Whether the virus scanner runs here (W3.4): `scripts/clamav.sh start`. A
//! test that needs it asks [`scanner_ready`] first.

use std::os::unix::net::UnixStream;

/// Whether the scanner answers. Where it must (`REQUIRE_ANTIVIRUS=1`, as in
/// CI), a missing one fails the test instead of passing it over.
pub fn scanner_ready() -> bool {
    let ready = UnixStream::connect("/tmp/recordant-clamav/socket/clamd.sock").is_ok();
    if !ready {
        assert!(
            std::env::var_os("REQUIRE_ANTIVIRUS").is_none(),
            "REQUIRE_ANTIVIRUS is set, but no virus scanner answers: scripts/clamav.sh start"
        );
        eprintln!("Skipped: no virus scanner answers (scripts/clamav.sh start).");
    }
    ready
}
