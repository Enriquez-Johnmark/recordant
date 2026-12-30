//! W14.4 (D-249): one scan that holds several papers is split where our
//! separator sheets or its empty sides are, once someone who sees it in the
//! Inbox has checked it. The scan is kept as it came, until one of its papers
//! is deleted for good. Which pages make a paper is tested in
//! src/splitting.rs.

mod support;

use std::collections::HashMap;
use std::path::Path;

use app::findings;
use app::holds;
use app::jobs::ScanUpload;
use app::ledger::Item;
use app::models::User;
use app::splitting::{GONE, NOT_FOR_THIS, NOT_PAPERS, ONLY_ONE, SEPARATOR_SHEET};
use app::testing::{fixtures, reentered};
use app::tools::{self, Ending, Task};
use app::trash::{self, Again, Category};
use app::{abilities, tenancy, versions};
use laravel::db;
use laravel::queue::{self, QueueFake};
use laravel::str::Ulid;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::arriving::scan;
use support::folders::{Office, by_itself, in_a, logged, office};
use support::reading::{storage, tools};
use support::storage::{app_with_storage, storage_running};
use support::tools::tools_ready;

fn sample(name: &str) -> Vec<u8> {
    std::fs::read(format!("tests/files/splitting/{name}")).expect("the sample")
}

/// The page of the Inbox as `user` sees it.
async fn inbox(app: &Application, office: &Office, user: &User) -> TestResponse {
    let page = app
        .get("/inbox")
        .acting_as(user)
        .with_session(in_a(office))
        .await;
    page.assert_ok();
    page
}

fn prop(page: &TestResponse, name: &str) -> Value {
    page.assert_inertia()
        .prop(name)
        .cloned()
        .unwrap_or(Value::Null)
}

/// What the Inbox says of `document`.
async fn item(app: &Application, office: &Office, user: &User, document: Ulid) -> Value {
    let items = prop(&inbox(app, office, user).await, "items");
    let items = items.as_array().expect("a list");
    items
        .iter()
        .find(|item| item["document_id"] == json!(document))
        .cloned()
        .unwrap_or(Value::Null)
}

async fn split(
    app: &Application,
    office: &Office,
    user: &User,
    document: Ulid,
    parts: &[&str],
) -> TestResponse {
    app.post(format!("/inbox/{document}/split"))
        .acting_as(user)
        .with_session(in_a(office))
        .json(json!({ "parts": parts }))
        .await
}

/// A scan of `pages` pages in the Inbox of `user`, whose file is not stored.
async fn waiting(office: &Office, user: &User, name: &str, pages: i32) -> laravel::Result<Ulid> {
    let company = office.pair.a.company;
    let document = fixtures::document(company, name, user.id).await?;
    let version = fixtures::version(company, document, user.id).await?;
    by_hand(format!(
        "UPDATE original_files SET digitally_signed = false WHERE version_id = '{version}'"
    ))
    .await?;
    fixtures::upload(company, user.id, name, "clean", Some(document)).await?;
    db::query!(
        "INSERT INTO previews (company_id, version_id, pages, ready, cut) VALUES ({company}, {version}, {pages}, {pages}, false)"
    )
    .insert()
    .await?;
    Ok(document)
}

/// Change what nothing changes, as the superuser.
async fn by_hand(change: String) -> laravel::Result<()> {
    db::transaction(async |tx| {
        tx.query("SET LOCAL session_replication_role = replica")
            .statement()
            .await?;
        tx.query(db::AssertSqlSafe(change)).unprepared().await?;
        tx.query("SET LOCAL session_replication_role = origin")
            .statement()
            .await?;
        Ok(())
    })
    .await
}

/// As if every page of `version` had been read.
async fn was_read(company: Ulid, version: Ulid, pages: i32) -> laravel::Result<()> {
    db::query!(
        "INSERT INTO version_texts (company_id, version_id, state, pages, pages_done) VALUES ({company}, {version}, 'read', {pages}, {pages})
         ON CONFLICT (company_id, version_id) DO UPDATE SET state = 'read', pages = {pages}, pages_done = {pages}"
    )
    .insert()
    .await?;
    Ok(())
}

/// The papers `document` was split into, in their order: each upload, its
/// pages and the Document it became.
async fn papers(document: Ulid) -> laravel::Result<Vec<(Ulid, String, Option<Ulid>)>> {
    db::query!(
        "SELECT u.id, p.pages, u.document_id FROM scan_parts p
         JOIN uploads u ON u.company_id = p.company_id AND u.id = p.upload_id
         WHERE p.scan_id = {document} ORDER BY u.created_at"
    )
    .select()
    .await?
    .iter()
    .map(|row| {
        Ok((
            row.try_get("id")?,
            row.try_get("pages")?,
            row.try_get("document_id")?,
        ))
    })
    .collect()
}

