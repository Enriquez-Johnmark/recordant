//! W2.4 (D-147): access entries and "no log, no access". Opening a Version
//! is logged with the IP address and device; views are grouped per person,
//! per Version, per 10 minutes on the clock, and every download is its own
//! entry; when the entry cannot be written there is no receipt, so nothing
//! can be served.

use std::net::{IpAddr, Ipv4Addr};

use app::activity::{
    self, Access, DOWNLOAD_NOT_LOGGED, Origin, VIEW_BUCKET_SECONDS, VIEW_NOT_LOGGED,
};
use app::testing::fixtures;
use laravel::db;
use laravel::str::{self, Ulid};
use laravel::testing::prelude::*;
use laravel::time::Timestamp;

const CHROME_ON_WINDOWS: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 \
     (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

fn origin() -> Origin {
    Origin::new(IpAddr::V4(Ipv4Addr::new(203, 0, 113, 7)), CHROME_ON_WINDOWS)
}

struct Setup {
    company: Ulid,
    alice: i64,
    bob: i64,
    document: Ulid,
}

async fn setup() -> laravel::Result<Setup> {
    let company = fixtures::company("Luzon Freight", "luzon").await?;
    let alice = fixtures::user("Alice", "alice@luzon.test").await?;
    let bob = fixtures::user("Bob", "bob@luzon.test").await?;
    fixtures::member(company, alice.id, "Admin").await?;
    fixtures::member(company, bob.id, "Viewer").await?;
    let document = fixtures::document(company, "Lease, Unit 3B", alice.id).await?;
    Ok(Setup {
        company,
        alice: alice.id,
        bob: bob.id,
        document,
    })
}

/// One access entry as stored: who, what, which Version, from where, and
/// its bucket in Unix seconds (none for a download).
type Entry = (i64, String, i32, String, String, Option<i64>);

/// The company's access entries, in a fixed order.
async fn access_entries(company: Ulid, document: Ulid) -> laravel::Result<Vec<Entry>> {
    let rows = db::query!(
        "SELECT actor_id, action, version, host(ip) AS ip, device,
                extract(epoch FROM bucket)::bigint AS bucket
         FROM activity_log
         WHERE company_id = {company} AND subject_type = 'document' AND subject_id = {document}
         ORDER BY actor_id, action, version, bucket NULLS LAST"
    )
    .select()
    .await?;
    rows.iter()
        .map(|row| {
            Ok((
                row.try_get("actor_id")?,
                row.try_get("action")?,
                row.try_get("version")?,
                row.try_get("ip")?,
                row.try_get("device")?,
                row.try_get("bucket")?,
            ))
        })
        .collect()
}

/// Travel to one second into the next 10-minute bucket, and give its start.
fn into_the_next_bucket(app: &Application) -> i64 {
    let bucket = i64::try_from(VIEW_BUCKET_SECONDS).unwrap_or(600);
    let now = laravel::now().timestamp().as_second();
    let start = now - now.rem_euclid(bucket) + bucket;
    app.travel_to(Timestamp::from_second(start + 1).expect("a valid time"));
    start
}

#[laravel::test]
async fn ten_views_of_one_version_in_ten_minutes_make_one_entry(
    app: Application,
) -> laravel::Result<()> {
    let s = setup().await?;
    let view = async |actor, version| {
        activity::record_access(
            s.company,
            actor,
            Access::Viewed,
            s.document,
            version,
            &origin(),
        )
        .await
        .map(drop)
    };
    let start = into_the_next_bucket(&app);

    // Ten views of version 2 in the same bucket, the last one 9 minutes in.
    for _ in 0..5 {
        view(s.alice, 2).await?;
    }
    app.travel(9.minutes());
    for _ in 0..5 {
        view(s.alice, 2).await?;
    }
    // Another Version, and another person, are entries of their own.
    view(s.alice, 3).await?;
    view(s.bob, 2).await?;
    // Every download is its own entry.
    for _ in 0..2 {
        let _receipt = activity::record_access(
            s.company,
            s.alice,
            Access::Downloaded,
            s.document,
            2,
            &origin(),
        )
        .await?;
    }
    // The next bucket starts a new group.
    app.travel(1.minutes());
    view(s.alice, 2).await?;

    let from = |actor, action: &str, version, bucket| {
        (
            actor,
            action.to_owned(),
            version,
            "203.0.113.7".to_owned(),
            "Chrome on Windows".to_owned(),
            bucket,
        )
    };
    let next = start + 600;
    let mut expected = vec![
        from(s.alice, "document.downloaded", 2, None),
        from(s.alice, "document.downloaded", 2, None),
        from(s.alice, "document.viewed", 2, Some(start)),
        from(s.alice, "document.viewed", 2, Some(next)),
        from(s.alice, "document.viewed", 3, Some(start)),
        from(s.bob, "document.viewed", 2, Some(start)),
    ];
    expected.sort_by_key(|(actor, ..)| *actor);
    assert_eq!(access_entries(s.company, s.document).await?, expected);

    // An access entry holds ids only: nothing goes to the payloads.
    let payloads: Option<i64> =
        db::query!("SELECT count(*) FROM activity_payloads WHERE company_id = {s.company}")
            .scalar()
            .await?;
    assert_eq!(payloads, Some(0));
    Ok(())
}

#[laravel::test]
async fn with_the_log_unwritable_no_receipt_is_given(_app: Application) -> laravel::Result<()> {
    let s = setup().await?;
    // The test's own transaction is rolled back, so the grant comes back.
    db::query!("REVOKE INSERT ON activity_log FROM recordant_app")
        .statement()
        .await?;

    for (access, message) in [
        (Access::Viewed, VIEW_NOT_LOGGED),
        (Access::Downloaded, DOWNLOAD_NOT_LOGGED),
    ] {
        let Err(refusal) =
            activity::record_access(s.company, s.alice, access, s.document, 1, &origin()).await
        else {
            panic!("{access:?} gave a receipt with the log unwritable");
        };
        assert_eq!(refusal.status(), 503);
        assert!(
            format!("{refusal:#}").contains(message),
            "{access:?} was refused with: {refusal:#}"
        );
        assert_eq!(access.refusal(), message);
    }
    assert_eq!(access_entries(s.company, s.document).await?, vec![]);
    Ok(())
}

#[laravel::test]
async fn the_database_keeps_one_view_per_bucket_and_where_from_only_on_access(
    _app: Application,
) -> laravel::Result<()> {
    let s = setup().await?;
    let insert = async |version: Option<i32>, ip: Option<&str>, bucket: Option<&str>| {
        let id = str::ulid();
        db::transaction(async |tx| {
            db::query!(
                tx,
                "INSERT INTO activity_log
                     (company_id, id, actor_id, action, subject_type, subject_id, version, ip, device, bucket)
                 VALUES ({s.company}, {id}, {s.alice}, 'document.viewed', 'document', {s.document},
                         {version}, {ip}::inet, CASE WHEN {ip}::text IS NULL THEN NULL ELSE 'Chrome on Windows' END,
                         {bucket}::timestamptz)"
            )
            .insert()
            .await
        })
        .await
    };

    // Two writers racing in one bucket: the second is refused by the index,
    // which the writer turns into "already logged".
    insert(Some(2), Some("203.0.113.7"), Some("2026-12-12 01:20:00+00")).await?;
    let again = insert(
        Some(2),
        Some("198.51.100.4"),
        Some("2026-12-12 01:20:00+00"),
    )
    .await;
    refused(again, "activity_log_one_entry_per_bucket");
    // The same bucket for another Version is another entry.
    insert(Some(3), Some("203.0.113.7"), Some("2026-12-12 01:20:00+00")).await?;

    // A bucket is always on a 10-minute boundary.
    let off = insert(Some(2), Some("203.0.113.7"), Some("2026-12-12 01:25:00+00")).await;
    refused(off, "activity_log_bucket_is_ten_minutes");
    // Only an access entry records an IP address and device, and it must.
    let change_with_ip = insert(None, Some("203.0.113.7"), None).await;
    refused(
        change_with_ip,
        "activity_log_only_access_records_where_from",
    );
    let access_without_ip = insert(Some(2), None, None).await;
    refused(
        access_without_ip,
        "activity_log_only_access_records_where_from",
    );
    Ok(())
}

fn refused<T: std::fmt::Debug>(result: laravel::Result<T>, reason: &str) {
    match result {
        Ok(value) => panic!("expected a refusal ({reason}), but it succeeded: {value:?}"),
        Err(error) => {
            let message = format!("{error:#}");
            assert!(
                message.contains(reason),
                "expected a refusal containing {reason:?}, got: {message}"
            );
        }
    }
}
