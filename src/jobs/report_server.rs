//! Runs on the worker every five minutes and writes down how that server is
//! (W7.6, D-208).

use laravel::queue::{Queueable, job};

use crate::servers::{self, Server};

#[derive(Queueable)]
pub struct ReportServer {}

#[job(name = "server.report", queue = "scan", tries = 1)]
impl ReportServer {
    async fn handle(self) -> laravel::Result<()> {
        servers::report(Server::Worker).await
    }
}
