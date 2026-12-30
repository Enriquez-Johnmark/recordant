//! W7.5 (D-085, D-255): a restored copy of the database is looked at every
//! month, and we are told when it is not whole and when nobody looked.
//!
//! In these tests the test's own database is looked at as if it were the copy,
//! since nobody else sees what a test wrote. `scripts/large-database.sh` runs
//! the command on a real copy, saved and restored.

mod support;

use std::collections::BTreeSet;

use app::activity::{self, Event};
use app::alerts::{self, Recipients};
use app::chain;
use app::digests;
use app::mail::Alert;
use app::restore_checks::{self, Age, Company, Of};
use app::storage::Storage;
use app::tenancy;
use app::testing::look_alike::{self, Pair};
use laravel::config::database::Source;
use laravel::db;
use laravel::mail::{self, MailFake};
use laravel::str;
use laravel::testing::prelude::*;
use laravel::time::{Timestamp, ToSpan};
use support::storage::{ENDPOINT, storage_running};

fn web() -> Application {
    app::testing::configure()
        .with_envs([
            ("STORAGE_ENDPOINT", ENDPOINT),
            ("DIGESTS_BUCKET", "recordant-digests"),
            ("DIGESTS_ACCESS_KEY_ID", "dev-web-digests"),
            ("DIGESTS_SECRET_ACCESS_KEY", "dev-web-digests"),
            ("ALERTS_TO", "ops@recordant.test"),
        ])
        .create()
}

fn storage() -> Storage {
    laravel::config().section::<Storage>().clone()
}

/// An address that is not the database's own.
fn copy() -> &'static str {
    let database = &laravel::config().database;
    match &database.connections[&database.default].source {
        Source::Url(url) if url.contains("@127.0.0.1") => "localhost",
        _ => "127.0.0.1",
    }
}

/// The web server wrote down how it is `seconds` ago.
async fn server_said(seconds: i64) -> laravel::Result<()> {
    let at = laravel::now().timestamp().as_second() - seconds;
    db::query!(
        "INSERT INTO server_reports (server, disk_used, clock_off, reported_at)
         VALUES ('web', 10, 0, to_timestamp({at}))
         ON CONFLICT (server) DO UPDATE SET reported_at = excluded.reported_at"
    )
    .insert()
    .await?;
    Ok(())
}

/// Write an entry in each company's log.
async fn write(pair: &Pair) -> laravel::Result<()> {
    let filter = pair.a.filters[0];
    for company in [pair.a.company, pair.b.company] {
        tenancy::within(company, async |tx| {
            activity::record(tx, company, None, &Event::FilterSaved { filter }).await
        })
        .await?;
    }
    Ok(())
}

/// Two companies with a log, whose digest was kept on the day before.
async fn of_yesterday(app: &Application) -> laravel::Result<Pair> {
    let pair = look_alike::create().await?;
    db::query!("UPDATE companies SET created_at = now() - interval '9 days'")
        .update()
        .await?;
    write(&pair).await?;
    write(&pair).await?;
    let now = laravel::now().timestamp();
    app.travel_to(now - 24.hours());
    app.command("activity:verify --keep")
        .await
        .assert_successful();
    app.travel_to(now);
    server_said(0).await?;
    Ok(pair)
}

/// Run `sql` as someone with full access to the database, with its triggers
/// and references switched off.
async fn change(sql: &str) -> laravel::Result<()> {
    let sql = format!(
        "SET LOCAL session_replication_role = replica; {sql}; SET LOCAL session_replication_role = origin"
    );
    db::transaction(async |tx| tx.query(db::AssertSqlSafe(sql)).unprepared().await).await?;
    Ok(())
}

async fn wrong() -> laravel::Result<Vec<String>> {
    let companies = restore_checks::companies().await?;
    Ok(restore_checks::look(&storage(), &companies, Age::Newest)
        .await?
        .wrong)
}

/// The moment of the copy.
async fn found_from(companies: &[Company]) -> laravel::Result<i64> {
    let found = restore_checks::look(&storage(), companies, Age::Newest).await?;
    Ok(found.from.expect("its moment").as_second())
}

