//! W4.3 (D-203): new files are read before those that can wait, a very long
//! one is read in part and says so, an admin has a Version read again, and
//! the pages read from pictures are counted.

mod support;

use app::jobs::{ReadMissing, ReadVersion};
use app::models::User;
use app::reading::{self, BEING_READ};
use app::storage::Marks;
use app::tenancy;
use app::versions;
use laravel::db;
use laravel::queue;
use laravel::str::Ulid;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde_json::Value;
use support::arriving::{scan, sent};
use support::folders::{Office, in_a, office};
use support::reading::{pages, progress, read, read_whole, sample, version_of};
use support::storage::{app_with_storage, configure_with_storage, storage_running};
use support::tools::tools_ready;
use support::trash::lease;

const PDF: &str = "application/pdf";

/// One page with nothing on it.
const EMPTY_SIDE: &[u8] = b"%PDF-1.4
1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj
2 0 obj<</Type/Pages/Count 1/Kids[3 0 R]>>endobj
3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 595 842]>>endobj
xref
0 4
0000000000 65535 f\x20
0000000009 00000 n\x20
0000000052 00000 n\x20
0000000101 00000 n\x20
trailer<</Size 4/Root 1 0 R>>
startxref
164
%%EOF
";

fn app_with_a_queue() -> Application {
    configure_with_storage()
        .with_env("QUEUE_CONNECTION", "database")
        .create()
}

fn app_that_reads_five_pages() -> Application {
    configure_with_storage()
        .with_env("READING_PAGES", "5")
        .create()
}

/// A prop of the page at `path`, in the company the office works in.
async fn prop(app: &Application, office: &Office, who: &User, (path, name): (&str, &str)) -> Value {
    let page = app
        .get(path)
        .acting_as(who)
        .with_session(in_a(office))
        .await;
    page.assert_ok();
    page.assert_inertia()
        .prop(name)
        .cloned()
        .unwrap_or(Value::Null)
}

async fn waiting(company: Ulid) -> laravel::Result<i64> {
    tenancy::within(company, async |tx| reading::waiting(tx).await).await
}

/// The last `many` months of a company, as (first day, pages).
async fn months(company: Ulid, many: i32) -> laravel::Result<Vec<(String, i64)>> {
    let months = tenancy::within(company, async |tx| reading::months(tx, many).await).await?;
    Ok(months
        .into_iter()
        .map(|one| (one.month, one.pages))
        .collect())
}

/// The queues as the worker empties them (scripts/worker.sh, README.md).
const WORK: &str = "queue:work --queue=read,read-later --stop-when-empty";

#[laravel::test(app = app_with_a_queue)]
async fn a_new_file_goes_before_those_that_can_wait(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let office = office().await?;
    let a = office.pair.a.company;
    let mut old = Vec::new();
    for text in ["one", "two", "three"] {
        let note = version_of(
            &office.pair,
            text.as_bytes(),
            "text/plain",
            Marks::clean(None),
        );
        old.push(note.await?);
    }
    // Three that were there already, found at night, and then a new one.
    ReadMissing {
        company_id: a,
        again: false,
    }
    .dispatch()
    .await?;
    app.command(&format!("{WORK} --max-jobs=1"))
        .await
        .assert_successful();
    let new = version_of(&office.pair, b"new", "text/plain", Marks::clean(None)).await?;
    ReadVersion {
        company_id: a,
        version_id: new,
        later: false,
    }
    .send()
    .await?;

    app.command(&format!("{WORK} --max-jobs=1"))
        .await
        .assert_successful();
    assert_eq!(progress(new).await?, read_whole(1));
    for version in &old {
        assert_eq!(progress(*version).await?, None);
    }
    app.command(WORK).await.assert_successful();
    for version in old {
        assert_eq!(progress(version).await?, read_whole(1));
    }
    Ok(())
}