/// As if the worker had made each paper of `document`, without its file.
async fn made(office: &Office, document: Ulid) -> laravel::Result<Vec<Ulid>> {
    let company = office.pair.a.company;
    let mut done = Vec::new();
    for (upload, ..) in papers(document).await? {
        let user = office.jose.id;
        let paper = fixtures::document(company, "Paper", user).await?;
        let version = fixtures::version(company, paper, user).await?;
        by_hand(format!(
            "UPDATE original_files SET sha256 = encode(sha256('{version}'), 'hex') WHERE version_id = '{version}'"
        ))
        .await?;
        db::query!(
            "UPDATE uploads SET status = 'clean', document_id = {paper},
                    sha256 = (SELECT o.sha256 FROM original_files o JOIN versions v ON v.id = o.version_id WHERE v.document_id = {paper})
             WHERE id = {upload}"
        )
        .update()
        .await?;
        done.push(paper);
    }
    Ok(done)
}

async fn is_there(document: Ulid) -> laravel::Result<bool> {
    let there: Option<bool> =
        db::query!("SELECT EXISTS (SELECT FROM documents WHERE id = {document})")
            .scalar()
            .await?;
    Ok(there == Some(true))
}

/// Pages `first` to `last` of `pdf` as they look, byte for byte.
async fn pictures(pdf: &Path, first: u32, last: u32) -> laravel::Result<Vec<Vec<u8>>> {
    let into = tempfile::tempdir()?;
    let task = Task::PdfPages {
        first,
        last,
        width: 300,
    };
    let Ending::Made(many) = tools::run(&tools(), task, pdf, into.path()).await? else {
        panic!("the pages can be drawn")
    };
    (1..=many)
        .map(|page| Ok(std::fs::read(into.path().join(page.to_string()))?))
        .collect()
}

