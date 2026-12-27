//! W5.2 (D-061, D-197): every night each company's Activity log is checked
//! and its fingerprint kept in storage that lets nobody change or remove it,
//! so that rewriting the whole log shows too.
//!
//! The storage is `scripts/storage-server.py`, whose bucket for digests has
//! the lock it will have at AWS (`scripts/storage_layout.py`).

mod support;

use std::collections::BTreeSet;

use app::activity::{self, Event};
use app::chain::{self, Break, Broken, Kept};
use app::digests;
use app::mail::Alert;
use app::storage::Storage;
use app::tenancy;
use app::testing::look_alike::{self, Pair};
use aws_sdk_s3::Client;
use aws_sdk_s3::types::ChecksumAlgorithm;
use laravel::db;
use laravel::mail;
use laravel::str::Ulid;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde_json::Value;
use support::security::rows;
use support::storage::{ENDPOINT, storage_running};

const NIGHTLY: &str = "activity:verify --keep";

fn with(bucket: &'static str, key: &'static str) -> Application {
    app::testing::configure()
        .with_envs([
            ("STORAGE_ENDPOINT", ENDPOINT),
            ("DIGESTS_BUCKET", bucket),
            ("DIGESTS_ACCESS_KEY_ID", key),
            ("DIGESTS_SECRET_ACCESS_KEY", key),
            ("ALERTS_TO", "ops@recordant.test"),
        ])
        .create()
}

/// The web server, whose scheduler does this.
fn web() -> Application {
    with("recordant-digests", "dev-web-digests")
}

/// A bucket with a lock of 120 days and not of 10 years.
fn short_lock() -> Application {
    with("recordant-ledger", "dev-tests-digests")
}

fn without_keys() -> Application {
    with("recordant-digests", "")
}

fn storage() -> Storage {
    laravel::config().section::<Storage>().clone()
}

/// Someone who may do anything there that AWS lets anyone do.
fn anyone() -> laravel::Result<Client> {
    let mut storage = storage();
    storage.digests_key = Some("dev-tests-digests".to_owned());
    storage.digests_secret = Some("dev-tests-digests".to_owned());
    storage.digests()
}

/// Write `times` entries in `company`'s log.
async fn write(pair: &Pair, company: Ulid, times: usize) -> laravel::Result<()> {
    let filter = pair.a.filters[0];
    for _ in 0..times {
        tenancy::within(company, async |tx| {
            activity::record(tx, company, None, &Event::FilterSaved { filter }).await
        })
        .await?;
    }
    Ok(())
}

/// Run `sql` as someone with full access to the database, with its triggers
/// and references switched off.
async fn tamper(sql: String) -> laravel::Result<()> {
    db::transaction(async |tx| {
        tx.query(db::AssertSqlSafe(format!(
            "SET LOCAL session_replication_role = replica; {sql}; SET LOCAL session_replication_role = origin"
        )))
        .unprepared()
        .await
    })
    .await?;
    Ok(())
}

/// The names of what storage keeps for `company`.
async fn names(company: Ulid) -> laravel::Result<Vec<String>> {
    let found = storage().every_digest(&format!("{company}/")).await?;
    Ok(found.into_iter().collect())
}

async fn last_hash(company: Ulid) -> laravel::Result<String> {
    let hash: Option<String> = db::query!(
        "SELECT hash FROM activity_chain WHERE company_id = {company} ORDER BY position DESC LIMIT 1"
    )
    .scalar()
    .await?;
    Ok(hash.unwrap_or_default())
}

/// What a check without digests finds, and one with them.
async fn both(company: Ulid) -> laravel::Result<(Option<Broken>, Option<Broken>)> {
    let kept = digests::of(&storage(), company).await?.kept;
    Ok((
        chain::check(company, &BTreeSet::new()).await?.broken,
        chain::check(company, &kept).await?.broken,
    ))
}

const fn at(position: i64, entry: Option<Ulid>, why: Break) -> Broken {
    Broken {
        entry,
        position: Some(position),
        why,
    }
}

