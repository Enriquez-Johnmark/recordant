//! W7.6 (D-087, D-208): our servers and their queues, the alerts about them,
//! and what an outside monitor hears.

mod support;

use std::path::Path;
use std::process::Command;

use app::alerts::{self, Recipients};
use app::jobs::ReportServer;
use app::mail::Alert;
use app::servers::{self, Server};
use laravel::db;
use laravel::mail::{self, MailFake};
use laravel::queue;
use laravel::testing::prelude::*;
use laravel::time::{Timestamp, ToSpan};

fn us() -> Recipients {
    "ops@recordant.test, night@recordant.test"
        .parse()
        .expect("addresses")
}

/// A server that says how it is `ago` seconds before now.
async fn says(server: &str, disk: i64, clock: i64, ago: i64) -> laravel::Result<()> {
    let at = laravel::now().timestamp().as_second() - ago;
    db::query!(
        "INSERT INTO server_reports (server, disk_used, clock_off, reported_at)
         VALUES ({server}, {disk}, {clock}, to_timestamp({at}))
         ON CONFLICT (server) DO UPDATE SET disk_used = {disk}, clock_off = {clock}, reported_at = to_timestamp({at})"
    )
    .insert()
    .await?;
    Ok(())
}

/// A job in `queue`, due since `due` seconds, which a worker last held
/// `held` seconds ago.
async fn job(queue: &str, due: i64, held: Option<i64>) -> laravel::Result<()> {
    let now = laravel::now().timestamp().as_second();
    let (due, held) = (now - due, held.map(|held| now - held));
    db::query!(
        "INSERT INTO jobs (queue, payload, available_at, created_at, reserved_at)
         VALUES ({queue}, '{{}}', to_timestamp({due}), to_timestamp({due}), to_timestamp({held}::bigint))"
    )
    .insert()
    .await?;
    Ok(())
}

async fn no_jobs() -> laravel::Result<()> {
    db::query!("DELETE FROM jobs").delete().await?;
    Ok(())
}

/// How often everyone of us was told `subject`, through the queue and at
/// once.
fn told(mail: &MailFake, subject: &str) -> (usize, usize) {
    let to_both = |many: usize| {
        assert_eq!(many % 2, 0, "{subject}: both of us are told");
        many / 2
    };
    (
        to_both(
            mail.queued::<Alert>()
                .iter()
                .filter(|email| email.mailable().subject == subject)
                .count(),
        ),
        to_both(
            mail.sent::<Alert>()
                .iter()
                .filter(|email| email.mailable().subject == subject)
                .count(),
        ),
    )
}

/// Each alert fires at its limit and not before it, and is over when what
/// was wrong is right again.
#[laravel::test]
async fn we_are_told_of_servers_and_queues_in_trouble(app: Application) -> laravel::Result<()> {
    let us = us();
    let mail = mail::fake();
    app.travel_to("2027-01-04T02:00:00Z".parse::<Timestamp>()?);
    no_jobs().await?;

    // Within every limit: a disk just under it, a clock a second off, jobs
    // that wait as long as they may, are held by a worker, or may wait for
    // days.
    says("web", 84, 1000, 0).await?;
    says("worker", 0, 0, 0).await?;
    job("mail", 15 * 60, None).await?;
    job("mail", 3 * 3600, Some(15 * 60)).await?;
    job("mail", -3600, None).await?;
    job("scan", 6 * 3600, None).await?;
    job("read", 48 * 3600, Some(30)).await?;
    job("read-later", 90 * 3600, None).await?;
    job("pictures-later", 90 * 3600, None).await?;
    job("pictures", 6 * 3600, None).await?;
    alerts::look_at_the_servers(&us).await?;
    assert_eq!(mail.queued::<Alert>().len() + mail.sent::<Alert>().len(), 0);
    assert_eq!(alerts::lasting().await?, []);

    let cases = [
        (
            "A server's disk is nearly full",
            "Every server's disk has room again",
        ),
        (
            "A server's clock is wrong",
            "Every server's clock is right again",
        ),
        ("Nobody works on a queue", "Every queue is worked on again"),
        (
            "A job failed for good",
            "No job has failed for good since yesterday",
        ),
    ];
    says("worker", 85, 0, 0).await?;
    alerts::look_at_the_servers(&us).await?;
    assert_eq!(told(&mail, cases[0].0), (1, 0));
    says("web", 10, 1001, 0).await?;
    alerts::look_at_the_servers(&us).await?;
    assert_eq!(told(&mail, cases[1].0), (1, 0));
    job("scan", 6 * 3600 + 1, None).await?;
    alerts::look_at_the_servers(&us).await?;
    assert_eq!(told(&mail, cases[2].0), (1, 0));
    let failed = laravel::now().timestamp().as_second();
    db::query!(
        "INSERT INTO failed_jobs (job_id, connection, queue, payload, error, failed_at)
         VALUES ('one', 'database', 'scan', '{{}}', 'no', to_timestamp({failed}))"
    )
    .insert()
    .await?;
    alerts::look_at_the_servers(&us).await?;
    alerts::look_at_the_servers(&us).await?;
    for (starts, ends) in cases {
        assert_eq!(told(&mail, starts), (1, 0), "{starts}");
        assert_eq!(told(&mail, ends), (0, 0), "{ends}");
    }
    assert_eq!(alerts::lasting().await?.len(), 4);

    // A disk that hovers around the limit is not over.
    says("worker", 80, 0, 0).await?;
    says("web", 10, 0, 0).await?;
    no_jobs().await?;
    alerts::look_at_the_servers(&us).await?;
    assert_eq!(told(&mail, cases[0].1), (0, 0));
    assert_eq!(told(&mail, cases[1].1), (1, 0));
    assert_eq!(told(&mail, cases[2].1), (1, 0));
    says("worker", 79, 0, 0).await?;
    // A job that failed is news for a day.
    app.travel_to("2027-01-05T01:59:59Z".parse::<Timestamp>()?);
    alerts::look_at_the_servers(&us).await?;
    assert_eq!(told(&mail, cases[3].1), (0, 0));
    app.travel_to("2027-01-05T02:00:00Z".parse::<Timestamp>()?);
    alerts::look_at_the_servers(&us).await?;
    assert_eq!(told(&mail, cases[0].1), (1, 0));
    assert_eq!(told(&mail, cases[3].1), (1, 0));
    // What a failed job says of itself is in no email.
    assert_eq!(alerts::lasting().await?, []);
    Ok(())
}

