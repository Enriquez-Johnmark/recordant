//! Runs on the worker every five minutes: whether the virus scanner answers,
//! and how old its signatures are (W3.3, D-193). Only the worker can reach
//! the scanner, and only the web server can send mail, so this writes down
//! what it heard and `src/alerts.rs` reads it. Nothing written for a while
//! means that the worker itself is down.

use laravel::config::Section;
use laravel::db;
use laravel::queue::{Queueable, job};

use crate::antivirus::{self, Antivirus};

#[derive(Queueable)]
pub struct AskScanner {}

#[job(name = "scanner.ask", queue = "scan", tries = 1)]
impl AskScanner {
    async fn handle(self, antivirus: Section<Antivirus>) -> laravel::Result<()> {
        let now = laravel::now().timestamp().as_second();
        match antivirus::signatures_made(&antivirus).await {
            Ok(made) => {
                let made = made.as_second();
                db::query!(
                    "UPDATE scanner_reports
                     SET asked_at = to_timestamp({now}), answered_at = to_timestamp({now}),
                         signatures_made_at = to_timestamp({made})"
                )
                .update()
                .await?;
            }
            Err(error) => {
                tracing::error!(%error, "The virus scanner does not answer");
                db::query!("UPDATE scanner_reports SET asked_at = to_timestamp({now})")
                    .update()
                    .await?;
            }
        }
        Ok(())
    }
}