async fn noted() -> laravel::Result<Vec<(String, Option<String>, bool)>> {
    db::query!("SELECT of_what, job, whole FROM restore_checks ORDER BY checked_at, id")
        .select_as::<(String, Option<String>, bool)>()
        .await
}

/// The subjects of what we were told about backups.
fn told(mail: &MailFake) -> Vec<String> {
    mail.queued::<Alert>()
        .iter()
        .map(|email| email.mailable().subject.clone())
        .filter(|subject| subject.to_lowercase().contains("backup"))
        .collect()
}

#[laravel::test(app = web)]
async fn a_whole_copy_passes_and_nothing_in_it_changes(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    of_yesterday(&app).await?;
    let moment = laravel::now().timestamp();
    let entries: Option<i64> = db::query!("SELECT count(*) FROM activity_log")
        .scalar()
        .await?;

    let companies = restore_checks::companies().await?;
    let found = restore_checks::look(&storage(), &companies, Age::Newest).await?;
    assert_eq!(found.wrong, [""; 0]);
    assert_eq!((found.companies, found.entries), (2, 4));
    assert_eq!(
        found.from.map(Timestamp::as_second),
        Some(moment.as_second())
    );
    let after: Option<i64> = db::query!("SELECT count(*) FROM activity_log")
        .scalar()
        .await?;
    assert_eq!(after, entries);

    // The real one is no copy, and neither is nothing.
    let database = &laravel::config().database;
    let Source::Url(real) = &database.connections[&database.default].source else {
        panic!("no address");
    };
    let host = real
        .rsplit('@')
        .next()
        .and_then(|at| at.split(['/', ':']).next());
    for copy in [host.expect("a host"), "/x"] {
        app.command(&format!("restore:check {copy}"))
            .await
            .assert_failed()
            .assert_error_output_contains("Give the address of the restored copy");
    }
    assert_eq!(noted().await?, []);
    Ok(())
}

/// A copy that cannot be reached counts as one that did not come back.
#[laravel::test(app = web)]
async fn a_copy_nobody_can_reach_is_told(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let mail = mail::fake();
    look_alike::create().await?;
    app.command(&format!("restore:check {}:1 --job=AWS-1", copy()))
        .await
        .assert_failed()
        .assert_error_output_contains("The check did not finish")
        .assert_error_output_contains("The copy is NOT whole.");
    assert_eq!(
        noted().await?,
        [("database".to_owned(), Some("AWS-1".to_owned()), false)]
    );
    assert_eq!(told(&mail), ["A backup did not come back whole"]);
    Ok(())
}

