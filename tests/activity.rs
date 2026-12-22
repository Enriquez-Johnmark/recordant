//! W2.4 (D-147): access entries and "no log, no access". Opening a Version
//! is logged with the IP address and device; views are grouped per person,
//! per Version, per 10 minutes on the clock, and every download is its own
//! entry; when the entry cannot be written there is no receipt, so nothing
//! can be served.

use std::net::{IpAddr, Ipv4Addr};

use app::activity::{
    self, Access, DOWNLOAD_NOT_LOGGED, Event, Origin, VIEW_BUCKET_SECONDS, VIEW_NOT_LOGGED,
};
use app::details::Standard;
use app::tenancy;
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

/// What each person sees of the log, by their level on each Folder (W2.7,
/// D-151): Contribute the changes to its Documents, Manage also the views
/// and the Folder's own entries, an admin everything, with IP addresses and
/// devices; company-wide entries are for admins; an Inbox item's entries
/// for who captured it and the Inbox reviewers (D-092); nobody an entry
/// about a Document they cannot open (D-056); and never another company's.
#[laravel::test]
async fn each_person_sees_only_what_their_role_and_documents_allow(
    _app: Application,
) -> laravel::Result<()> {
    let luzon = fixtures::company("Luzon Freight", "luzon").await?;
    let visayas = fixtures::company("Luzon Freight Visayas", "luzon-visayas").await?;
    let mut people = Vec::new();
    for (name, role) in [
        ("Rosa", "Admin"),
        ("Sam", "Staff"),
        ("Vic", "Viewer"),
        ("Ada", "Auditor"),
        ("Tess", "Staff"),
    ] {
        if role == "Auditor" {
            // An admin who does not review Inbox items (D-092).
            fixtures::role(luzon, "Auditor", &["use", "download", "admin"]).await?;
        }
        let user = fixtures::user(name, &format!("{}@luzon.test", name.to_lowercase())).await?;
        fixtures::member(luzon, user.id, role).await?;
        people.push(user);
    }
    let [rosa, sam, vic, ada, tess] = [&people[0], &people[1], &people[2], &people[3], &people[4]];
    let outsider = fixtures::user("Olga", "olga@visayas.test").await?;
    fixtures::member(visayas, outsider.id, "Admin").await?;

    let filed = fixtures::document(luzon, "Lease, Unit 3B", rosa.id).await?;
    let general = fixtures::general(luzon).await?;
    fixtures::file(luzon, filed, general).await?;
    // Tess manages General; Payroll has no grants, so only admins open it.
    fixtures::grant_person(luzon, general, tess.id, "manage").await?;
    let payroll = fixtures::folder(luzon, None, "Payroll", false).await?;
    let payslip = fixtures::document(luzon, "Payslip", rosa.id).await?;
    fixtures::file(luzon, payslip, payroll).await?;
    let sams_item = fixtures::document(luzon, "Sam's scan", sam.id).await?;
    let rosas_item = fixtures::document(luzon, "Rosa's scan", rosa.id).await?;
    let sams_upload = str::ulid();
    db::query!(
        "INSERT INTO uploads (company_id, id, user_id, filename, mime_type, size_bytes, storage_key, s3_upload_id, status)
         VALUES ({luzon}, {sams_upload}, {sam.id}, 'scan.exe', 'application/octet-stream', 1, 'k', 'u', 'rejected')"
    )
    .insert()
    .await?;
    let role: Option<Ulid> =
        db::query!("SELECT id FROM roles WHERE company_id = {luzon} AND name = 'Viewer'")
            .scalar()
            .await?;
    let role = role.expect("the Viewer role");

    tenancy::within(luzon, async |tx| {
        let filing = Event::DocumentFiled {
            document: filed,
            document_type: str::ulid(),
            type_name: "Lease",
            file_as: "Lease, Unit 3B",
            folder: general,
            title: "Lease, Unit 3B",
            standard: &Standard::default(),
            details: &json!({}),
            labels: &app::versions::Labels::default(),
        };
        activity::record(tx, luzon, Some(rosa.id), &filing).await?;
        for (document, by) in [(sams_item, sam.id), (rosas_item, rosa.id)] {
            let uploaded = Event::DocumentUploaded {
                document,
                upload: str::ulid(),
                filename: "scan.pdf",
                sha256: "ab",
                size: 1,
            };
            activity::record(tx, luzon, Some(by), &uploaded).await?;
        }
        let rejected = Event::UploadRejected {
            upload: sams_upload,
            filename: "scan.exe",
            reason: "not a document",
        };
        activity::record(tx, luzon, Some(sam.id), &rejected).await?;
        let abilities = Event::RoleAbilitiesChanged {
            role,
            name: "Viewer",
            old: vec!["use".to_owned()],
            new: vec!["use".to_owned(), "download".to_owned()],
        };
        activity::record(tx, luzon, Some(rosa.id), &abilities).await?;
        let payroll_made = Event::FolderCreated {
            folder: payroll,
            parent: None,
            name: "Payroll",
        };
        activity::record(tx, luzon, Some(rosa.id), &payroll_made).await?;
        let payslip_filed = Event::DocumentFiled {
            document: payslip,
            document_type: str::ulid(),
            type_name: "Payslip",
            file_as: "official",
            folder: payroll,
            title: "Lease, Unit 3B",
            standard: &Standard::default(),
            details: &json!({}),
            labels: &app::versions::Labels::default(),
        };
        activity::record(tx, luzon, Some(rosa.id), &payslip_filed).await?;
        let renamed = Event::FolderRenamed {
            folder: general,
            old: "General",
            new: "General files",
        };
        activity::record(tx, luzon, Some(rosa.id), &renamed).await
    })
    .await?;
    let _receipt =
        activity::record_access(luzon, sam.id, Access::Viewed, filed, 1, &origin()).await?;
    // Sam opens his own Inbox item: an access entry admins see, he does not.
    let _receipt =
        activity::record_access(luzon, sam.id, Access::Viewed, sams_item, 1, &origin()).await?;
    // The other company's entries, about a look-alike Document.
    let theirs = fixtures::document(visayas, "Lease, Unit 3B", outsider.id).await?;
    let _receipt = activity::record_access(
        visayas,
        outsider.id,
        Access::Downloaded,
        theirs,
        1,
        &origin(),
    )
    .await?;

    let seen = async |user: &app::models::User| -> laravel::Result<Vec<(String, Option<Ulid>)>> {
        let abilities = app::abilities::of(luzon, user.id).await?;
        let entries = activity::entries(luzon, user.id, abilities, 100).await?;
        let mut seen: Vec<_> = entries
            .into_iter()
            .map(|entry| (entry.action, entry.subject_id))
            .collect();
        seen.sort();
        Ok(seen)
    };
    let expect = |mut entries: Vec<(&str, Ulid)>| {
        entries.sort();
        entries
            .into_iter()
            .map(|(action, subject)| (action.to_owned(), Some(subject)))
            .collect::<Vec<_>>()
    };

    // Rosa, an admin and Inbox reviewer, sees everything.
    assert_eq!(
        seen(rosa).await?,
        expect(vec![
            ("document.filed", filed),
            ("document.uploaded", sams_item),
            ("document.uploaded", rosas_item),
            ("upload.rejected", sams_upload),
            ("role.abilities_changed", role),
            ("document.viewed", filed),
            ("document.viewed", sams_item),
            ("folder.created", payroll),
            ("document.filed", payslip),
            ("folder.renamed", general),
        ])
    );
    // Sam, Staff, contributes to General: its changes, not its views or its
    // own entries; of the Inbox only his own; nothing of Payroll or roles.
    assert_eq!(
        seen(sam).await?,
        expect(vec![
            ("document.filed", filed),
            ("document.uploaded", sams_item),
            ("upload.rejected", sams_upload),
        ])
    );
    // Tess, Staff who manages General, also sees its views and its entries.
    assert_eq!(
        seen(tess).await?,
        expect(vec![
            ("document.filed", filed),
            ("document.viewed", filed),
            ("folder.renamed", general),
        ])
    );
    // Vic, a Viewer, may open General but sees nothing of its log.
    assert_eq!(seen(vic).await?, vec![]);
    // Ada, an admin who does not review the Inbox, sees views and every
    // Folder but not other people's Inbox items.
    assert_eq!(
        seen(ada).await?,
        expect(vec![
            ("document.filed", filed),
            ("role.abilities_changed", role),
            ("document.viewed", filed),
            ("folder.created", payroll),
            ("document.filed", payslip),
            ("folder.renamed", general),
        ])
    );

    // An admin's view entry says where it came from; the payload of a
    // change is there to read.
    let abilities = app::abilities::of(luzon, rosa.id).await?;
    let entries = activity::entries(luzon, rosa.id, abilities, 100).await?;
    let view = entries
        .iter()
        .find(|entry| entry.action == "document.viewed")
        .expect("the view");
    assert_eq!(
        (
            view.ip.as_deref(),
            view.device.as_deref(),
            view.version,
            view.actor_id
        ),
        (
            Some("203.0.113.7"),
            Some("Chrome on Windows"),
            Some(1),
            Some(sam.id)
        )
    );
    assert_eq!(view.payload, None);
    let filing = entries
        .iter()
        .find(|entry| entry.action == "document.filed" && entry.subject_id == Some(filed))
        .expect("the filing");
    assert_eq!(
        filing
            .payload
            .as_ref()
            .and_then(|payload| payload.get("folder_id")),
        Some(&serde_json::json!(general))
    );
    assert_eq!(
        (filing.ip.as_deref(), filing.device.as_deref()),
        (None, None)
    );
    // No more than asked for.
    assert_eq!(
        activity::entries(luzon, rosa.id, abilities, 2).await?.len(),
        2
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