/// The acceptance of W14.4, but for the browser: a scan of 20 pages with 4
/// sheets becomes 5 items, whose pages are the scan's, and is kept.
#[laravel::test(app = app_with_storage)]
async fn a_batch_of_twenty_pages_becomes_five_items_and_is_kept(
    app: Application,
) -> laravel::Result<()> {
    if !storage_running() || !tools_ready() {
        return Ok(());
    }
    let sent: QueueFake = queue::fake();
    let office = office().await?;
    let (a, jose, maria) = (office.pair.a.company, &office.jose, &office.pair.both);
    let batch = sample("batch.pdf");
    let upload = support::arriving::sent(a, jose, "Monday.pdf", &batch, None).await?;
    db::query!(
        "UPDATE uploads SET channel = 'person', sent_from = 'Chrome on Windows' WHERE id = {upload}"
    )
    .update()
    .await?;
    app.job(scan(a, upload)).await.assert_succeeded();
    let (document, version) = of_upload(upload).await?;
    db::query!("INSERT INTO previews (company_id, version_id, pages, ready, cut) VALUES ({a}, {version}, 20, 20, false)")
        .insert()
        .await?;

    // Nothing is proposed before the worker has looked.
    let before = item(&app, &office, jose, document).await;
    assert_eq!(
        (&before["can_split"], &before["found"]["papers"]),
        (&json!(true), &json!([]))
    );
    was_read(a, version, 20).await?;
    findings::look(&storage(), &tools(), (a, version)).await?;
    let found = item(&app, &office, jose, document).await["found"].clone();
    let five = ["1-4", "6-8", "10-13", "15-16", "18-20"];
    assert_eq!(found["papers"], json!(five));
    // The code on the sheets is no number of anything.
    assert_eq!(found["reference"], Value::Null);

    // A reviewer splits what a colleague sent, whose the papers are.
    let answer = split(&app, &office, maria, document, &five).await;
    // The next one is opened, as after filing.
    answer.assert_redirect();
    sent.assert_pushed_times::<ScanUpload>(5);
    // Being made, they are in the Inbox already, in their order.
    let page = inbox(&app, &office, jose).await;
    let names = |page: &TestResponse| -> Vec<Value> {
        let items = prop(page, "items");
        let mine = items.as_array().expect("a list").iter();
        mine.map(|item| item["filename"].clone())
            .filter(|name| name.as_str().is_some_and(|name| name.starts_with("Monday")))
            .collect()
    };
    let parts: Vec<Value> = (1..=5)
        .map(|n| json!(format!("Monday, part {n}.pdf")))
        .collect();
    assert_eq!(names(&page), parts);

    let folder = tempfile::tempdir()?;
    let whole = folder.path().join("whole");
    std::fs::write(&whole, &batch)?;
    for (upload, pages, _) in papers(document).await? {
        app.job(scan(a, upload)).await.assert_succeeded();
        let (paper, version) = of_upload(upload).await?;
        let file = folder.path().join(paper.to_string());
        let mut body = storage()
            .original(&key(version).await?)
            .await?
            .expect("the file");
        let mut content = Vec::new();
        while let Some(bytes) = body.next().await {
            content.extend_from_slice(&bytes.expect("bytes"));
        }
        std::fs::write(&file, &content)?;
        let (first, last) = pages.split_once('-').expect("several pages");
        let (first, last): (u32, u32) = (first.parse()?, last.parse()?);
        let copied = pictures(&file, 1, last - first + 1).await?;
        assert!(copied == pictures(&whole, first, last).await?, "{pages}");
        assert_eq!(copied.len(), usize::try_from(last - first + 1)?);
    }
    let page = inbox(&app, &office, jose).await;
    assert_eq!(names(&page), parts);
    let ready = prop(&page, "items");
    assert!(
        ready
            .as_array()
            .expect("a list")
            .iter()
            .all(|item| item["status"] == "clean")
    );
    // A paper is not looked at once more: someone chose its pages.
    let (paper, version) = of_upload(papers(document).await?[0].0).await?;
    was_read(a, version, 4).await?;
    findings::look(&storage(), &tools(), (a, version)).await?;
    let looked: Option<bool> =
        db::query!("SELECT papers IS NULL FROM version_findings WHERE version_id = {version}")
            .scalar()
            .await?;
    assert_eq!(looked, Some(true));

    // The scan is out of the Inbox and is what it was.
    assert_eq!(item(&app, &office, jose, document).await, Value::Null);
    let aside = json!([{ "id": document, "filename": "Monday.pdf", "why": "split", "by": maria.name, "until": null }]);
    page.assert_inertia().equals("aside", &aside);
    let kept = of_upload(upload).await?.1;
    let mut body = storage()
        .original(&key(kept).await?)
        .await?
        .expect("the scan");
    let mut content = Vec::new();
    while let Some(bytes) = body.next().await {
        content.extend_from_slice(&bytes.expect("bytes"));
    }
    assert!(content == batch, "the scan is kept as it came");

    // And each says where it is from.
    assert_eq!(
        logged(a, "document.split").await?,
        [(document, maria.id, json!({ "parts": five }))]
    );
    let uploaded = logged(a, "document.uploaded").await?;
    let of_paper = uploaded
        .iter()
        .find(|(id, ..)| *id == paper)
        .expect("its entry");
    assert_eq!(of_paper.1, maria.id);
    assert_eq!(
        (&of_paper.2["pages"], &of_paper.2["scan_id"]),
        (&json!("1-4"), &json!(document))
    );
    fixtures::file(a, paper, office.contracts).await?;
    let seen = app
        .get(format!("/documents/{paper}"))
        .acting_as(jose)
        .with_session(in_a(&office))
        .await;
    seen.assert_inertia()
        .equals("versions.all.0.of_scan", "1-4")
        .equals(
            "versions.all.0.capture",
            json!({ "channel": "person", "sent_from": "Chrome on Windows" }),
        );
    Ok(())
}

/// The Document and the Version an upload became.
async fn of_upload(upload: Ulid) -> laravel::Result<(Ulid, Ulid)> {
    let row = db::query!(
        "SELECT v.document_id, v.id FROM uploads u JOIN versions v ON v.document_id = u.document_id WHERE u.id = {upload}"
    )
    .select()
    .await?;
    let row = row.first().expect("it was accepted");
    Ok((row.try_get("document_id")?, row.try_get("id")?))
}

async fn key(version: Ulid) -> laravel::Result<String> {
    let key = db::query!("SELECT storage_key FROM original_files WHERE version_id = {version}")
        .scalar()
        .await?;
    Ok(key.expect("a file"))
}

