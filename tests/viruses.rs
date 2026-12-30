//! W16.8 (D-257): a virus may become known after its file arrived, so every
//! stored file is shown to the scanner again. One with a virus is given out
//! no more, those it concerns are told, and it comes back by itself when the
//! scanner was wrong; in a look-alike pair of companies.

mod support;

use app::fixity;
use app::jobs::ScanStored;
use app::mail::{Alert, VirusStored};
use app::storage::{Folder, Marks, Storage};
use app::testing::{fixtures, reentered};
use app::trash::{self, Category};
use app::viruses::{self, INFECTED};
use app::{abilities, tenancy, versions};
use laravel::db;
use laravel::mail;
use laravel::queue;
use laravel::str::{self, Ulid};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use support::antivirus::{TOO_DEEP, TOO_MUCH, forget, learn, stand_in_with};
use support::folders::{Office, in_a, office};
use support::storage::{
    app_with_storage, app_without_originals, app_without_scanner, configure_with_storage,
    storage_running,
};
use support::trash::trash_document;

const TEXT: &str = "text/plain";

fn storage() -> Storage {
    laravel::config().section::<Storage>().clone()
}

/// The same, and we are told of trouble.
fn app_that_tells_us() -> Application {
    configure_with_storage()
        .with_envs([("ALERTS_TO", "ops@recordant.test")])
        .create()
}

/// The same, with signatures that were made long ago.
fn app_with_old_signatures() -> Application {
    let socket = stand_in_with("Tue Dec 01 06:26:32 2020");
    configure_with_storage()
        .with_envs([("ANTIVIRUS_SOCKET", socket.as_str())])
        .create()
}