/// When emails wait, ours would wait behind them: these two are sent at
/// once.
#[laravel::test]
async fn emails_that_wait_are_told_without_the_queue(app: Application) -> laravel::Result<()> {
    let us = us();
    let mail = mail::fake();
    app.travel_to("2027-01-04T02:00:00Z".parse::<Timestamp>()?);
    no_jobs().await?;
    job("mail", 15 * 60 + 1, None).await?;
    alerts::look_at_the_servers(&us).await?;
    alerts::look_at_the_servers(&us).await?;
    assert_eq!(told(&mail, "Emails are not being sent"), (0, 1));

    // A worker that died with one in its hands is no better, and after hours
    // it is still this alert and no second one.
    no_jobs().await?;
    job("mail", 7 * 3600, Some(7 * 3600)).await?;
    alerts::look_at_the_servers(&us).await?;
    assert_eq!(told(&mail, "Nobody works on a queue"), (0, 0));
    assert_eq!(told(&mail, "Emails are being sent again"), (0, 0));

    no_jobs().await?;
    alerts::look_at_the_servers(&us).await?;
    assert_eq!(told(&mail, "Emails are being sent again"), (0, 1));
    Ok(())
}

/// What lasts is told again a day later, with when it started, and no more
/// than once a day.
#[laravel::test]
async fn what_lasts_is_told_again_every_day(app: Application) -> laravel::Result<()> {
    let us = us();
    let mail = mail::fake();
    let still = "Still: A server's disk is nearly full";
    says("web", 91, 0, 0).await?;
    for (at, times) in [
        ("2027-01-04T02:00:00Z", 0),
        ("2027-01-05T00:59:59Z", 0),
        ("2027-01-05T01:00:00Z", 1),
        ("2027-01-05T01:05:00Z", 1),
        ("2027-01-05T23:59:59Z", 1),
        ("2027-01-06T00:00:00Z", 2),
    ] {
        app.travel_to(at.parse::<Timestamp>()?);
        alerts::look_at_the_servers(&us).await?;
        assert_eq!(told(&mail, still), (times, 0), "{at}");
    }
    assert_eq!(told(&mail, "A server's disk is nearly full"), (1, 0));
    mail.assert_queued_where::<Alert>(|email| {
        email.mailable().subject == still
            && email
                .mailable()
                .what
                .ends_with("It started on January 4, 2027, 10:00 AM.")
    });
    Ok(())
}

/// The outside monitor hears yes while the scheduler runs and emails go out,
/// and no more than yes or no.
#[laravel::test]
async fn a_monitor_hears_whether_recordant_works(app: Application) -> laravel::Result<()> {
    let hears = async |status: u16, words: &str| {
        let answer = app.get("/health").await;
        answer.assert_status(status);
        assert_eq!(answer.text(), words);
        assert!(answer.headers().get("set-cookie").is_none());
    };
    app.travel_to("2027-01-04T02:00:00Z".parse::<Timestamp>()?);
    no_jobs().await?;
    hears(503, "not ok").await;
    says("worker", 1, 0, 0).await?;
    hears(503, "not ok").await;
    says("web", 99, 9000, 15 * 60).await?;
    hears(200, "ok").await;
    says("web", 1, 0, 15 * 60 + 1).await?;
    hears(503, "not ok").await;
    says("web", 1, 0, 0).await?;
    job("mail", 15 * 60 + 1, None).await?;
    hears(503, "not ok").await;
    Ok(())
}