/// The back of a paper with holes, dust, a streak and the front showing
/// through is empty; one with a few words is not, nor an empty page typed.
#[laravel::test(app = app_with_storage)]
async fn an_empty_side_is_told_from_one_with_little_on_it(app: Application) -> laravel::Result<()> {
    if !storage_running() || !tools_ready() {
        return Ok(());
    }
    let office = office().await?;
    let a = office.pair.a.company;
    let upload =
        support::arriving::sent(a, &office.jose, "Mail.pdf", &sample("both-sides.pdf"), None)
            .await?;
    app.job(scan(a, upload)).await.assert_succeeded();
    let (_, version) = of_upload(upload).await?;
    let look = async || {
        was_read(a, version, 5).await?;
        findings::look(&storage(), &tools(), (a, version)).await?;
        let papers: Option<String> = db::query!(
            "SELECT coalesce(papers, '') FROM version_findings WHERE version_id = {version}"
        )
        .scalar()
        .await?;
        Ok::<_, laravel::Error>(papers)
    };
    assert_eq!(look().await?.as_deref(), Some("pbppp"));
    // The sheet itself, as it is downloaded, before any scanner.
    let sheet = app
        .get("/scanning/separator-sheet")
        .acting_as(&office.jose)
        .with_session(in_a(&office))
        .await;
    sheet.assert_ok();
    let folder = tempfile::tempdir()?;
    let file = folder.path().join("sheet");
    std::fs::write(&file, SEPARATOR_SHEET)?;
    let task = Task::Papers { first: 1, last: 1 };
    assert_eq!(
        tools::run(&tools(), task, &file, folder.path()).await?,
        Ending::Made(1)
    );
    assert_eq!(std::fs::read(folder.path().join("1"))?, b"sheet");
    // A signed one is not looked at: it would lose its signature.
    by_hand(format!(
        "UPDATE original_files SET digitally_signed = true WHERE version_id = '{version}'"
    ))
    .await?;
    db::query!("DELETE FROM version_findings WHERE version_id = {version}")
        .delete()
        .await?;
    assert_eq!(look().await?.as_deref(), Some(""));
    Ok(())
}

/// Whoever sees it in the Inbox splits it; the papers are whose it was. To
/// anyone else it is not there.
#[laravel::test]
async fn who_sees_it_in_the_inbox_splits_it(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let office = office().await?;
    let (jose, maria) = (&office.jose, &office.pair.both);
    let document = waiting(&office, jose, "Mail.pdf", 6).await?;
    let theirs = office.pair.b.documents[0];
    for (user, scan) in [
        (&office.pia, document),
        (&office.vera, document),
        (jose, theirs),
        (maria, theirs),
    ] {
        split(&app, &office, user, scan, &["1", "2"])
            .await
            .assert_not_found();
    }
    let page = inbox(&app, &office, maria).await;
    assert!(prop(&page, "auth.company.to_file").as_i64() > Some(0));

    split(&app, &office, maria, document, &["1-2,4", "5"])
        .await
        .assert_redirect();
    let owners: Option<Value> = db::query!(
        "SELECT json_agg(json_build_array(u.user_id, u.filename, u.status, p.pages, p.split_by) ORDER BY u.created_at)
         FROM scan_parts p JOIN uploads u ON u.id = p.upload_id"
    )
    .scalar()
    .await?;
    let expected = json!([
        [
            jose.id,
            "Mail, part 1.pdf",
            "quarantined",
            "1-2,4",
            maria.id
        ],
        [jose.id, "Mail, part 2.pdf", "quarantined", "5", maria.id],
    ]);
    assert_eq!(owners, Some(expected));
    // It is there once: a second split, by whoever was slower, is refused.
    split(&app, &office, jose, document, &["1", "2"])
        .await
        .assert_not_found();
    assert_eq!(papers(document).await?.len(), 2);
    let aside = prop(&inbox(&app, &office, jose).await, "aside");
    assert_eq!(
        (&aside[0]["why"], &aside[0]["by"], &aside[0]["until"]),
        (&json!("split"), &json!(maria.name), &Value::Null)
    );
    let nothing = prop(&inbox(&app, &office, &office.pia).await, "aside");
    assert_eq!(nothing, json!([]));
    Ok(())
}

#[laravel::test]
async fn what_is_not_split_is_refused_with_the_reason(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let office = office().await?;
    let jose = &office.jose;
    let document = waiting(&office, jose, "Mail.pdf", 6).await?;
    for (parts, why) in [
        (&["1-6"][..], ONLY_ONE),
        (&["1-3", "3-6"], NOT_PAPERS),
        (&["4-6", "1-3"], NOT_PAPERS),
        (&["1-3", "4-7"], NOT_PAPERS),
        (&["1-3", "4;ls"], NOT_PAPERS),
        (&["0", "1"], NOT_PAPERS),
        // No sum is worked out, here or by the database.
        (&["2/2", "4/2"], NOT_PAPERS),
    ] {
        split(&app, &office, jose, document, parts)
            .await
            .assert_invalid_messages(&[("parts", why)]);
    }
    let made: Option<i64> = db::query!("SELECT count(*) FROM scan_parts")
        .scalar()
        .await?;
    assert_eq!(made, Some(0));

    // Each for its own reason.
    for (what, change) in [
        (
            "signed",
            "UPDATE original_files SET digitally_signed = true",
        ),
        (
            "nobody looked",
            "UPDATE original_files SET digitally_signed = NULL",
        ),
        (
            "not checked",
            "UPDATE original_files SET unchecked = 'unfinished'",
        ),
        (
            "a photo",
            "UPDATE original_files SET digitally_signed = NULL, media_type = 'image/jpeg'",
        ),
        ("not counted yet", "DELETE FROM previews"),
        ("too long", "UPDATE previews SET pages = 201"),
        (
            "a virus was found in it since",
            "INSERT INTO virus_checks (company_id, version_id, checked_at, virus, found_at)
             SELECT company_id, version_id, now(), 'Eicar', now() FROM original_files",
        ),
    ] {
        let document = waiting(&office, jose, "Other.pdf", 6).await?;
        let change = format!(
            "{change} WHERE version_id IN (SELECT id FROM versions WHERE document_id = '{document}')"
        );
        by_hand(change).await?;
        assert_eq!(
            item(&app, &office, jose, document).await["can_split"],
            json!(false),
            "{what}"
        );
        split(&app, &office, jose, document, &["1", "2"])
            .await
            .assert_invalid_messages(&[("parts", NOT_FOR_THIS)]);
    }
    Ok(())
}

