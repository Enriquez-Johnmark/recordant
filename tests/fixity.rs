//! W5.3 (D-061, D-196): every stored file is read again within 90 days and
//! compared with what was stored. One that changed or is gone is found, told
//! to those it concerns and never given out, in a look-alike pair of
//! companies.

mod support;

use app::alerts::Alerts;
use app::duplicates;
use app::fixity::{self, Report};
use app::jobs::CheckFiles;
use app::mail::{Alert, FileNoLongerMatches};
use app::serving::NOT_AS_STORED;
use app::storage::{Folder, Marks, Storage, Stored, s3_error};
use app::testing::{fixtures, reentered};
use app::trash::{self, Category};
use app::{abilities, tenancy, versions};
use laravel::db;
use laravel::mail;
use laravel::queue;
use laravel::str::Ulid;
use laravel::testing::prelude::*;
use sha2::{Digest, Sha256};
use support::folders::{Office, in_a, office};
use support::storage::{ENDPOINT, app_with_storage, app_without_originals, storage_running};
use support::trash::{trash_document, whole};

fn storage() -> Storage {
    laravel::config().section::<Storage>().clone()
}

/// The same, and we are told of trouble.
fn app_that_tells_us() -> Application {
    app::testing::configure()
        .with_envs([
            ("STORAGE_ENDPOINT", ENDPOINT),
            ("ORIGINALS_ACCESS_KEY_ID", "dev-worker-originals"),
            ("ORIGINALS_SECRET_ACCESS_KEY", "dev-worker-originals"),
            ("ALERTS_TO", "ops@recordant.test"),
        ])
        .create()
}

/// `content` stored as a file of `document`, with its true fingerprint.
async fn put(company: Ulid, document: Ulid, content: &[u8]) -> laravel::Result<Stored> {
    let folder = tenancy::within(company, async |tx| Folder::of(tx, company).await).await?;
    let file = tempfile::NamedTempFile::new()?;
    std::fs::write(file.path(), content)?;
    storage()
        .put_original(
            (&folder, document),
            file.path(),
            hex::encode(Sha256::digest(content)),
            i64::try_from(content.len())?,
            "text/plain",
            Marks::clean(None),
        )
        .await
}

/// The next Version of `document`, of a file that is stored already.
async fn of(company: Ulid, document: Ulid, by: i64, stored: &Stored) -> laravel::Result<Ulid> {
    let version = tenancy::within(company, async |tx| {
        versions::add(tx, company, document, stored, "lease.txt", Some(by), None).await
    })
    .await?;
    Ok(version.id)
}

/// Company A and B, each with one stored file and no other: a Document in
/// General of A, and one in B's Inbox.
struct Two {
    office: Office,
    a: Ulid,
    b: Ulid,
    document: Ulid,
    version: Ulid,
    key: String,
    theirs: Ulid,
}

/// The pair's own files are rows alone, so they go.
async fn only_ours() -> laravel::Result<Office> {
    let office = office().await?;
    db::query!("SET LOCAL session_replication_role = replica")
        .statement()
        .await?;
    db::query!("DELETE FROM original_files").delete().await?;
    db::query!("SET LOCAL session_replication_role = origin")
        .statement()
        .await?;
    Ok(office)
}

async fn two() -> laravel::Result<Two> {
    let office = only_ours().await?;
    let (a, b) = (office.pair.a.company, office.pair.b.company);
    let document = fixtures::document(a, "Lease", office.jose.id).await?;
    fixtures::file(a, document, office.general).await?;
    let stored = put(a, document, b"the Lease of 2026").await?;
    let version = of(a, document, office.jose.id, &stored).await?;
    fixtures::state(a, version, "official").await?;
    let other = fixtures::document(b, "Lease", office.pair.both.id).await?;
    let same = put(b, other, b"the Lease of 2026").await?;
    let theirs = of(b, other, office.pair.both.id, &same).await?;
    Ok(Two {
        office,
        a,
        b,
        document,
        version,
        key: stored.key().to_owned(),
        theirs,
    })
}

/// Someone with a key of their own puts other content under that name.
async fn overwrite(key: &str, content: &'static [u8]) -> laravel::Result<()> {
    let storage = storage();
    storage
        .originals()?
        .put_object()
        .bucket(&storage.originals_bucket)
        .key(key)
        .body(content.to_vec().into())
        .send()
        .await
        .map_err(s3_error)?;
    Ok(())
}