#[laravel::test(app = web)]
async fn what_is_missing_in_a_copy_is_said(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let pair = of_yesterday(&app).await?;
    let (a, b) = (pair.a.company, pair.b.company);
    assert_eq!(wrong().await?, [""; 0]);

    // A backup that is made each day is never much older.
    server_said(36 * 3600).await?;
    assert_eq!(wrong().await?, [""; 0]);
    server_said(36 * 3600 + 5).await?;
    assert_eq!(wrong().await?.len(), 1);
    assert!(wrong().await?[0].contains("older than 36 hours"));
    // Unless someone chose it, as in a drill.
    let companies = restore_checks::companies().await?;
    let chosen = restore_checks::look(&storage(), &companies, Age::Any).await?;
    assert_eq!(chosen.wrong, [""; 0]);
    server_said(0).await?;

    // A company that was there then, and one that came later.
    let now = laravel::now().timestamp().as_second();
    let mut companies = restore_checks::companies().await?;
    let from = found_from(&companies).await?;
    for (name, since) in [
        ("Gone Corp.", now - 60),
        ("New Corp.", now + 60),
        // Made in the same second: nobody can say on which side of it.
        ("Same Corp.", from),
    ] {
        let (id, name) = (str::ulid(), name.to_owned());
        companies.push(Company { id, name, since });
    }
    let found = restore_checks::look(&storage(), &companies, Age::Newest).await?;
    assert_eq!(found.wrong.len(), 1);
    assert!(
        found.wrong[0].starts_with("Gone Corp. ("),
        "{:?}",
        found.wrong
    );
    assert_eq!(found.companies, 2);

    // The last entry of A is not there: its digest of the day before says so.
    let last = format!(
        "(SELECT entry_id FROM activity_chain WHERE company_id = '{a}' ORDER BY position DESC LIMIT 1)"
    );
    change(&format!(
        "CREATE TEMPORARY TABLE lost ON COMMIT DROP AS SELECT {last} AS id;
         DELETE FROM activity_payloads WHERE entry_id IN (SELECT id FROM lost);
         DELETE FROM activity_log WHERE id IN (SELECT id FROM lost);
         DELETE FROM activity_chain WHERE entry_id IN (SELECT id FROM lost)"
    ))
    .await?;
    let found = wrong().await?;
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains(&a.to_string()) && found[0].contains("before the day of the backup"));

    // One of B was changed.
    change(&format!(
        "UPDATE activity_log SET action = 'filter.deleted' WHERE company_id = '{b}'"
    ))
    .await?;
    let found = wrong().await?;
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(found.iter().any(|one| one.contains(&b.to_string())));

    // A copy in which one company could see another's.
    change("ALTER TABLE contacts NO FORCE ROW LEVEL SECURITY").await?;
    change("ALTER TABLE projects DISABLE ROW LEVEL SECURITY").await?;
    assert!(
        wrong()
            .await?
            .contains(&"It does not keep companies apart in: contacts, projects.".to_owned())
    );

    // A copy whose app login may more than it should, and whose log would keep
    // what people type.
    change("ALTER ROLE recordant_app CREATEDB").await?;
    change("SET LOCAL log_parameter_max_length_on_error = 100").await?;
    let found = wrong().await?;
    assert!(found.contains(&"The app's login can create databases.".to_owned()));
    assert!(
        found
            .iter()
            .any(|one| one.starts_with("It writes the values of failed statements in its log")),
        "{found:?}"
    );

    // Nothing in it at all.
    db::query!("DELETE FROM server_reports").delete().await?;
    let found = wrong().await?;
    assert_eq!(found.len(), 1);
    assert!(found[0].starts_with("It is empty"));
    Ok(())
}

/// An entry of the day of the backup itself is in no digest yet. Changed, it
/// is found by its own link in the chain.
#[laravel::test(app = web)]
async fn an_entry_changed_since_the_last_digest_is_found(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let pair = of_yesterday(&app).await?;
    write(&pair).await?;
    assert_eq!(wrong().await?, [""; 0]);
    let a = pair.a.company;
    change(&format!(
        "UPDATE activity_log SET action = 'filter.deleted' WHERE id =
         (SELECT entry_id FROM activity_chain WHERE company_id = '{a}' ORDER BY position DESC LIMIT 1)"
    ))
    .await?;
    let found = wrong().await?;
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains(&a.to_string()) && !found[0].contains("before the day"));
    Ok(())
}

/// What was kept outside on the day of the backup may be of after it: that a
/// copy ends before it is as it should be. The digest of a day before is not.
#[laravel::test(app = web)]
async fn what_happened_after_the_backup_is_not_missed(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let pair = of_yesterday(&app).await?;
    let a = pair.a.company;
    // The restore: what is written now is in no copy.
    let undone = db::transaction(async |_tx| {
        write(&pair).await?;
        for company in [a, pair.b.company] {
            let checked = chain::check(company, &BTreeSet::new()).await?;
            let now = checked.now().expect("a whole chain");
            let before = digests::of(&storage(), company).await?;
            digests::keep(&storage(), None, company, (&before, &now)).await?;
        }
        Err::<(), _>(laravel::Error::msg("the backup"))
    })
    .await;
    assert!(undone.is_err());
    let kept = digests::of(&storage(), a).await?;
    assert_eq!(kept.kept.last().map(|kept| kept.entries), Some(3));
    assert_eq!(wrong().await?, [""; 0]);
    // A day later the same copy would lack what it should have.
    let now = laravel::now().timestamp();
    app.travel_to(now + 24.hours());
    server_said(0).await?;
    let found = wrong().await?;
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(found[0].contains("before the day of the backup"));
    Ok(())
}