/// The scan is kept, for as long as its papers are: the 30 days of what is
/// not needed never end for it, and the database holds to that too.
#[laravel::test(app = app_with_storage)]
async fn the_scan_is_kept_until_one_of_its_papers_is_deleted(
    app: Application,
) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let _queue = queue::fake();
    let office = office().await?;
    let (a, jose, maria) = (office.pair.a.company, &office.jose, &office.pair.both);
    let document = waiting(&office, jose, "Mail.pdf", 6).await?;
    split(&app, &office, jose, document, &["1-2", "3", "4-6"])
        .await
        .assert_redirect();
    let papers = made(&office, document).await?;
    db::query!(
        "UPDATE documents SET put_aside_at = now() - interval '400 days' WHERE id = {document}"
    )
    .update()
    .await?;
    app.command("uploads:clear").await.assert_successful();
    assert_eq!(trash::clear_put_aside(a).await?, 0);
    assert!(is_there(document).await?);
    let refused = tenancy::within(a, async |tx| {
        db::query!(
            tx,
            "SELECT storage_key FROM purge_trashed_document({document}, false)"
        )
        .select()
        .await
    })
    .await;
    let refused = refused.expect_err("it is kept").to_string();
    assert!(refused.contains("only what is in Trash"), "{refused}");

    // One goes to Trash, and only then for good.
    fixtures::file(a, papers[1], office.contracts).await?;
    support::trash::trash_document(a, papers[1], maria.id).await?;
    assert!(is_there(document).await?);
    let admin = abilities::of(a, maria.id).await?;
    // Whoever may delete it is told that the scan goes too, and of a Document
    // that came by itself nothing of the kind.
    let plain = waiting(&office, jose, "Plain.pdf", 1).await?;
    fixtures::file(a, plain, office.contracts).await?;
    support::trash::trash_document(a, plain, maria.id).await?;
    let told = trash::list(a, maria.id, admin).await?.items;
    assert_eq!(
        told.iter()
            .map(|item| (item.id, item.scan_goes))
            .collect::<HashMap<_, _>>(),
        HashMap::from([(papers[1], true), (plain, false)])
    );
    // Of one that came from it, Version 1 has the scan's pages and no other.
    fixtures::file(a, papers[2], office.contracts).await?;
    let paper = papers[2];
    let first: Option<Ulid> = db::query!("SELECT id FROM versions WHERE document_id = {paper}")
        .scalar()
        .await?;
    let first = first.expect("its Version 1");
    let second = fixtures::version(a, paper, maria.id).await?;
    // One always stays.
    fixtures::version(a, paper, maria.id).await?;
    for version in [first, second] {
        support::trash::trash_version(a, version, maria.id).await?;
    }
    let told = trash::list(a, maria.id, admin).await?.items;
    let of_versions: HashMap<_, _> = told
        .iter()
        .filter(|item| [first, second].contains(&item.id))
        .map(|item| (item.id, item.scan_goes))
        .collect();
    assert_eq!(of_versions, HashMap::from([(first, true), (second, false)]));
    let gone = |paper, category| {
        trash::delete_document(
            reentered_ref(),
            a,
            maria.id,
            admin,
            paper,
            category,
            "Not ours",
        )
    };
    gone(papers[1], Category::Erasure).await?;
    assert!(!is_there(document).await?);
    // The others stay, and still say which pages they were, of which file.
    assert!(is_there(papers[0]).await? && is_there(papers[2]).await?);
    let left: Option<Value> = db::query!(
        "SELECT json_agg(json_build_array(pages, scan_id, deleted, scan_sha256 IS NOT NULL) ORDER BY pages) FROM scan_parts"
    )
    .scalar()
    .await?;
    assert_eq!(
        left,
        Some(json!([
            ["1-2", null, false, true],
            ["4-6", null, false, true]
        ]))
    );
    // Both are for the ledger, so that no restore brings them back, and no
    // name is kept after an erasure.
    let noted: Option<Value> = db::query!(
        "SELECT json_agg(json_build_array(item_id, category) ORDER BY item_id = {document}) FROM deletions_due WHERE company_id = {a}"
    )
    .scalar()
    .await?;
    assert_eq!(
        noted,
        Some(json!([[papers[1], "erasure"], [document, "erasure"]]))
    );
    let entries = by_itself(a, "document.inbox_deleted").await?;
    assert_eq!(entries.len(), 1);
    assert_eq!(
        (entries[0].0, &entries[0].1["why"], &entries[0].1["title"]),
        (document, &json!("split"), &Value::Null)
    );
    let names: Option<i64> =
        db::query!("SELECT count(*) FROM activity_payloads WHERE payload::text LIKE '%Mail.pdf%'")
            .scalar()
            .await?;
    assert_eq!(names, Some(0));
    // Deleting another has nothing more to take along.
    fixtures::file(a, papers[0], office.contracts).await?;
    support::trash::trash_document(a, papers[0], maria.id).await?;
    gone(papers[0], Category::CleanUp).await?;
    let left: Option<i64> = db::query!("SELECT count(*) FROM scan_parts")
        .scalar()
        .await?;
    assert_eq!(left, Some(1));
    Ok(())
}