fn night(company_id: Ulid) -> CheckFiles {
    CheckFiles {
        company_id,
        every: false,
        since: None,
        skipped: Vec::new(),
    }
}

/// What the checks of a Version found, the first one first.
async fn found(version: Ulid) -> laravel::Result<Vec<String>> {
    db::query!("SELECT outcome FROM fixity_checks WHERE version_id = {version} ORDER BY checked_at")
        .select()
        .await?
        .iter()
        .map(|row| row.try_get("outcome"))
        .collect()
}

/// The entries about checks in a company's Activity log: which Version,
/// what, and who did it.
async fn told(company: Ulid) -> laravel::Result<Vec<(Ulid, String, Option<i64>)>> {
    db::query!(
        "SELECT subject_id, action, actor_id FROM activity_log
         WHERE company_id = {company} AND action LIKE 'version.integrity%' ORDER BY id"
    )
    .select()
    .await?
    .iter()
    .map(|row| {
        Ok((
            row.try_get("subject_id")?,
            row.try_get("action")?,
            row.try_get("actor_id")?,
        ))
    })
    .collect()
}

/// The first criterion: a file changed in storage is found by the next
/// check. Its page and the Activity log say so, nobody gets it, its admins
/// and we are told once, and all of that ends when the right one is back.
#[laravel::test(app = app_that_tells_us)]
async fn a_changed_file_is_found_and_never_given_out(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let two = two().await?;
    let (office, version) = (&two.office, two.version);
    let page = async |app: &Application| {
        app.get(format!("/documents/{}", two.document))
            .acting_as(&office.vera)
            .with_session(in_a(office))
            .await
    };
    let download = async |app: &Application| {
        app.get(format!("/documents/{}/versions/1/download", two.document))
            .acting_as(&office.jose)
            .with_session(in_a(office))
            .await
    };
    page(&app)
        .await
        .assert_inertia()
        .equals("versions.official.file.checked", serde_json::Value::Null);

    // The night after it arrived.
    app.travel(1.days());
    for company in [two.a, two.b] {
        app.job(night(company)).await.assert_succeeded();
    }
    assert_eq!(found(version).await?, ["sound"]);
    assert_eq!(found(two.theirs).await?, ["sound"]);
    page(&app)
        .await
        .assert_inertia()
        .equals("versions.official.file.checked.sound", true);
    assert_eq!(told(two.a).await?, []);

    overwrite(&two.key, b"the Lease of 2025").await?;
    let mail = mail::fake();
    app.travel(1.days());
    for company in [two.a, two.b] {
        app.job(night(company)).await.assert_succeeded();
    }
    assert_eq!(found(version).await?, ["sound", "changed"]);
    let failed = (version, "version.integrity_failed".to_owned(), None);
    assert_eq!(told(two.a).await?, std::slice::from_ref(&failed));
    assert_eq!(told(two.b).await?, []);
    page(&app)
        .await
        .assert_inertia()
        .equals("versions.official.file.checked.sound", false);
    // Whoever may add Versions sees it beside each.
    app.get(format!("/documents/{}", two.document))
        .acting_as(&office.jose)
        .with_session(in_a(office))
        .await
        .assert_inertia()
        .equals("versions.all.0.file.checked.sound", false);
    let refused = download(&app).await;
    refused.assert_status(503);
    let said = NOT_AS_STORED.replace('\'', "&#039;");
    assert!(refused.text().contains(&said), "{}", refused.text());

    // Once, however often we look; and nobody of the other company.
    for _ in 0..2 {
        app.command("fixity:watch").await.assert_successful();
    }
    mail.assert_queued_times::<FileNoLongerMatches>(1);
    mail.assert_queued_where::<FileNoLongerMatches>(|email| {
        email.has_to(&office.pair.both.email)
            && email.mailable().company == office.pair.a.name
            && !email.mailable().over
    });
    mail.assert_queued_times::<Alert>(1);
    mail.assert_queued_where::<Alert>(|email| {
        email.has_to("ops@recordant.test")
            && email.mailable().subject == "A stored file is not what was stored"
    });

    // Found again every night until it is put right, with one entry.
    app.travel(1.days());
    app.job(night(two.a)).await.assert_succeeded();
    assert_eq!(told(two.a).await?, std::slice::from_ref(&failed));

    overwrite(&two.key, b"the Lease of 2026").await?;
    app.travel(1.days());
    app.job(night(two.a)).await.assert_succeeded();
    assert_eq!(
        found(version).await?,
        ["sound", "changed", "changed", "sound"]
    );
    let restored = (version, "version.integrity_restored".to_owned(), None);
    assert_eq!(told(two.a).await?, [failed, restored]);
    assert_eq!(download(&app).await.text(), "the Lease of 2026");
    for _ in 0..2 {
        app.command("fixity:watch").await.assert_successful();
    }
    mail.assert_queued_times::<FileNoLongerMatches>(2);
    mail.assert_queued_where::<FileNoLongerMatches>(|email| email.mailable().over);
    mail.assert_queued_times::<Alert>(2);
    Ok(())
}