/// Every night each company with entries gets one, which says how many there
/// are, the last one's fingerprint and nothing else.
#[laravel::test(app = web)]
async fn every_night_a_digest_is_kept(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let pair = look_alike::create().await?;
    let (a, b) = (pair.a.company, pair.b.company);
    write(&pair, a, 2).await?;
    let night: Timestamp = "2026-12-27T18:40:00Z".parse()?;
    app.travel_to(night);
    // Without `--keep` it only checks.
    app.command("activity:verify").await.assert_successful();
    assert_eq!(names(a).await?, Vec::<String>::new());

    app.command(NIGHTLY)
        .await
        .assert_successful()
        .assert_error_output_missing("no keys");
    let first = last_hash(a).await?;
    // The day it is in Manila, where the next one has begun.
    let name = format!("{a}/2026-12-28/2-{first}.json");
    assert_eq!(names(a).await?, std::slice::from_ref(&name));
    assert_eq!(names(b).await?, Vec::<String>::new(), "B has no entry");
    let body = anyone()?
        .get_object()
        .bucket("recordant-digests")
        .key(&name)
        .send()
        .await?
        .body
        .collect()
        .await?
        .into_bytes();
    let says: Value = serde_json::from_slice(&body)?;
    assert_eq!(
        says,
        serde_json::json!({
            "format": "recordant-digest-1",
            "company": a,
            "entries": 2,
            "fingerprint_of_the_last": first,
            "made_at": "2026-12-27T18:40:00Z",
        })
    );

    write(&pair, a, 1).await?;
    write(&pair, b, 1).await?;
    app.travel(1.days());
    // Twice in a night does no harm.
    for _ in 0..2 {
        app.command(NIGHTLY).await.assert_successful();
    }
    let second = format!("{a}/2026-12-29/3-{}.json", last_hash(a).await?);
    assert_eq!(names(a).await?, [name, second]);
    assert_eq!(names(b).await?.len(), 1);
    Ok(())
}