fn reentered_ref() -> &'static app::reentry::Reentered {
    Box::leak(Box::new(reentered()))
}

/// The pages of a paper can be deleted in other ways too: as a Version of
/// its own, and as something nobody needed.
#[laravel::test]
async fn it_goes_with_a_version_and_with_what_nobody_needed(
    app: Application,
) -> laravel::Result<()> {
    let _queue = queue::fake();
    let office = office().await?;
    let (a, jose, maria) = (office.pair.a.company, &office.jose, &office.pair.both);
    let first = waiting(&office, jose, "First.pdf", 2).await?;
    let second = waiting(&office, jose, "Second.pdf", 2).await?;
    for document in [first, second] {
        split(&app, &office, jose, document, &["1", "2"])
            .await
            .assert_redirect();
    }
    let paper = made(&office, first).await?[0];
    let of_second = made(&office, second).await?;
    fixtures::file(a, paper, office.contracts).await?;
    let newer = fixtures::version(a, paper, jose.id).await?;
    let version: Option<Ulid> =
        db::query!("SELECT id FROM versions WHERE document_id = {paper} AND number = 1")
            .scalar()
            .await?;
    let version = version.expect("Version 1");
    let admin = abilities::of(a, maria.id).await?;
    let delete = async |version| {
        support::trash::trash_version(a, version, maria.id).await?;
        trash::delete_version(
            &reentered(),
            a,
            maria.id,
            admin,
            version,
            Category::CleanUp,
            "Twice",
        )
        .await
    };
    // Another Version of it has none of the scan's pages.
    delete(newer).await?;
    assert!(is_there(first).await?);
    let newest = fixtures::version(a, paper, jose.id).await?;
    delete(version).await?;
    assert!(!is_there(first).await?);
    let left: Option<i64> = db::query!("SELECT count(*) FROM versions WHERE id = {newest}")
        .scalar()
        .await?;
    assert_eq!(left, Some(1));

    let not_needed = of_second[1];
    db::query!(
        "UPDATE documents SET put_aside_at = now() - interval '31 days', put_aside_by = {jose.id}, put_aside_for = 'not_needed'
         WHERE id = {not_needed}"
    )
    .update()
    .await?;
    assert_eq!(trash::clear_put_aside(a).await?, 1);
    assert!(!is_there(second).await?);
    assert!(is_there(of_second[0]).await?);
    Ok(())
}

/// What is on hold stays, and the scan goes the night after its release.
#[laravel::test]
async fn a_scan_on_hold_waits_for_its_release(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let office = office().await?;
    let (a, jose, maria) = (office.pair.a.company, &office.jose, &office.pair.both);
    let document = waiting(&office, jose, "Mail.pdf", 2).await?;
    split(&app, &office, jose, document, &["1", "2"])
        .await
        .assert_redirect();
    let papers = made(&office, document).await?;
    let hold = fixtures::hold(a, "Cruz case", "document", document, maria.id).await?;
    fixtures::file(a, papers[0], office.contracts).await?;
    support::trash::trash_document(a, papers[0], maria.id).await?;
    let admin = abilities::of(a, maria.id).await?;
    trash::delete_document(
        &reentered(),
        a,
        maria.id,
        admin,
        papers[0],
        Category::CleanUp,
        "Twice",
    )
    .await?;
    assert_eq!(trash::clear_put_aside(a).await?, 0);
    assert!(is_there(document).await? && !is_there(papers[0]).await?);
    holds::release(&reentered(), a, maria.id, hold, Some("It is over")).await?;
    assert_eq!(trash::clear_put_aside(a).await?, 1);
    assert!(!is_there(document).await?);
    Ok(())
}