/// A file that is gone is found too, and looked for again every night, also
/// when chance picks others.
#[laravel::test(app = app_with_storage)]
async fn a_missing_file_is_found(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let two = two().await?;
    storage().remove(&two.key).await?;
    app.job(night(two.a)).await.assert_succeeded();
    assert_eq!(found(two.version).await?, ["missing"]);
    assert_eq!(told(two.a).await?.len(), 1);

    // The second turn of a run takes none by chance.
    app.travel(1.days());
    let turn = CheckFiles {
        since: Some(fixity::now()),
        ..night(two.a)
    };
    app.job(turn).await.assert_succeeded();
    assert_eq!(found(two.version).await?, ["missing", "missing"]);
    Ok(())
}

/// The second criterion: no file waits more than 90 days, and the report
/// says so. Twenty of any are checked each night besides.
#[laravel::test(app = app_that_tells_us)]
async fn every_file_is_checked_within_90_days(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let office = only_ours().await?;
    let (a, jose) = (office.pair.a.company, office.jose.id);
    let document = fixtures::document(a, "Lease", jose).await?;
    for n in 0..60_u8 {
        let stored = put(a, document, &[n; 12]).await?;
        of(a, document, jose, &stored).await?;
    }
    let checked = async || -> laravel::Result<i64> {
        let made: Option<i64> = db::query!("SELECT count(*) FROM fixity_checks")
            .scalar()
            .await?;
        Ok(made.unwrap_or_default())
    };
    let report = async || fixity::report(a).await;
    assert_eq!(
        report().await?,
        Report {
            files: 60,
            waiting: 60,
            late: 0,
            failed: 0,
            oldest: None
        }
    );

    // All new ones in the first night, more than are looked up at once.
    app.job(night(a)).await.assert_succeeded();
    assert_eq!(checked().await?, 60);
    let first = report().await?;
    assert_eq!((first.waiting, first.late), (0, 0));

    // Twenty by chance while none is due.
    app.travel(79.days());
    app.job(night(a)).await.assert_succeeded();
    assert_eq!(checked().await?, 80);
    assert_eq!(report().await?.oldest, first.oldest);
    // Once in a run, not in each of its turns.
    app.travel(1.minutes());
    let later = CheckFiles {
        since: Some(fixity::now()),
        ..night(a)
    };
    app.job(later).await.assert_succeeded();
    assert_eq!(checked().await?, 80);

    // The other forty are due soon after.
    app.travel(2.days());
    app.job(night(a)).await.assert_succeeded();
    let now = report().await?;
    assert_ne!(now.oldest, first.oldest);
    assert_eq!((now.late, now.failed), (0, 0));

    // A check of all takes each once more.
    app.travel(1.hours());
    let before = checked().await?;
    let every = CheckFiles {
        every: true,
        ..night(a)
    };
    app.job(every).await.assert_succeeded();
    assert_eq!(checked().await?, before + 60);

    // Nobody checks any more: the report says so after 90 days.
    app.travel(90.days());
    assert_eq!(report().await?.late, 0);
    app.command(&format!("fixity:report {a}"))
        .await
        .assert_successful()
        .assert_output_contains("60 files, 0 not checked for more than 90 days");
    app.travel(1.seconds());
    assert_eq!(report().await?.late, 60);
    app.command(&format!("fixity:report {a}"))
        .await
        .assert_exit_code(1)
        .assert_output_contains("60 files, 60 not checked for more than 90 days");
    // And we are told, of the checks alone.
    let mail = mail::fake();
    app.command("fixity:watch").await.assert_successful();
    mail.assert_queued_times::<Alert>(1);
    mail.assert_queued_where::<Alert>(|email| {
        email.mailable().subject == "Stored files are not being checked"
    });
    Ok(())
}

