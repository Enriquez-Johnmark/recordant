//! `production:check`: are this server's settings safe for clients (Q6,
//! D-177)? Part of every release (`RELEASING.md`), with the settings of the
//! server it is for, before anyone is let in.

use laravel::console::{Console, command};

use crate::production::{Server, problems};

/// Name every setting that is not safe for production, and end with 1 if
/// there is one.
#[command("production:check")]
pub async fn check(
    /// Check the settings of the scan worker instead of the web server.
    #[arg(long)]
    worker: bool,
    console: &mut Console,
) -> laravel::Result<u8> {
    let (server, name) = if worker {
        (Server::ScanWorker, "scan worker")
    } else {
        (Server::Web, "web server")
    };
    let problems = problems(&laravel::config(), server);
    if problems.is_empty() {
        console.success(format!("These settings are safe for a {name}."));
        return Ok(0);
    }
    for problem in problems {
        console.error(problem);
    }
    console.note(
        "Not safe for production",
        format!("Put these right before this {name} takes people's requests or files."),
    );
    Ok(1)
}