/// Put back, the scan is an item as any other: its papers stay, and are not
/// its own any more. One that was not made yet is not made.
#[laravel::test(app = app_with_storage)]
async fn a_scan_put_back_has_nothing_to_do_with_its_papers(
    app: Application,
) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let _queue = queue::fake();
    let office = office().await?;
    let (a, jose, maria) = (office.pair.a.company, &office.jose, &office.pair.both);
    let document = waiting(&office, jose, "Mail.pdf", 3).await?;
    split(&app, &office, jose, document, &["1", "2"])
        .await
        .assert_redirect();
    let uploads: Vec<Ulid> = papers(document)
        .await?
        .into_iter()
        .map(|paper| paper.0)
        .collect();
    app.post(format!("/inbox/{document}/put-back"))
        .acting_as(jose)
        .with_session(in_a(&office))
        .await
        .assert_redirect();
    assert_eq!(papers(document).await?.len(), 0);
    let (first, second) = (uploads[0], uploads[1]);
    app.job(scan(a, first)).await.assert_succeeded();
    let refused: Option<String> =
        db::query!("SELECT reject_reason FROM uploads WHERE id = {first} AND status = 'rejected'")
            .scalar()
            .await?;
    assert_eq!(refused.as_deref(), Some(GONE));

    // Split once more, it goes with the new papers and not with the old.
    split(&app, &office, jose, document, &["1-2", "3"])
        .await
        .assert_redirect();
    let old = fixtures::document(a, "Old", jose.id).await?;
    fixtures::version(a, old, jose.id).await?;
    db::query!("UPDATE uploads SET status = 'clean', document_id = {old} WHERE id = {second}")
        .update()
        .await?;
    fixtures::file(a, old, office.contracts).await?;
    support::trash::trash_document(a, old, maria.id).await?;
    let admin = abilities::of(a, maria.id).await?;
    trash::delete_document(
        &reentered(),
        a,
        maria.id,
        admin,
        old,
        Category::CleanUp,
        "Twice",
    )
    .await?;
    assert!(is_there(document).await?);
    Ok(())
}

/// A virus that becomes known after someone split the scan and before the
/// worker cut it is not cut into its papers (W16.8, D-257).
#[laravel::test(app = app_with_storage)]
async fn a_scan_with_a_virus_is_not_cut(app: Application) -> laravel::Result<()> {
    if !storage_running() || !tools_ready() {
        return Ok(());
    }
    let _queue = queue::fake();
    let office = office().await?;
    let (a, jose) = (office.pair.a.company, &office.jose);
    let upload = support::arriving::sent(a, jose, "Mail.pdf", &sample("batch.pdf"), None).await?;
    app.job(scan(a, upload)).await.assert_succeeded();
    let (document, version) = of_upload(upload).await?;
    db::query!("INSERT INTO previews (company_id, version_id, pages, ready, cut) VALUES ({a}, {version}, 20, 20, false)")
        .insert()
        .await?;
    split(&app, &office, jose, document, &["1", "2"])
        .await
        .assert_redirect();
    let paper = papers(document).await?[0].0;
    by_hand(format!(
        "INSERT INTO virus_checks (company_id, version_id, checked_at, virus, found_at)
         SELECT company_id, id, now(), 'Eicar', now() FROM versions WHERE document_id = '{document}'"
    ))
    .await?;
    app.job(scan(a, paper)).await.assert_succeeded();
    let refused: Option<String> =
        db::query!("SELECT reject_reason FROM uploads WHERE id = {paper} AND status = 'rejected'")
            .scalar()
            .await?;
    assert_eq!(refused.as_deref(), Some(GONE));
    Ok(())
}