/// A turn stops after a minute, so that files people send are not kept
/// waiting, and the rest of the run comes behind them.
#[laravel::test(app = app_with_storage)]
async fn a_turn_makes_room_after_a_minute(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let two = two().await?;
    let (a, jose) = (two.a, two.office.jose.id);
    for n in 0..20_u8 {
        let stored = put(a, two.document, &[n; 12]).await?;
        of(a, two.document, jose, &stored).await?;
    }
    let checks = async || -> laravel::Result<i64> {
        let checks: Option<i64> = db::query!("SELECT count(*) FROM fixity_checks")
            .scalar()
            .await?;
        Ok(checks.unwrap_or_default())
    };
    let queue = queue::fake();
    let began = fixity::now();
    let slow = async {
        while checks().await? == 0 {
            tokio::task::yield_now().await;
        }
        app.travel(2.minutes());
        laravel::Result::<()>::Ok(())
    };
    let (job, travelled) = tokio::join!(app.job(night(a)), slow);
    job.assert_succeeded();
    travelled?;
    assert!(checks().await? < 21, "it went on");
    queue.assert_pushed_times::<CheckFiles>(1);
    queue.assert_pushed_where::<CheckFiles>(|rest| {
        rest.company_id == a
            && !rest.every
            && rest
                .since
                .is_some_and(|since| (began..began + 60_000_000).contains(&since))
    });
    Ok(())
}

/// A run stops after twenty hours, whatever is left: the next one goes on.
#[laravel::test(app = app_with_storage)]
async fn a_run_stops_after_twenty_hours(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let two = two().await?;
    let (a, jose) = (two.a, two.office.jose.id);
    let another = fixtures::document(a, "Permit", jose).await?;
    let stored = put(a, another, b"a permit").await?;
    of(a, another, jose, &stored).await?;
    let hours = |hours: i64| hours * 60 * 60 * 1_000_000;
    let since = |since: i64| CheckFiles {
        every: true,
        since: Some(since),
        ..night(a)
    };
    let checks = async || -> laravel::Result<i64> {
        let checks: Option<i64> = db::query!("SELECT count(*) FROM fixity_checks")
            .scalar()
            .await?;
        Ok(checks.unwrap_or_default())
    };
    let now = fixity::now();
    app.job(since(now - hours(21))).await.assert_succeeded();
    assert_eq!(checks().await?, 1);
    app.job(since(now - hours(19))).await.assert_succeeded();
    assert_eq!(checks().await?, 2);
    Ok(())
}

/// One stored file with two Versions is read once and counts for both; a
/// new Version is never made of a file that no longer matches (W3.8).
#[laravel::test(app = app_with_storage)]
async fn a_shared_file_counts_for_each_of_its_versions(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let two = two().await?;
    let (a, jose) = (two.a, two.office.jose.id);
    let content = b"the Lease of 2026";
    let once = async |new: Stored| {
        tenancy::within(a, async |tx| {
            duplicates::store_once(tx, &storage(), a, new).await
        })
        .await
    };
    let copy = fixtures::document(a, "Lease, copy", jose).await?;
    let same = once(put(a, copy, content).await?).await?;
    assert_eq!(same.key(), two.key);
    let second = of(a, copy, jose, &same).await?;

    // As long as it was, so that only the check can tell.
    overwrite(&two.key, b"the Lease of 2025").await?;
    app.job(night(a)).await.assert_succeeded();
    assert_eq!(found(two.version).await?, ["changed"]);
    assert_eq!(found(second).await?, ["changed"]);

    let new = put(a, copy, content).await?;
    let key = new.key().to_owned();
    assert_eq!(once(new).await?.key(), key);
    Ok(())
}

