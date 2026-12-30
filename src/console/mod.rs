//! Console commands, and what runs on its own.

use laravel::schedule::{self, Schedule};

pub mod activity_chain;
pub mod ai;
pub mod company_export;
pub mod database_login;
pub mod exit;
pub mod facts;
pub mod fixity;
pub mod holds;
pub mod notifications;
pub mod previews;
pub mod production_settings;
pub mod restore;
pub mod restore_checks;
pub mod retention;
pub mod scan_mail;
pub mod search;
pub mod servers;
pub mod sign_in;
pub mod staff;
pub mod storage_sweep;
pub mod text;
pub mod two_step;
pub mod uploads;
pub mod viruses;
pub mod webhooks;

/// The server runs `schedule:run` every minute. Times are UTC: Manila is
/// always eight hours ahead.
#[schedule::tasks]
fn schedule(schedule: &mut Schedule) {
    // W3.3, D-193.
    schedule
        .command("uploads:watch")
        .every_minute()
        .without_overlapping()
        .on_one_runner();
    schedule
        .command("scanner:ask")
        .every_five_minutes()
        .on_one_runner();
    // W7.6, D-208.
    schedule
        .command("server:watch")
        .every_five_minutes()
        .without_overlapping()
        .on_one_runner();
    // 04:20 in Manila.
    schedule
        .command("uploads:clear")
        .daily_at("20:20")
        .on_one_runner();
    // W5.5, D-198.
    schedule
        .command("security:copy")
        .every_minute()
        .without_overlapping()
        .on_one_runner();
    // W7.4, D-199.
    schedule
        .command("ledger:copy")
        .every_minute()
        .without_overlapping()
        .on_one_runner();
    // 02:20 in Manila (W5.5, D-168).
    schedule
        .command("security:forget-old")
        .daily_at("18:20")
        .on_one_runner();
    // 02:40 in Manila (W5.2, D-197).
    schedule
        .command("activity:verify --keep")
        .daily_at("18:40")
        .without_overlapping()
        .on_one_runner();
    // W11.2, D-235.
    schedule
        .command("holds:lock")
        .every_fifteen_minutes()
        .without_overlapping()
        .on_one_runner();
    // 03:10 in Manila (W3.1, D-188).
    schedule
        .command("storage:sweep")
        .daily_at("19:10")
        .on_one_runner();
    // 03:30 in Manila. A job that failed for good holds what it was for, such
    // as an email with a name and an address, so it is not kept (W7.3, D-200).
    schedule
        .command("queue:flush --hours=168")
        .daily_at("19:30")
        .on_one_runner();
    // 04:15 in Manila (W3.6, D-192).
    schedule
        .command("previews:make")
        .daily_at("20:15")
        .on_one_runner();
    // 04:40 in Manila (W4.1, D-201).
    schedule
        .command("text:catch-up")
        .daily_at("20:40")
        .on_one_runner();
    // 04:55 in Manila (W4.7, D-205).
    schedule
        .command("search:measure")
        .daily_at("20:55")
        .on_one_runner();
    // W10.5, D-228.
    schedule
        .command("notifications:send")
        .every_minute()
        .without_overlapping()
        .on_one_runner();
    // 08:00 in Manila.
    schedule
        .command("notifications:send --daily")
        .daily_at("00:00")
        .without_overlapping()
        .on_one_runner();
    // W10.4, D-256.
    schedule
        .command("mail:take")
        .every_minute()
        .without_overlapping()
        .on_one_runner();
    // W14.1, D-259.
    schedule
        .command("ai:watch")
        .every_five_minutes()
        .without_overlapping()
        .on_one_runner();
    // W15.2, D-241.
    schedule
        .command("webhooks:send")
        .every_minute()
        .without_overlapping()
        .on_one_runner();
    // What a new Fact means (W14.18, D-246).
    schedule
        .command("facts:read")
        .every_minute()
        .without_overlapping()
        .on_one_runner();
    // 05:10 in Manila.
    schedule
        .command("webhooks:clear")
        .daily_at("21:10")
        .on_one_runner();
    // 08:05 in Manila (W7.3, D-200).
    schedule
        .command("company:watch")
        .daily_at("00:05")
        .on_one_runner();
    // 22:40 in Manila, when few people send files (W5.3, D-196).
    schedule
        .command("fixity:check")
        .daily_at("14:40")
        .on_one_runner();
    schedule
        .command("fixity:watch")
        .hourly_at(25)
        .without_overlapping()
        .on_one_runner();
    // 23:50 in Manila, an hour after the checks above (W16.8, D-257).
    schedule
        .command("viruses:check")
        .daily_at("15:50")
        .on_one_runner();
}