/// W9.4 (D-211): a file that was hard to read says so in the Inbox, while
/// the paper is at hand, and later to everyone who sees the Version.
#[laravel::test(app = app_with_storage)]
async fn a_file_that_was_hard_to_read_says_so(app: Application) -> laravel::Result<()> {
    if !storage_running() || !tools_ready() {
        return Ok(());
    }
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, &office.pair.both);
    for (name, file) in [
        ("sharp.jpg", "reading/invoice-straight.jpg"),
        ("blurred.jpg", "reading/invoice-blurred.jpg"),
        ("unreadable.jpg", "reading/invoice-unreadable.jpg"),
    ] {
        let upload = sent(a, maria, name, &sample(file), None).await?;
        app.job(scan(a, upload)).await.assert_succeeded();
    }
    let items = prop(&app, &office, maria, ("/inbox", "items")).await;
    let told: std::collections::BTreeMap<&str, &Value> = items
        .as_array()
        .expect("items")
        .iter()
        .filter(|item| {
            item["filename"]
                .as_str()
                .is_some_and(|name| name.ends_with(".jpg"))
        })
        .map(|item| {
            (
                item["filename"].as_str().expect("a name"),
                &item["hard_to_read"],
            )
        })
        .collect();
    assert_eq!(
        told.into_iter().collect::<Vec<_>>(),
        [
            ("blurred.jpg", &Value::Bool(true)),
            ("sharp.jpg", &Value::Bool(false)),
            ("unreadable.jpg", &Value::Bool(true)),
        ]
    );

    let (document, ..) = lease(&office);
    let blurred = sample("reading/invoice-blurred.jpg");
    let version = version_of(&office.pair, &blurred, "image/jpeg", Marks::clean(None)).await?;
    read(&office.pair, version).await?;
    app::testing::fixtures::grant_person(a, office.contracts, office.vera.id, "view").await?;
    let page = format!("/documents/{document}");
    let shown = prop(&app, &office, maria, (&page, "versions")).await;
    assert_eq!(
        shown["all"][0]["file"]["hard_pages"],
        serde_json::json!([1])
    );
    assert_eq!(shown["all"][0]["file"]["no_words"], false);
    assert_eq!(shown["all"][1]["file"]["hard_pages"], serde_json::json!([]));
    versions::mark_official(a, maria.id, version, None).await?;
    let shown = prop(&app, &office, &office.vera, (&page, "versions")).await;
    assert_eq!(
        shown["official"]["file"]["hard_pages"],
        serde_json::json!([1])
    );
    Ok(())
}

#[laravel::test(app = app_that_reads_five_pages)]
async fn a_very_long_file_is_searchable_in_part(app: Application) -> laravel::Result<()> {
    if !storage_running() || !tools_ready() {
        return Ok(());
    }
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, &office.pair.both);
    let (document, ..) = lease(&office);
    let twelve = sample("reading/twelve.pdf");
    let version = version_of(&office.pair, &twelve, PDF, Marks::clean(Some(false))).await?;
    read(&office.pair, version).await?;
    let part = Some(("read".to_owned(), Some(12), 5, None));
    assert_eq!(progress(version).await?, part);
    assert_eq!(pages(version).await?.len(), 5);

    app::testing::fixtures::grant_person(a, office.contracts, office.vera.id, "view").await?;
    versions::mark_official(a, maria.id, version, None).await?;
    let page = format!("/documents/{document}");
    let shown = prop(&app, &office, maria, (&page, "versions")).await;
    assert_eq!(shown["all"][0]["file"]["first_pages"], 5);
    assert_eq!(shown["all"][1]["file"]["first_pages"], Value::Null);
    // Someone with View is told as well.
    let shown = prop(&app, &office, &office.vera, (&page, "versions")).await;
    assert_eq!(shown["official"]["file"]["first_pages"], 5);

    // A list longer than we take is one too, and one that is not is whole.
    let long = "x".repeat(199_999) + "\n";
    let list = version_of(
        &office.pair,
        long.repeat(105).as_bytes(),
        "text/csv",
        Marks::clean(None),
    )
    .await?;
    read(&office.pair, list).await?;
    let part = Some(("read".to_owned(), Some(106), 5, None));
    assert_eq!(progress(list).await?, part);
    Ok(())
}

#[laravel::test(app = app_with_storage)]
async fn an_admin_has_a_version_read_again(app: Application) -> laravel::Result<()> {
    if !storage_running() || !tools_ready() {
        return Ok(());
    }
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, &office.pair.both);
    let (document, _, unread) = lease(&office);
    let scan = sample("reading/scan.pdf");
    let version = version_of(&office.pair, &scan, PDF, Marks::clean(Some(false))).await?;
    let again = async |version: Ulid, who| {
        app.post(format!("/versions/{version}/read-again"))
            .acting_as(who)
            .with_session(in_a(&office))
            .await
    };
    let path = format!("/documents/{document}");
    let offered = async || {
        let shown = prop(&app, &office, maria, (&path, "versions")).await;
        [0, 1].map(|row| shown["all"][row]["can"]["read_again"] == true)
    };
    let sent = queue::fake();
    // Nothing to read again before it was read.
    tenancy::within_for_worker(a, async |tx| reading::wait(tx, a, version, PDF).await).await?;
    let waits = Some(("reading".to_owned(), None, 0, None));
    assert_eq!(progress(version).await?, waits);
    assert_eq!(offered().await, [false, false]);
    for version in [version, unread] {
        again(version, maria)
            .await
            .assert_invalid_messages(&[("version", BEING_READ)]);
    }
    read(&office.pair, version).await?;
    assert_eq!(offered().await, [true, false]);
    let right = pages(version).await?;
    db::query!("UPDATE page_texts SET body = 'Wrong', sure = 1 WHERE version_id = {version}")
        .update()
        .await?;

    // Jose files into this Folder and is no admin.
    again(version, &office.jose).await.assert_forbidden();
    again(version, maria)
        .await
        .assert_redirect_to(format!("/documents/{document}"));
    sent.assert_pushed_times::<ReadVersion>(1);
    sent.assert_pushed_where::<ReadVersion>(|job| {
        job.company_id == a && job.version_id == version && !job.later
    });
    assert_eq!(offered().await, [false, false]);
    again(version, maria)
        .await
        .assert_invalid_messages(&[("version", BEING_READ)]);
    assert_eq!(waiting(a).await?, 1);
    // What was read stays until the new text is there.
    assert_eq!(pages(version).await?[0].0, "Wrong");

    read(&office.pair, version).await?;
    assert_eq!(pages(version).await?, right);
    assert_eq!(progress(version).await?, read_whole(1));
    assert_eq!(waiting(a).await?, 0);
    let logged: Option<i64> = db::query!(
        "SELECT count(*) FROM activity_log l
         WHERE l.company_id = {a} AND l.action = 'version.read_again' AND l.subject_id = {version} AND l.actor_id = {maria.id}"
    )
    .scalar()
    .await?;
    assert_eq!(logged, Some(1));
    // Its page was read twice, and both count.
    assert_eq!(months(a, 1).await?[0].1, 2);
    Ok(())
}