/// The second criterion: someone with full access to the database who
/// rewrites a whole log, or cuts off its end, is found the next night. Its
/// digest is not kept, the other company's is, and we are told once.
#[laravel::test(app = web)]
async fn a_rewritten_log_shows_against_its_digest(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let pair = look_alike::create().await?;
    let (a, b) = (pair.a.company, pair.b.company);
    write(&pair, a, 3).await?;
    write(&pair, b, 3).await?;
    app.command(NIGHTLY).await.assert_successful();
    write(&pair, a, 2).await?;
    let entries: Vec<Ulid> =
        db::query!("SELECT entry_id FROM activity_chain WHERE company_id = {a} ORDER BY position")
            .select()
            .await?
            .iter()
            .map(|row| row.try_get("entry_id"))
            .collect::<laravel::Result<_>>()?;
    assert_eq!(both(a).await?, (None, None));

    tamper("CREATE TEMP TABLE as_it_was AS SELECT * FROM activity_chain".to_owned()).await?;
    // Another action in the first entry, and every link made anew after it.
    tamper(format!(
        "UPDATE activity_log SET action = 'filter.deleted' WHERE id = '{0}';
         DELETE FROM activity_chain WHERE company_id = '{a}';
         SELECT chain_entry(company_id, id, false) FROM (
             SELECT company_id, id FROM activity_log WHERE company_id = '{a}' ORDER BY id) l",
        entries[0]
    ))
    .await?;
    let rewritten = at(3, Some(entries[2]), Break::NotAsKept);
    assert_eq!(both(a).await?, (None, Some(rewritten)), "alone it holds");

    let mail = mail::fake();
    app.travel(1.days());
    let kept = names(a).await?;
    for _ in 0..2 {
        app.command(NIGHTLY)
            .await
            .assert_exit_code(1)
            .assert_error_output_contains(&format!("({a}): BROKEN at entry 3 ({})", entries[2]))
            .assert_error_output_contains("1 of 2 chains broken.");
    }
    assert_eq!(names(a).await?, kept, "no digest of a broken log");
    assert_eq!(names(b).await?.len(), 2);
    let reasons: Vec<_> = rows()
        .await?
        .into_iter()
        .filter(|row| row.event == "activity_chain.broken")
        .map(|row| (row.company, row.reason))
        .collect();
    let row = (Some(a), Some("chain:not_as_kept".to_owned()));
    assert_eq!(reasons, [row.clone(), row]);
    mail.assert_queued_times::<Alert>(1);
    mail.assert_queued_where::<Alert>(|email| {
        email.has_to("ops@recordant.test")
            && email.mailable().subject == "An Activity log is not as it was written"
    });

    // Its end cut off, back to before the digest.
    let as_it_was = format!(
        "UPDATE activity_log SET action = 'filter.saved' WHERE id = '{}';
         DELETE FROM activity_chain WHERE company_id = '{a}';
         INSERT INTO activity_chain SELECT * FROM as_it_was WHERE company_id = '{a}'",
        entries[0]
    );
    let cut = |after: i64| {
        format!(
            "{as_it_was}; CREATE TEMP TABLE cut_{after} AS SELECT l.* FROM activity_log l JOIN activity_chain c
                 ON c.company_id = l.company_id AND c.entry_id = l.id WHERE c.company_id = '{a}' AND c.position > {after};
             DELETE FROM activity_log WHERE id IN (SELECT id FROM cut_{after});
             DELETE FROM activity_chain WHERE company_id = '{a}' AND position > {after}"
        )
    };
    tamper(cut(3)).await?;
    // What came after the last digest is not seen: that is why it is daily.
    assert_eq!(both(a).await?, (None, None));
    tamper(cut(2)).await?;
    assert_eq!(
        both(a).await?,
        (None, Some(at(3, None, Break::CutOff))),
        "the third was in the digest"
    );

    tamper(format!(
        "INSERT INTO activity_log SELECT * FROM cut_3 UNION ALL SELECT * FROM cut_2 WHERE id NOT IN (SELECT id FROM cut_3);
         {as_it_was}"
    ))
    .await?;
    for _ in 0..2 {
        app.command(NIGHTLY).await.assert_successful();
    }
    mail.assert_queued_times::<Alert>(2);
    mail.assert_queued_where::<Alert>(|email| {
        email.mailable().subject == "Every Activity log is as it was written again"
    });
    Ok(())
}

/// A digest that was not ours, put beside the true one, hides nothing: the
/// log has to be like every one. And an entry that was plainly changed is
/// said to be that.
#[laravel::test(app = web)]
async fn the_log_is_like_every_digest(_app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let pair = look_alike::create().await?;
    let a = pair.a.company;
    write(&pair, a, 2).await?;
    let last = Kept {
        entries: 2,
        hash: last_hash(a).await?,
    };
    digests::keep(&storage(), a, &last).await?;
    assert_eq!(both(a).await?, (None, None));
    let other = Kept {
        entries: 2,
        hash: "0".repeat(64),
    };
    digests::keep(&storage(), a, &other).await?;
    let why = both(a).await?.1.map(|broken| broken.why);
    assert_eq!(why, Some(Break::NotAsKept));
    tamper(format!(
        "UPDATE activity_log SET action = 'filter.deleted'
         WHERE id = (SELECT entry_id FROM activity_chain WHERE company_id = '{a}' AND position = 2)"
    ))
    .await?;
    let why = both(a).await?.1.map(|broken| broken.why);
    assert_eq!(why, Some(Break::Changed));
    Ok(())
}