/// A restore from backup brings back neither, in whatever order they are
/// deleted again.
#[laravel::test]
async fn a_restore_brings_back_neither(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let office = office().await?;
    let (a, jose) = (office.pair.a.company, &office.jose);
    for scan_first in [true, false] {
        let document = waiting(&office, jose, "Mail.pdf", 2).await?;
        split(&app, &office, jose, document, &["1", "2"])
            .await
            .assert_redirect();
        let papers = made(&office, document).await?;
        fixtures::file(a, papers[0], office.contracts).await?;
        let mut order = [document, papers[0]];
        let mut expected = [Again::Deleted, Again::Deleted];
        if !scan_first {
            order.reverse();
            // It went with its paper.
            expected[1] = Again::Gone;
        }
        for (item, expected) in order.into_iter().zip(expected) {
            let again = trash::delete_again(a, Item::Document(item), Category::Disposal).await?;
            assert_eq!(again, expected, "{scan_first}");
        }
        assert!(!is_there(document).await? && !is_there(papers[0]).await?);
        assert!(is_there(papers[1]).await?);
    }
    Ok(())
}

#[laravel::test]
async fn nobody_with_view_is_told_it_was_part_of_a_scan(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let office = office().await?;
    let (a, jose) = (office.pair.a.company, &office.jose);
    let document = waiting(&office, jose, "Mail.pdf", 5).await?;
    split(&app, &office, jose, document, &["1-2,4", "5"])
        .await
        .assert_redirect();
    let paper = made(&office, document).await?[0];
    fixtures::file(a, paper, office.contracts).await?;
    let version: Option<Ulid> = db::query!("SELECT id FROM versions WHERE document_id = {paper}")
        .scalar()
        .await?;
    versions::mark_official(a, office.pair.both.id, version.expect("one"), None).await?;
    fixtures::grant_person(a, office.contracts, office.vera.id, "view").await?;
    let page = async |user: &User| {
        app.get(format!("/documents/{paper}"))
            .acting_as(user)
            .with_session(in_a(&office))
            .await
    };
    page(jose)
        .await
        .assert_inertia()
        .equals("versions.all.0.of_scan", "1-2,4");
    let viewed = page(&office.vera).await;
    viewed.assert_ok();
    let said = viewed.text();
    assert!(!said.contains("of_scan") && !said.contains("1-2,4"));
    Ok(())
}

/// What someone outside sent for a request (W12.2): each paper of it still
/// answers that, and they are told of the one file they sent.
#[laravel::test]
async fn the_papers_of_a_scan_from_outside_answer_what_was_asked(
    app: Application,
) -> laravel::Result<()> {
    let _queue = queue::fake();
    let office = office().await?;
    let (a, jose) = (office.pair.a.company, &office.jose);
    let nina = fixtures::user("Nina Uy", "nina@client.test").await?;
    let person = fixtures::outside(a, &nina, office.pair.both.id).await?;
    let contact = fixtures::contact(a, "Ang Realty", None, jose.id).await?;
    let permit = fixtures::preset_type(a, "permit_licence").await?;
    let request = laravel::str::ulid();
    db::query!(
        "INSERT INTO document_requests (company_id, id, contact_id, document_type_id, asked_outside, asked_by)
         VALUES ({a}, {request}, {contact}, {permit}, {person}, {jose.id})"
    )
    .insert()
    .await?;
    let scan = waiting(&office, jose, "Papers.pdf", 4).await?;
    by_hand(format!(
        "UPDATE uploads SET channel = 'portal', sent_from = '{person}' WHERE document_id = '{scan}';
         UPDATE versions SET channel = 'portal', sent_from = '{person}' WHERE document_id = '{scan}';
         INSERT INTO upload_attachments (company_id, upload_id, document_type_id, request_id)
         SELECT company_id, id, '{permit}', '{request}' FROM uploads WHERE document_id = '{scan}'"
    ))
    .await?;
    split(&app, &office, jose, scan, &["1-2", "3-4"])
        .await
        .assert_redirect();
    let papers = made(&office, scan).await?;
    for paper in &papers {
        let answers = &item(&app, &office, jose, *paper).await["answers"];
        assert_eq!(answers["from"], "Nina Uy");
        assert_eq!(answers["record"], json!(contact));
    }

    // They sent one file, and the papers of it take none of what they may send.
    let home = app.get(format!("/portal/{a}")).acting_as(&nina).await;
    home.assert_inertia()
        .has_count("sent", 1)
        .equals("sent.0.filename", "Papers.pdf")
        .has_count("requests", 1);

    app.post(format!("/inbox/{}/file", papers[0]))
        .acting_as(jose)
        .with_session(in_a(&office))
        .json(json!({ "document_type": permit, "file_as": "draft", "title": "Permit 2027", "folder": office.contracts }))
        .await
        .assert_redirect();
    let filled =
        db::query!("SELECT state, document_id FROM document_requests WHERE id = {request}")
            .select_as::<(String, Option<Ulid>)>()
            .await?;
    assert_eq!(filled, [("filled".to_owned(), Some(papers[0]))]);
    Ok(())
}
