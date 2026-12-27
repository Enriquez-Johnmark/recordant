//! Whether the file tools can run here (W3.4): Docker, and the images that
//! `scripts/tools-image.sh --tests` makes. A test that needs them asks
//! [`tools_ready`] first.

use std::process::{Command, Stdio};
use std::sync::LazyLock;

use super::pdfs::VERAPDF;

/// Whether the images are there. Where it must be (`REQUIRE_TOOLS=1`, as in
/// CI), a missing one fails the test instead of passing it over.
pub fn tools_ready() -> bool {
    static READY: LazyLock<bool> = LazyLock::new(|| {
        Command::new("docker")
            .args([
                "image",
                "inspect",
                "recordant-tools",
                "recordant-reader",
                VERAPDF,
            ])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
    });
    if !*READY {
        assert!(
            std::env::var_os("REQUIRE_TOOLS").is_none(),
            "REQUIRE_TOOLS is set, but the images are not all there: scripts/tools-image.sh --tests"
        );
        eprintln!("Skipped: the file tools are not there (scripts/tools-image.sh --tests).");
    }
    *READY
}