/// A failed check is told once and is over with the next that succeeds; that
/// none succeeded for 40 days is told too, of the database and the files
/// each.
#[laravel::test(app = web)]
async fn we_are_told_when_backups_do_not_come_back(app: Application) -> laravel::Result<()> {
    let us: Recipients = "ops@recordant.test".parse().expect("an address");
    let mail = mail::fake();
    // Without a company there is nothing to restore.
    app.travel_to("2027-01-01T00:00:00Z".parse::<Timestamp>()?);
    alerts::look_at_restores(&us).await?;
    look_alike::create().await?;
    db::query!("UPDATE companies SET created_at = '2027-01-01T00:00:00Z'")
        .update()
        .await?;
    app.travel_to("2027-02-10T00:00:00Z".parse::<Timestamp>()?);
    app.command("server:watch").await.assert_successful();
    assert_eq!(told(&mail), [""; 0]);
    app.travel_to("2027-02-10T00:00:01Z".parse::<Timestamp>()?);
    app.command("server:watch").await.assert_successful();
    let late = "Backups were not tried for 40 days";
    assert_eq!(told(&mail), [late]);

    // The database alone is not enough.
    let note = async |words: &str| {
        app.command(&format!("restore:note {words}"))
            .await
            .assert_successful();
    };
    note("database whole --job=one").await;
    assert_eq!(told(&mail), [late]);
    note("files failed --job=two").await;
    let failed = "A backup did not come back whole";
    assert_eq!(told(&mail), [late, failed]);
    // The other web server saw the same restore.
    note("files whole --job=two").await;
    note("database whole --job=one").await;
    assert_eq!(told(&mail).len(), 2);
    assert_eq!(noted().await?.len(), 2);
    note("files whole --job=three").await;
    let told = told(&mail);
    assert_eq!(told.len(), 4);
    assert!(told.contains(&"A backup came back whole again".to_owned()));
    assert!(told.contains(&"Backups were tried again".to_owned()));
    let lasting = alerts::lasting().await?;
    assert!(!lasting.iter().any(|(subject, _)| subject.contains("ackup")));

    for words in ["files", "files perhaps", "mail whole"] {
        app.command(&format!("restore:note {words}"))
            .await
            .assert_failed();
    }
    assert_eq!(noted().await?.len(), 3);
    assert_eq!(Of::ALL.map(Of::name), ["database", "files"]);
    Ok(())
}

/// The files to look for are of every company, old enough to be in every
/// copy, and none that is known to be damaged.
#[laravel::test(app = web)]
async fn files_that_must_be_in_every_copy_are_chosen(app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    change("UPDATE original_files SET created_at = now() - interval '2 days 23 hours'").await?;
    assert_eq!(restore_checks::sample(5).await?, []);
    change("UPDATE original_files SET created_at = now() - interval '3 days 1 minute'").await?;
    let all = restore_checks::sample(1000).await?;
    let count: Option<i64> = db::query!("SELECT count(*) FROM original_files")
        .scalar()
        .await?;
    assert_eq!(i64::try_from(all.len())?, count.unwrap_or(0));
    let one_each = restore_checks::sample(1).await?;
    assert_eq!(one_each.len(), 2);
    let said = app.command("restore:sample").await;
    said.assert_successful();
    let lines: Vec<&str> = said.output().lines().collect();
    assert!(!lines.is_empty() && lines.len() <= 10);
    for line in lines {
        let (sha256, key) = line.split_once("  ").expect("two words");
        assert!(
            all.iter()
                .any(|one| (one.sha256.as_str(), one.storage_key.as_str()) == (sha256, key)),
            "{line}"
        );
    }

    let a = pair.a.company;
    db::query!(
        "INSERT INTO fixity_checks (company_id, version_id, outcome, checked_at)
         SELECT company_id, version_id, 'missing', now() FROM original_files WHERE company_id = {a}"
    )
    .insert()
    .await?;
    assert_eq!(restore_checks::sample(1).await?.len(), 1);
    Ok(())
}