/// The next Version of `document`, of a file that holds `content`.
async fn stored(company: Ulid, document: Ulid, by: i64, content: &[u8]) -> laravel::Result<Ulid> {
    let folder = tenancy::within(company, async |tx| Folder::of(tx, company).await).await?;
    let file = tempfile::NamedTempFile::new()?;
    std::fs::write(file.path(), content)?;
    let (sha256, size) = (
        hex::encode(Sha256::digest(content)),
        i64::try_from(content.len())?,
    );
    let of = (&folder, document);
    let stored = storage()
        .put_original(of, file.path(), sha256, size, TEXT, Marks::clean(None))
        .await?;
    let version = tenancy::within(company, async |tx| {
        versions::add(tx, company, document, &stored, "lease.txt", Some(by), None).await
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
    theirs: Ulid,
}

/// The files of `Two` hold `ours` and `theirs`. The pair's own files are rows
/// alone, so they go.
async fn two(ours: &[u8], theirs: &[u8]) -> laravel::Result<Two> {
    let office = office().await?;
    as_superuser("DELETE FROM original_files".to_owned()).await?;
    let (a, b) = (office.pair.a.company, office.pair.b.company);
    let document = fixtures::document(a, "Lease", office.jose.id).await?;
    fixtures::file(a, document, office.general).await?;
    let version = stored(a, document, office.jose.id, ours).await?;
    fixtures::state(a, version, "official").await?;
    let other = fixtures::document(b, "Lease", office.pair.both.id).await?;
    let theirs = stored(b, other, office.pair.both.id, theirs).await?;
    Ok(Two {
        office,
        a,
        b,
        document,
        version,
        theirs,
    })
}

/// Changes what the app cannot.
async fn as_superuser(sql: String) -> laravel::Result<()> {
    db::transaction(async |tx| {
        let sql = format!("SET LOCAL session_replication_role = replica; {sql}");
        tx.query(db::AssertSqlSafe(sql)).unprepared().await?;
        tx.query("SET LOCAL session_replication_role = origin")
            .statement()
            .await?;
        Ok(())
    })
    .await
}

fn night(company_id: Ulid) -> ScanStored {
    ScanStored {
        company_id,
        every: false,
        since: None,
        skipped: Vec::new(),
    }
}

/// What the scanner last said of a Version's file: none before it was asked,
/// and then the virus.
async fn said(version: Ulid) -> laravel::Result<Option<Option<String>>> {
    db::query!("SELECT virus FROM virus_checks WHERE version_id = {version}")
        .scalar()
        .await
}

/// When it was last asked, in microseconds.
async fn asked(version: Ulid) -> laravel::Result<Option<i64>> {
    db::query!(
        "SELECT (extract(epoch FROM checked_at) * 1000000)::bigint FROM virus_checks WHERE version_id = {version}"
    )
    .scalar()
    .await
}

async fn download(app: &Application, two: &Two, number: i32) -> TestResponse {
    app.get(format!(
        "/documents/{}/versions/{number}/download",
        two.document
    ))
    .acting_as(&two.office.jose)
    .with_session(in_a(&two.office))
    .await
}

fn refused(answer: &TestResponse) {
    answer.assert_status(503);
    let said = INFECTED.replace('\'', "&#039;");
    assert!(answer.text().contains(&said), "{}", answer.text());
}

/// The first criterion: a virus that becomes known later is found the next
/// night. The page and the Activity log say so, nobody gets the file, the
/// admins and we are told once, and all of it ends when the scanner was wrong.
#[laravel::test(app = app_that_tells_us)]
async fn a_virus_that_becomes_known_later_closes_the_file(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let ours = b"the lease with SOMETHING-NEW inside";
    let two = two(ours, b"their lease").await?;
    let (office, version) = (&two.office, two.version);
    let maria = &office.pair.both;
    // Someone who only reads is told too: they may have it already.
    let virus = async |app: &Application| -> [Value; 2] {
        let mut virus = [Value::Null, Value::Null];
        for (n, (user, prop)) in [(&office.vera, "official"), (&office.jose, "all.0")]
            .into_iter()
            .enumerate()
        {
            let page = app
                .get(format!("/documents/{}", two.document))
                .acting_as(user)
                .with_session(in_a(office))
                .await;
            virus[n] = page
                .assert_inertia()
                .prop(&format!("versions.{prop}.file.virus"))
                .cloned()
                .expect("it says");
        }
        virus
    };
    app.travel(1.days());
    for company in [two.a, two.b] {
        app.job(night(company)).await.assert_succeeded();
    }
    assert_eq!(said(version).await?, Some(None));
    assert_eq!(said(two.theirs).await?, Some(None));
    assert_eq!(virus(&app).await, [Value::Null, Value::Null]);
    assert_eq!(
        download(&app, &two, 1).await.text().as_bytes(),
        ours.as_slice()
    );

    learn(b"SOMETHING-NEW", "Doc.Trojan.New-1");
    let mail = mail::fake();
    app.travel(1.days());
    for company in [two.a, two.b] {
        app.job(night(company)).await.assert_succeeded();
    }
    assert_eq!(
        said(version).await?,
        Some(Some("Doc.Trojan.New-1".to_owned()))
    );
    assert_eq!(said(two.theirs).await?, Some(None));
    let name = json!("Doc.Trojan.New-1");
    assert_eq!(virus(&app).await, [name.clone(), name.clone()]);
    let entry = json!({ "number": 1, "virus": "Doc.Trojan.New-1" });
    let entries = async |company, action| logged_by_nobody(company, action).await;
    assert_eq!(
        entries(two.a, "version.virus_stored").await?,
        [(version, entry.clone())]
    );
    assert_eq!(entries(two.b, "version.virus_stored").await?, []);
    refused(&download(&app, &two, 1).await);
    let mut confirmed = in_a(office);
    confirmed["reentry.confirmed_at"] = json!(laravel::now().timestamp().as_second());
    refused(
        &app.post(format!(
            "/documents/{}/versions/1/evidence-pack",
            two.document
        ))
        .acting_as(maria)
        .with_session(confirmed)
        .await,
    );

    // Once, however often we look; and nobody of the other company.
    for _ in 0..2 {
        app.command("fixity:watch").await.assert_successful();
    }
    mail.assert_queued_times::<VirusStored>(1);
    mail.assert_queued_where::<VirusStored>(|email| {
        email.has_to(&maria.email)
            && email.mailable().company == office.pair.a.name
            && email.mailable().files == 1
            && email.html().is_some_and(|html| {
                html.contains("A virus was found in a stored file") && !html.contains("Lease")
            })
    });
    mail.assert_queued_times::<Alert>(1);
    mail.assert_queued_where::<Alert>(|email| {
        email.has_to("ops@recordant.test")
            && email.mailable().subject == "A virus was found in a stored file"
    });
    app.command(&format!("viruses:report {}", two.a))
        .await
        .assert_exit_code(1)
        .assert_output_contains("1 files with a virus, 0 not shown");
    app.command(&format!("viruses:report {}", two.b))
        .await
        .assert_successful()
        .assert_output_contains("0 files with a virus, 0 not shown");

    // Every night again, with one entry; another name for it is no news.
    learn(b"SOMETHING-NEW", "Doc.Trojan.New-2");
    app.travel(1.days());
    app.job(night(two.a)).await.assert_succeeded();
    assert_eq!(
        said(version).await?,
        Some(Some("Doc.Trojan.New-2".to_owned()))
    );
    assert_eq!(entries(two.a, "version.virus_stored").await?.len(), 1);

    forget(b"SOMETHING-NEW");
    app.travel(1.days());
    app.job(night(two.a)).await.assert_succeeded();
    assert_eq!(said(version).await?, Some(None));
    assert_eq!(virus(&app).await, [Value::Null, Value::Null]);
    let gone = json!({ "number": 1, "virus": "Doc.Trojan.New-2" });
    assert_eq!(
        entries(two.a, "version.virus_gone").await?,
        [(version, gone)]
    );
    download(&app, &two, 1).await.assert_ok();
    app.command("fixity:watch").await.assert_successful();
    mail.assert_queued_times::<VirusStored>(1);
    mail.assert_queued_times::<Alert>(2);

    // Found a second time, they are told a second time.
    learn(b"SOMETHING-NEW", "Doc.Trojan.New-1");
    app.travel(9.days());
    app.job(night(two.a)).await.assert_succeeded();
    app.command("fixity:watch").await.assert_successful();
    mail.assert_queued_times::<VirusStored>(2);
    Ok(())
}

/// The entries of a company with this action, which nobody did.
async fn logged_by_nobody(company: Ulid, action: &str) -> laravel::Result<Vec<(Ulid, Value)>> {
    let by: Option<i64> = db::query!(
        "SELECT count(actor_id) FROM activity_log WHERE company_id = {company} AND action = {action}"
    )
    .scalar()
    .await?;
    assert_eq!(by, Some(0), "{action} says who did it");
    db::query!(
        "SELECT l.subject_id, p.payload::text AS payload FROM activity_log l
         JOIN activity_payloads p ON p.company_id = l.company_id AND p.entry_id = l.id
         WHERE l.company_id = {company} AND l.action = {action} ORDER BY l.id"
    )
    .select()
    .await?
    .iter()
    .map(|row| {
        let payload: String = row.try_get("payload")?;
        Ok((row.try_get("subject_id")?, serde_json::from_str(&payload)?))
    })
    .collect()
}

/// The second criterion: a file is shown again most in its first days, and
/// never waits more than 90. A run is never at quite the same time of day.
#[laravel::test(app = app_with_storage)]
async fn a_file_is_shown_again_after_twice_as_long(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let two = two(b"a lease shown again and again", b"their lease").await?;
    let mut nights = Vec::new();
    app.travel(10.hours());
    app.job(night(two.a)).await.assert_succeeded();
    assert_eq!(said(two.version).await?, None, "it has just been checked");
    app.travel(14.hours());
    for day in 1..=330_i64 {
        let before = asked(two.version).await?;
        app.job(night(two.a)).await.assert_succeeded();
        if asked(two.version).await? != before {
            nights.push(day);
        }
        // Seven minutes early or late, by turns.
        app.travel(1.days());
        app.travel(if day % 2 == 0 {
            7.minutes()
        } else {
            -7.minutes()
        });
    }
    assert_eq!(nights, [1, 2, 4, 8, 16, 31, 59, 113, 194, 275]);
    let waits = nights.windows(2).map(|two| two[1] - two[0]).max();
    assert!(waits < Some(viruses::DAYS));

    // Nobody looks any more: we hear of it after 90 days.
    app.travel(30.days());
    assert_eq!(viruses::report(two.a).await?.late, 0);
    app.travel(10.days());
    assert_eq!(viruses::report(two.a).await?.late, 1);
    // As after signatures we were warned of: every one, at once.
    let every = |company_id| ScanStored {
        every: true,
        ..night(company_id)
    };
    app.job(every(two.a)).await.assert_succeeded();
    assert_eq!(viruses::report(two.a).await?.late, 0);
    app.travel(1.minutes());
    let before = asked(two.version).await?;
    app.job(night(two.a)).await.assert_succeeded();
    assert_eq!(asked(two.version).await?, before);
    app.job(every(two.a)).await.assert_succeeded();
    assert_ne!(asked(two.version).await?, before);
    Ok(())
}

/// What the scanner could not look at completely is not called clean, and one
/// it fails over is tried again the next night.
#[laravel::test(app = app_with_storage)]
async fn no_answer_is_never_clean(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let ours = [b"lease TURNS-DEEP ".as_slice(), TOO_DEEP].concat();
    let theirs = [b"lease ".as_slice(), TOO_MUCH].concat();
    let two = two(&ours, &theirs).await?;
    learn(b"TURNS-DEEP", "Doc.Trojan.Deep-1");
    app.travel(1.days());
    app.job(night(two.a)).await.assert_succeeded();
    forget(b"TURNS-DEEP");
    app.travel(1.days());
    let before = asked(two.version).await?;
    app.job(night(two.a)).await.assert_succeeded();
    assert_ne!(asked(two.version).await?, before);
    assert_eq!(
        said(two.version).await?,
        Some(Some("Doc.Trojan.Deep-1".to_owned()))
    );
    refused(&download(&app, &two, 1).await);

    app.job(night(two.b)).await.assert_succeeded();
    assert_eq!(said(two.theirs).await?, None);
    Ok(())
}

/// Nothing is learnt without a scanner, or from one with old signatures.
async fn learns_nothing(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let two = two(b"a lease nobody looks at", b"their lease").await?;
    app.travel(1.days());
    app.job(night(two.a)).await.assert_succeeded();
    assert_eq!(said(two.version).await?, None);
    Ok(())
}

#[laravel::test(app = app_without_scanner)]
async fn without_a_scanner_nothing_is_learnt(app: Application) -> laravel::Result<()> {
    learns_nothing(app).await
}

#[laravel::test(app = app_with_old_signatures)]
async fn old_signatures_tell_nothing(app: Application) -> laravel::Result<()> {
    learns_nothing(app).await
}

/// One nobody could look into, or that is not what was stored, is no matter
/// for the scanner. When storage gives nothing at all, the run fails.
#[laravel::test(app = app_with_storage)]
async fn what_cannot_be_looked_at_is_left_alone(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let two = two(b"a lease that is gone", b"their lease").await?;
    let (a, jose) = (two.a, two.office.jose.id);
    let locked = stored(a, two.document, jose, b"a locked lease").await?;
    let damaged = stored(a, two.document, jose, b"a damaged lease").await?;
    let whole = stored(a, two.document, jose, b"a whole lease").await?;
    as_superuser(format!(
        "UPDATE original_files SET unchecked = 'password' WHERE version_id = '{locked}';
         INSERT INTO fixity_checks (company_id, version_id, checked_at, outcome) VALUES ('{a}', '{damaged}', now(), 'changed')"
    ))
    .await?;
    let key: Option<String> =
        db::query!("SELECT storage_key FROM original_files WHERE version_id = {two.version}")
            .scalar()
            .await?;
    storage().remove(&key.expect("a key")).await?;
    app.travel(1.days());
    app.job(night(a)).await.assert_succeeded();
    for version in [two.version, locked, damaged] {
        assert_eq!(said(version).await?, None);
    }
    assert_eq!(said(whole).await?, Some(None));
    app.travel(100.days());
    // The one that is gone is late; the others are not for the scanner.
    app.job(night(a)).await.assert_succeeded();
    assert_eq!(viruses::report(a).await?.late, 1);
    Ok(())
}

#[laravel::test(app = app_without_originals)]
async fn a_storage_that_gives_nothing_fails_the_run(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let office = office().await?;
    let a = office.pair.a.company;
    let document = fixtures::document(a, "Lease", office.jose.id).await?;
    for _ in 0..5 {
        fixtures::version(a, document, office.jose.id).await?;
    }
    as_superuser(format!(
        "UPDATE original_files SET storage_key = storage_key || version_id WHERE company_id = '{a}'"
    ))
    .await?;
    app.travel(1.days());
    app.job(night(a)).await.assert_failed();
    let made: Option<i64> = db::query!("SELECT count(*) FROM virus_checks")
        .scalar()
        .await?;
    assert_eq!(made, Some(0));
    Ok(())
}

/// A file with a password is shown to the scanner as its copy without one
/// (W14.7), and then neither is given out.
#[laravel::test(app = app_with_storage)]
async fn an_unlocked_copy_is_shown_again_too(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let two = two(b"locked, so nobody can tell", b"their lease").await?;
    let (a, version, jose) = (two.a, two.version, two.office.jose.id);
    let open = b"unlocked WITH-A-WORM";
    let file = tempfile::NamedTempFile::new()?;
    std::fs::write(file.path(), open)?;
    let folder = tenancy::within(a, async |tx| Folder::of(tx, a).await).await?;
    let key = storage()
        .put_derived((&folder, two.document), file.path(), TEXT)
        .await?;
    let (id, sha256) = (str::ulid(), hex::encode(Sha256::digest(open)));
    as_superuser(format!(
        "UPDATE original_files SET unchecked = 'password' WHERE version_id = '{version}';
         INSERT INTO derived_files (company_id, id, version_id, kind, storage_key, sha256, size_bytes, media_type)
         VALUES ('{a}', '{id}', '{version}', 'unlocked', '{key}', '{sha256}', 20, '{TEXT}');
         INSERT INTO unlockings (company_id, version_id, state, asked_by) VALUES ('{a}', '{version}', 'ready', {jose})"
    ))
    .await?;
    let copy = async |app: &Application| {
        app.get(format!(
            "/documents/{}/versions/1/unlocked-copy/download",
            two.document
        ))
        .acting_as(&two.office.jose)
        .with_session(in_a(&two.office))
        .await
    };
    app.travel(1.days());
    app.job(night(a)).await.assert_succeeded();
    assert_eq!(said(version).await?, Some(None));
    copy(&app).await.assert_ok();

    learn(b"WITH-A-WORM", "Doc.Worm.New-1");
    app.travel(1.days());
    app.job(night(a)).await.assert_succeeded();
    refused(&copy(&app).await);
    refused(&download(&app, &two, 1).await);
    let read = async || -> laravel::Result<Option<i64>> {
        tenancy::within_for_worker(a, async |tx| {
            db::query!(tx, "SELECT count(*) FROM readable_files")
                .scalar()
                .await
        })
        .await
    };
    assert_eq!(read().await?, Some(0), "nothing more is made of it");
    forget(b"WITH-A-WORM");
    app.travel(1.days());
    app.job(night(a)).await.assert_succeeded();
    copy(&app).await.assert_ok();
    assert_eq!(read().await?, Some(1));
    Ok(())
}

/// What our staff released although the scanner calls it a virus (W3.3) stays
/// open while it calls it by that name, and closes with another. One stored
/// file counts for each Version that has it (W3.8).
#[laravel::test(app = app_with_storage)]
async fn a_released_file_stays_open_for_that_name_alone(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let two = two(b"a lease with A-FALSE-ALARM", b"their lease").await?;
    let (a, jose) = (two.a, two.office.jose.id);
    let second = stored(a, two.document, jose, b"another").await?;
    as_superuser(format!(
        "UPDATE original_files o SET storage_key = f.storage_key, sha256 = f.sha256
         FROM original_files f WHERE o.version_id = '{second}' AND f.version_id = '{}'",
        two.version
    ))
    .await?;
    learn(b"A-FALSE-ALARM", "Doc.Heuristic.1");
    app.travel(1.days());
    app.job(night(a)).await.assert_succeeded();
    for version in [two.version, second] {
        assert!(said(version).await?.flatten().is_some());
    }
    assert_eq!(logged_by_nobody(a, "version.virus_stored").await?.len(), 2);
    refused(&download(&app, &two, 2).await);

    let upload = fixtures::upload(a, jose, "lease.txt", "clean", Some(two.document)).await?;
    db::query!(
        "UPDATE uploads SET virus = 'Doc.Heuristic.1', released_at = now(),
                sha256 = (SELECT sha256 FROM original_files WHERE version_id = {second})
         WHERE id = {upload}"
    )
    .update()
    .await?;
    app.travel(1.days());
    app.job(night(a)).await.assert_succeeded();
    for version in [two.version, second] {
        assert_eq!(said(version).await?, Some(None));
    }
    learn(b"A-FALSE-ALARM", "Doc.Trojan.Real-1");
    app.travel(4.days());
    app.job(night(a)).await.assert_succeeded();
    for version in [two.version, second] {
        assert!(said(version).await?.flatten().is_some());
    }
    forget(b"A-FALSE-ALARM");
    Ok(())
}

/// A turn stops after a minute, and the rest of the run comes behind what
/// people sent meanwhile. A run stops after twenty hours.
#[laravel::test(app = app_with_storage)]
async fn a_turn_makes_room_after_a_minute(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let two = two(b"a lease among many", b"their lease").await?;
    let (a, jose) = (two.a, two.office.jose.id);
    for n in 0..20_u8 {
        stored(a, two.document, jose, &[n; 12]).await?;
    }
    let checks = async || -> laravel::Result<i64> {
        let checks: Option<i64> = db::query!("SELECT count(*) FROM virus_checks")
            .scalar()
            .await?;
        Ok(checks.unwrap_or_default())
    };
    app.travel(1.days());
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
    let after = checks().await?;
    assert!(after < 21, "it went on");
    queue.assert_pushed_times::<ScanStored>(1);
    queue.assert_pushed_where::<ScanStored>(|rest| {
        rest.company_id == a
            && rest
                .since
                .is_some_and(|since| (began..began + 60_000_000).contains(&since))
    });

    let old = ScanStored {
        since: Some(fixity::now() - 21 * 60 * 60 * 1_000_000),
        every: true,
        ..night(a)
    };
    app.job(old).await.assert_succeeded();
    assert!(checks().await? <= after + 1, "a run ends");
    Ok(())
}

/// What the scanner said is written by the worker alone, is each company's
/// own, and goes with the file.
#[laravel::test(app = app_with_storage)]
async fn nobody_waves_a_file_through(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let two = two(b"a lease NOT-WAVED through", b"their lease").await?;
    let (a, maria) = (two.a, two.office.pair.both.id);
    learn(b"NOT-WAVED", "Doc.Trojan.Kept-1");
    app.travel(1.days());
    for company in [a, two.b] {
        app.job(night(company)).await.assert_succeeded();
    }
    forget(b"NOT-WAVED");
    for sql in [
        "UPDATE virus_checks SET virus = NULL, found_at = NULL",
        "UPDATE virus_checks SET checked_at = now()",
        "DELETE FROM virus_checks",
        "INSERT INTO virus_checks (company_id, version_id, checked_at) SELECT company_id, version_id, now() FROM original_files",
    ] {
        let answer = tenancy::within(a, async |tx| {
            tx.query(sql).statement().await?;
            Ok(())
        })
        .await;
        let error = format!("{:#}", answer.expect_err(sql));
        assert!(
            error.contains("permission denied for table virus_checks"),
            "{sql}: {error}"
        );
    }
    let seen: Option<i64> = tenancy::within(a, async |tx| {
        db::query!(tx, "SELECT count(*) FROM virus_checks")
            .scalar()
            .await
    })
    .await?;
    assert_eq!(seen, Some(1), "each company its own");

    trash_document(a, two.document, maria).await?;
    let held = abilities::of(a, maria).await?;
    let why = Category::CleanUp;
    trash::delete_document(&reentered(), a, maria, held, two.document, why, "Done").await?;
    assert_eq!(said(two.version).await?, None);
    assert_eq!(said(two.theirs).await?, Some(None));
    Ok(())
}

/// The commands ask for the right work, and the scheduler does its part.
#[laravel::test(app = app_with_storage)]
async fn the_commands_ask_the_worker(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, b) = (office.pair.a.company, office.pair.b.company);
    let queue = queue::fake();
    app.command("viruses:check").await.assert_successful();
    for company in [a, b] {
        queue.assert_pushed_where::<ScanStored>(|job| {
            job.company_id == company && !job.every && job.since.is_none()
        });
    }
    app.command(&format!("viruses:check {b} --all"))
        .await
        .assert_successful();
    queue.assert_pushed_where::<ScanStored>(|job| job.company_id == b && job.every);
    queue.assert_not_pushed_where::<ScanStored>(|job| job.company_id == a && job.every);
    for command in ["viruses:check", "viruses:report"] {
        app.command(&format!("{command} nobody"))
            .await
            .assert_exit_code(1)
            .assert_error_output_contains("No company has the id nobody.");
    }
    app.command("schedule:list")
        .await
        .assert_successful()
        .assert_output_contains("viruses:check");
    Ok(())
}