/// One file that cannot be read keeps no other from its check and is not
/// called changed. When none can, the run stops and fails.
#[laravel::test(app = app_without_originals)]
async fn a_file_that_cannot_be_read_is_not_called_changed(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let office = office().await?;
    let (a, both) = (office.pair.a.company, office.pair.both.id);
    let document = fixtures::document(a, "Lease", both).await?;
    for _ in 0..5 {
        fixtures::version(a, document, both).await?;
    }
    // Each a file of its own; those of the fixtures share one.
    db::query!("SET LOCAL session_replication_role = replica")
        .statement()
        .await?;
    db::query!(
        "UPDATE original_files SET storage_key = storage_key || version_id WHERE company_id = {a}"
    )
    .update()
    .await?;
    app.job(night(a)).await.assert_failed();

    let b = office.pair.b.company;
    db::query!("DELETE FROM original_files WHERE company_id = {b}")
        .delete()
        .await?;
    db::query!("SET LOCAL session_replication_role = origin")
        .statement()
        .await?;
    let alone = fixtures::document(b, "Lease", both).await?;
    fixtures::version(b, alone, both).await?;
    app.job(night(b)).await.assert_succeeded();
    let made: Option<i64> = db::query!("SELECT count(*) FROM fixity_checks")
        .scalar()
        .await?;
    assert_eq!(made, Some(0));
    Ok(())
}

/// What a check found goes with its file, and nobody writes or changes one
/// but the worker, which only adds.
#[laravel::test(app = app_with_storage)]
async fn a_check_stays_as_it_is_and_goes_with_its_file(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let two = two().await?;
    let (a, maria) = (two.a, two.office.pair.both.id);
    for company in [a, two.b] {
        app.job(night(company)).await.assert_succeeded();
    }
    let refused = async |worker: bool, sql: &'static str| {
        let change = async |tx: &mut db::Transaction<'_>| {
            tx.query(sql).statement().await?;
            Ok(())
        };
        let answer = if worker {
            tenancy::within_for_worker(a, change).await
        } else {
            tenancy::within(a, change).await
        };
        let error = format!("{:#}", answer.expect_err(sql));
        assert!(
            error.contains("permission denied for table fixity_checks"),
            "{sql}: {error}"
        );
    };
    for worker in [true, false] {
        refused(worker, "UPDATE fixity_checks SET outcome = 'sound'").await;
        refused(worker, "DELETE FROM fixity_checks").await;
    }
    refused(
        false,
        "INSERT INTO fixity_checks SELECT company_id, version_id, now(), 'sound' FROM original_files",
    )
    .await;
    // And each company its own.
    let seen: Option<i64> = tenancy::within(a, async |tx| {
        db::query!(tx, "SELECT count(*) FROM fixity_checks")
            .scalar()
            .await
    })
    .await?;
    assert_eq!(seen, Some(1));

    assert!(whole(two.document).await?.contains("Lease"));
    trash_document(a, two.document, maria).await?;
    let held = abilities::of(a, maria).await?;
    let why = Category::CleanUp;
    trash::delete_document(&reentered(), a, maria, held, two.document, why, "Done").await?;
    assert_eq!(found(two.version).await?, Vec::<String>::new());
    assert_eq!(found(two.theirs).await?, ["sound"]);
    Ok(())
}

/// The commands ask for the right work, and the scheduler does its part.
#[laravel::test(app = app_with_storage)]
async fn the_commands_ask_the_worker(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, b) = (office.pair.a.company, office.pair.b.company);
    let queue = queue::fake();
    app.command("fixity:check").await.assert_successful();
    for company in [a, b] {
        queue.assert_pushed_where::<CheckFiles>(|job| {
            job.company_id == company && !job.every && job.since.is_none()
        });
    }
    app.command(&format!("fixity:check {b} --all"))
        .await
        .assert_successful();
    queue.assert_pushed_where::<CheckFiles>(|job| job.company_id == b && job.every);
    queue.assert_not_pushed_where::<CheckFiles>(|job| job.company_id == a && job.every);
    for command in ["fixity:check", "fixity:report"] {
        app.command(&format!("{command} nobody"))
            .await
            .assert_exit_code(1)
            .assert_error_output_contains("No company has the id nobody.");
    }
    app.command("schedule:list")
        .await
        .assert_successful()
        .assert_output_contains("fixity:check")
        .assert_output_contains("fixity:watch");
    assert!(laravel::config().section::<Alerts>().to.is_empty());
    Ok(())
}