/// The first criterion, on the stand-in for S3: not even someone who may do
/// everything there removes a digest or puts another in its place.
#[laravel::test(app = web)]
async fn nobody_removes_or_changes_a_digest(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let pair = look_alike::create().await?;
    let a = pair.a.company;
    write(&pair, a, 1).await?;
    app.command(NIGHTLY).await.assert_successful();
    let kept = names(a).await?;
    let (anyone, bucket) = (anyone()?, "recordant-digests");
    let versions = async || -> laravel::Result<Vec<String>> {
        let page = anyone
            .list_object_versions()
            .bucket(bucket)
            .prefix(&kept[0])
            .send()
            .await?;
        let ids = page.versions().iter().filter_map(|v| v.version_id());
        Ok(ids.map(ToOwned::to_owned).collect())
    };
    let first = versions().await?;
    assert_eq!(first.len(), 1);
    for bypass in [false, true] {
        let refused = anyone
            .delete_object()
            .bucket(bucket)
            .key(&kept[0])
            .version_id(&first[0])
            .bypass_governance_retention(bypass)
            .send()
            .await;
        assert!(refused.is_err(), "it was removed");
    }

    // A delete without a version hides it from a plain list, and an
    // overwrite adds another. Neither takes it away, nor hides it from us.
    let put = anyone
        .put_object()
        .checksum_algorithm(ChecksumAlgorithm::Crc32)
        .bucket(bucket)
        .key(&kept[0]);
    put.body(b"{}".to_vec().into()).send().await?;
    let delete = anyone.delete_object().bucket(bucket).key(&kept[0]);
    delete.send().await?;
    assert!(versions().await?.contains(&first[0]));
    assert_eq!(names(a).await?, kept);
    let expected = Kept {
        entries: 1,
        hash: last_hash(a).await?,
    };
    assert_eq!(
        digests::of(&storage(), a).await?.kept,
        BTreeSet::from([expected])
    );
    Ok(())
}

/// What stops one company's check stops no other's: a name that is not ours
/// among its digests, which somebody must have put there.
#[laravel::test(app = web)]
async fn a_check_that_cannot_finish_is_told(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let pair = look_alike::create().await?;
    let (a, b) = (pair.a.company, pair.b.company);
    write(&pair, a, 1).await?;
    write(&pair, b, 1).await?;
    let odd = format!("{a}/2026-12-27/notes.txt");
    let put = anyone()?
        .put_object()
        .checksum_algorithm(ChecksumAlgorithm::Crc32)
        .bucket("recordant-digests")
        .key(&odd);
    put.body(b"x".to_vec().into()).send().await?;

    let mail = mail::fake();
    for _ in 0..2 {
        app.command(NIGHTLY)
            .await
            .assert_exit_code(1)
            .assert_error_output_contains(&format!("({a}): NOT FINISHED: {odd} is among"))
            .assert_error_output_contains("1 of 2 checks not finished.");
    }
    assert_eq!(names(a).await?, [odd]);
    assert_eq!(names(b).await?.len(), 1);
    mail.assert_queued_times::<Alert>(1);
    mail.assert_queued_where::<Alert>(|email| {
        email.mailable().subject == "An Activity log could not be checked"
    });
    // Someone looks at one company: that says nothing of the others.
    app.command(&format!("{NIGHTLY} {b}"))
        .await
        .assert_successful();
    mail.assert_queued_times::<Alert>(1);
    Ok(())
}

/// A bucket that would let someone remove a digest within 10 years gets none.
#[laravel::test(app = short_lock)]
async fn a_bucket_with_a_shorter_lock_gets_none(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let pair = look_alike::create().await?;
    write(&pair, pair.a.company, 1).await?;
    app.command(NIGHTLY)
        .await
        .assert_exit_code(1)
        .assert_error_output_contains("does not lock what is in it for 10 years");
    assert_eq!(names(pair.a.company).await?, Vec::<String>::new());
    Ok(())
}

/// A process without the keys checks the chains alone and says so; at night
/// that is trouble. The scheduler runs it with `--keep`.
#[laravel::test(app = without_keys)]
async fn without_keys_it_says_that_nothing_was_compared(app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    write(&pair, pair.a.company, 1).await?;
    app.command("activity:verify")
        .await
        .assert_successful()
        .assert_error_output_contains("no keys for the digests outside the database");
    app.command(NIGHTLY).await.assert_exit_code(1);
    app.command("schedule:list")
        .await
        .assert_output_contains(NIGHTLY);
    Ok(())
}