/// After the reader became better, we have everything read again.
#[laravel::test(app = app_with_storage)]
async fn everything_is_read_again_behind_what_is_new(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let office = office().await?;
    let a = office.pair.a.company;
    db::query!(
        "INSERT INTO version_texts (company_id, version_id, state, pages, pages_done)
         SELECT company_id, version_id, 'read', 0, 0 FROM original_files"
    )
    .insert()
    .await?;
    let note = version_of(&office.pair, b"note", "text/plain", Marks::clean(None)).await?;
    read(&office.pair, note).await?;
    assert!(!reading::unread(a).await?.contains(&note));

    let sent = queue::fake();
    app.command(&format!("text:catch-up {a} --again"))
        .await
        .assert_successful();
    sent.assert_pushed_where::<ReadMissing>(|job| job.company_id == a && job.again);
    app.job(ReadMissing {
        company_id: a,
        again: true,
    })
    .await
    .assert_succeeded();
    sent.assert_pushed_where::<ReadVersion>(|job| job.version_id == note && job.later);
    assert!(reading::unread(a).await?.contains(&note));
    let theirs: Option<i64> = db::query!(
        "SELECT count(*) FROM version_texts WHERE company_id <> {a} AND asked_at IS NOT NULL"
    )
    .scalar()
    .await?;
    assert_eq!(theirs, Some(0));
    Ok(())
}

/// The page meter (D-097): the pages someone would have had to read from a
/// picture, by the month in Manila, each company its own.
#[laravel::test(app = app_with_storage)]
async fn the_pages_read_from_pictures_are_counted(app: Application) -> laravel::Result<()> {
    if !storage_running() || !tools_ready() {
        return Ok(());
    }
    let office = office().await?;
    let (a, b) = (office.pair.a.company, office.pair.b.company);
    // Still January in London, and February in Manila.
    app.travel_to("2027-01-31T16:30:00Z".parse::<Timestamp>()?);
    // One page of three has words of its own.
    let mixed = sample("reading/mixed.pdf");
    let version = version_of(&office.pair, &mixed, PDF, Marks::clean(Some(false))).await?;
    read(&office.pair, version).await?;
    let photo = sample("reading/scan.jpg");
    let version = version_of(&office.pair, &photo, "image/jpeg", Marks::clean(None)).await?;
    read(&office.pair, version).await?;
    // An empty side is looked at like any other, and nothing is found on it.
    let version = version_of(&office.pair, EMPTY_SIDE, PDF, Marks::clean(Some(false))).await?;
    read(&office.pair, version).await?;
    assert_eq!(pages(version).await?[0].0, "");
    let note = version_of(&office.pair, b"Words", "text/plain", Marks::clean(None)).await?;
    read(&office.pair, note).await?;
    let counted: Vec<_> = db::query!("SELECT month::text || ' ' || pages AS read FROM pages_read")
        .select()
        .await?
        .iter()
        .map(|row| row.try_get::<String>("read"))
        .collect::<laravel::Result<_>>()?;
    assert_eq!(counted, ["2027-02-01 4"]);

    // The months since, from the first in which something was read.
    app.travel_to("2027-04-10T01:00:00Z".parse::<Timestamp>()?);
    let month = |day: &str, pages| (day.to_owned(), pages);
    let [april, march] = [month("2027-04-01", 0), month("2027-03-01", 0)];
    let all = [april.clone(), march.clone(), month("2027-02-01", 4)];
    assert_eq!(months(a, 12).await?, all);
    assert_eq!(months(a, 3).await?, all);
    assert_eq!(months(a, 2).await?, [april.clone(), march]);
    assert_eq!(months(b, 12).await?, [april]);
    Ok(())
}