/// Whoever is on call reads `server:status` first when the monitor says "not
/// ok": a scheduler that stopped sends no alert, so the command says it.
#[laravel::test]
async fn a_scheduler_that_stopped_is_said(app: Application) -> laravel::Result<()> {
    app.travel_to("2027-01-04T02:00:00Z".parse::<Timestamp>()?);
    no_jobs().await?;
    says("web", 1, 0, 15 * 60).await?;
    app.command("server:status")
        .await
        .assert_successful()
        .assert_error_output_contains("Nothing is wrong that we were told of.");
    says("web", 1, 0, 15 * 60 + 1).await?;
    app.command("server:status")
        .await
        .assert_failed()
        .assert_error_output_contains("Look at its scheduler first")
        .assert_error_output_missing("Nothing is wrong");
    Ok(())
}

/// The load balancer asks each server by its address (W7.7). On a server the
/// app refuses every name but its own, so this answer comes before that
/// check: scripts/infrastructure-server.sh asks a real one.
#[laravel::test]
async fn the_load_balancer_can_ask_a_server(app: Application) -> laravel::Result<()> {
    let up = app.get("/up").header("host", "10.20.0.5:8000").await;
    up.assert_ok();
    // Nothing of ours has touched it: this header is on every other answer.
    assert!(up.headers().get("content-security-policy").is_none());
    let other = app.get("/health").await;
    assert!(other.headers().get("content-security-policy").is_some());
    Ok(())
}

/// Every five minutes each server says how it is, and someone who looks
/// after them can read it.
#[laravel::test]
async fn each_server_says_how_it_is(app: Application) -> laravel::Result<()> {
    let queued = queue::fake();
    let mail = mail::fake();
    app.command("schedule:list")
        .await
        .assert_output_contains("server:watch");
    says("web", 100, 9000, 3600).await?;
    app.command("server:watch").await.assert_successful();
    queued.assert_pushed_times::<ReportServer>(1);
    app.job(ReportServer {}).await.assert_succeeded();
    let reports = servers::reports().await?;
    let now = laravel::now().timestamp().as_second();
    assert_eq!(
        reports
            .iter()
            .map(|one| one.server.as_str())
            .collect::<Vec<_>>(),
        ["web", "worker"]
    );
    // As `df` says, but for what is written meanwhile.
    let folder = std::env::temp_dir();
    let said = Command::new("df")
        .arg("-P")
        .args([Path::new("."), &folder])
        .output()?;
    let used = String::from_utf8_lossy(&said.stdout)
        .split_whitespace()
        .filter_map(|word| word.strip_suffix('%')?.parse::<i64>().ok())
        .max()
        .expect("a disk");
    for one in &reports {
        assert!((one.disk_used - used).abs() <= 1, "{one:?}, not {used}");
        assert!(one.clock_off < 1000, "{one:?}");
        assert!(now - one.reported_at < 60, "{one:?}");
    }
    assert_eq!(mail.sent::<Alert>().len(), 0);
    // A clock an hour ahead is found out, and one an hour behind.
    for hours in [1, -1] {
        app.travel_to(laravel::now().plus(hours.hours()));
        servers::report(Server::Worker).await?;
        let off = servers::reports().await?[1].clock_off;
        assert!((3_590_000..3_610_000).contains(&off), "{hours}: {off}");
        app.travel_back();
    }
    servers::report(Server::Worker).await?;

    db::query!("DELETE FROM alerts").delete().await?;
    app.command("server:status")
        .await
        .assert_successful()
        .assert_output_contains("worker");
    says("worker", 90, 0, 0).await?;
    job("scan", 60, None).await?;
    alerts::look_at_the_servers(&us()).await?;
    app.command("server:status")
        .await
        .assert_failed()
        .assert_output_contains("90 %")
        .assert_output_contains("scan")
        .assert_error_output_contains("A server's disk is nearly full, since");
    Ok(())
}

/// A test reaches everyone on the list at once, and says so when the list is
/// empty.
#[laravel::test]
async fn a_test_reaches_everyone_who_gets_our_alerts(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    app.command("alerts:try")
        .await
        .assert_failed()
        .assert_error_output_contains("ALERTS_TO names nobody.");
    assert_eq!(alerts::try_out(&us()).await?, 2);
    assert_eq!(told(&mail, "This is a test of our alerts"), (0, 1));
    assert_eq!(alerts::lasting().await?, []);
    Ok(())
}
