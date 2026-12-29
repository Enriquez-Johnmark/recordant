//! W7.4 (D-084, D-100, D-199): every permanent delete is kept in a ledger
//! outside the database, and after a restore from backup `restore:finish`
//! deletes it again, says in each company's Activity log that there was a
//! restore and what it lost, and has the nightly check accept that gap and
//! no other.
//!
//! A restore is a part of the test's transaction that is rolled back: the
//! database is as it was before, and the storage keeps what it was given.

mod support;

use std::collections::BTreeSet;

use app::activity::{self, Reader};
use app::disposals::{self, Chosen};
use app::jobs::RemoveFiles;
use app::ledger::{self, Deleted, Item};
use app::mail::Alert;
use app::storage::Storage;
use app::testing::{fixtures, reentered};
use app::trash::{self, Again, Category};
use app::{abilities, chain, comments, contacts, digests, facts, personal_data};
use aws_sdk_s3::types::ChecksumAlgorithm;
use laravel::db;
use laravel::mail;
use laravel::queue;
use laravel::str::Ulid;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use proptest::collection::vec;
use proptest::prelude::any;
use proptest::sample::Index;
use serde_json::{Value, json};
use support::cases::{ensure, hold, refused as was_refused};
use support::folders::{Office, office};
use support::security::rows;
use support::storage::{ENDPOINT, storage_running};
use support::trash::{filed, lease, trash_document, trash_version};

const WHY: &str = "It was deleted before, and a restore from backup had brought it back.";

fn with(bucket: &'static str) -> Application {
    app::testing::configure()
        .with_envs([
            ("STORAGE_ENDPOINT", ENDPOINT),
            ("DIGESTS_ACCESS_KEY_ID", "dev-web-digests"),
            ("DIGESTS_SECRET_ACCESS_KEY", "dev-web-digests"),
            ("LEDGER_BUCKET", bucket),
            ("LEDGER_ACCESS_KEY_ID", "dev-web-ledger"),
            ("LEDGER_SECRET_ACCESS_KEY", "dev-web-ledger"),
            ("ALERTS_TO", "ops@recordant.test"),
        ])
        .create()
}

/// The web server, whose scheduler keeps the ledger.
fn web() -> Application {
    with("recordant-ledger")
}

/// The same, while the storage refuses.
fn refused() -> Application {
    with("recordant-security")
}

fn storage() -> Storage {
    laravel::config().section::<Storage>().clone()
}

/// Do `what`, and then restore the database to how it was before.
async fn then_restore(what: impl AsyncFnOnce() -> laravel::Result<()>) {
    let undone = db::transaction(async |_tx| {
        what().await?;
        Err::<(), _>(laravel::Error::msg("the restore"))
    })
    .await;
    let why = undone.expect_err("rolled back").to_string();
    assert!(why.contains("the restore"), "{why}");
}

/// Delete `item` permanently, as the admin who works for both.
async fn delete(office: &Office, item: Item, category: Category) -> laravel::Result<()> {
    let (a, admin) = (office.pair.a.company, office.pair.both.id);
    let held = abilities::of(a, admin).await?;
    let (proof, why) = (reentered(), "They asked");
    match item {
        Item::Document(id) => {
            trash_document(a, id, admin).await?;
            trash::delete_document(&proof, a, admin, held, id, category, why).await
        }
        Item::Version(id) => {
            trash_version(a, id, admin).await?;
            trash::delete_version(&proof, a, admin, held, id, category, why).await
        }
        Item::Contact(id) => {
            contacts::set_deleted(a, admin, id, true).await?;
            personal_data::erase_contact(&proof, a, admin, id).await
        }
        Item::Entry(id) => {
            let (user, abilities) = (admin, held);
            let reader = Reader { user, abilities };
            personal_data::erase_details(&proof, a, reader, &[id]).await?;
            Ok(())
        }
        Item::Fact(id) => {
            let (user, abilities) = (admin, held);
            facts::erase(&proof, a, Reader { user, abilities }, id).await
        }
        Item::Comment(id) => {
            let (document, ..) = lease(office);
            comments::delete(a, admin, document, id).await
        }
        Item::Company(_) => unreachable!("tests/leaving.rs has whole companies"),
    }
}

async fn is_there(document: Ulid) -> laravel::Result<bool> {
    let versions: Option<i64> =
        db::query!("SELECT count(*) FROM versions WHERE document_id = {document}")
            .scalar()
            .await?;
    Ok(versions > Some(0))
}

async fn ledger_of(company: Ulid) -> laravel::Result<Vec<Deleted>> {
    ledger::since(&storage(), company, Timestamp::UNIX_EPOCH).await
}

/// A moment just before now, for the backup.
fn a_moment_ago() -> String {
    let now = laravel::now().timestamp().as_second();
    Timestamp::from_second(now - 1).expect("a time").to_string()
}

/// The actions and payloads of the entries about a restore, oldest first.
async fn restored(company: Ulid) -> laravel::Result<Vec<(String, Value)>> {
    db::query!(
        "SELECT l.action, p.payload::text AS payload
         FROM activity_log l
         JOIN activity_payloads p ON p.company_id = l.company_id AND p.entry_id = l.id
         JOIN activity_chain c ON c.company_id = l.company_id AND c.entry_id = l.id
         WHERE l.company_id = {company}
           AND (l.action LIKE '%.permanently_deleted' OR l.action = 'company.restored_from_backup')
         ORDER BY c.position"
    )
    .select()
    .await?
    .iter()
    .map(|row| {
        let payload: String = row.try_get("payload")?;
        Ok((row.try_get("action")?, serde_json::from_str(&payload)?))
    })
    .collect()
}

/// W11.3: what a disposal deleted is deleted again, and a disposal that
/// waited when the backup was made deletes nothing more.
#[laravel::test(app = web)]
async fn what_was_disposed_of_is_not_brought_back(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let _queue = queue::fake();
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, office.pair.both.id);
    let old = filed(a, office.contracts, "Lease 2009", maria).await?;
    let stays = filed(a, office.contracts, "Lease 2026", maria).await?;
    db::query!("UPDATE documents SET document_date = '2009-01-05' WHERE id = {old}")
        .update()
        .await?;
    db::query!(
        "UPDATE document_types SET keep_years = 5, keep_from = 'document_date', keep_source = 'Our adviser'
         WHERE company_id = {a} AND id = (SELECT document_type_id FROM documents WHERE id = {old})"
    )
    .update()
    .await?;
    let chosen = Chosen {
        documents: vec![old.to_string()],
        longest: false,
    };
    let disposal = disposals::prepare(a, maria, &chosen).await?;
    let backup = a_moment_ago();

    then_restore(async || {
        let did = disposals::approve(&reentered(), a, maria, disposal).await?;
        assert_eq!((did.deleted, did.left), (1, 0));
        assert_eq!(ledger::copy_outside(&storage()).await?, 1);
        Ok(())
    })
    .await;
    assert!(is_there(old).await?, "the restore brought it back");
    let wrote = ledger_of(a).await?;
    let wrote: Vec<_> = wrote.iter().map(|d| (d.item, d.category)).collect();
    assert_eq!(wrote, [(Item::Document(old), Category::Disposal)]);

    app.command(&format!("restore:finish {backup} \"A disk failed\""))
        .await
        .assert_successful();
    assert!(!is_there(old).await?);
    assert!(is_there(stays).await?);
    // It waits again, with nothing in it that can go.
    let shown = disposals::show(a, maria, disposal).await?;
    assert_eq!(shown.lines.len(), 1);
    assert_eq!(
        (&shown.lines[0].title, &shown.lines[0].allowed),
        (&None, &None)
    );
    assert!(!shown.may_approve);
    disposals::cancel(a, maria, disposal).await?;
    Ok(())
}

/// The first criterion: a Document erased after the backup is erased again,
/// before anyone could open it, with everything of it. What was not deleted
/// stays, and the look-alike company keeps all it has.
#[laravel::test(app = web)]
async fn what_was_erased_after_the_backup_is_erased_again(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let queue = queue::fake();
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, office.pair.both.id);
    let erased = filed(a, office.contracts, "Ana Reyes, resignation", maria).await?;
    let tidied = filed(a, office.contracts, "Twice the same", maria).await?;
    let ours = filed(a, office.contracts, "Not to be deleted", maria).await?;
    let stays = filed(a, office.contracts, "Lease 2026", maria).await?;
    let (lease, official, draft) = lease(&office);
    // A share link that may have been ended since (W12.1).
    let shared = fixtures::share_link(a, official, "Atty. Reyes", maria).await?;
    // And one through which someone sent files since (W12.3).
    fixtures::upload_link(a, "Ana Reyes", maria).await?;
    let backup = a_moment_ago();

    then_restore(async || {
        delete(&office, Item::Document(erased), Category::Erasure).await?;
        delete(&office, Item::Document(tidied), Category::CleanUp).await?;
        delete(&office, Item::Document(ours), Category::CleanUp).await?;
        delete(&office, Item::Version(draft), Category::Disposal).await?;
        assert_eq!(ledger::copy_outside(&storage()).await?, 4);
        assert_eq!(ledger::copy_outside(&storage()).await?, 0);
        Ok(())
    })
    .await;
    assert!(is_there(erased).await?, "the restore brought it back");
    let wrote = ledger_of(a).await?;
    let mut items: Vec<_> = wrote.iter().map(|d| (d.item, d.category)).collect();
    items.sort_by_key(|(item, _)| item.parts());
    let mut expected = [
        (Item::Document(erased), Category::Erasure),
        (Item::Document(tidied), Category::CleanUp),
        (Item::Document(ours), Category::CleanUp),
        (Item::Version(draft), Category::Disposal),
    ];
    expected.sort_by_key(|(item, _)| item.parts());
    assert_eq!(items, expected);
    assert_eq!(ledger_of(office.pair.b.company).await?, []);

    app.command(&format!(
        "restore:finish {backup} \"A disk failed\" --leave={ours}"
    ))
    .await
    .assert_successful()
    .assert_output_contains(
        "3 items deleted again; 0 entries of its Activity log known to be lost; 1 share link and 1 upload link ended; 0 people outside the company shut out.",
    )
    .assert_error_output_contains("Every company is finished.");
    assert!(!is_there(erased).await?);
    assert!(!is_there(tidied).await?);
    for there in [ours, stays, lease] {
        assert!(is_there(there).await?);
    }

    let told = restored(a).await?;
    let (first, deleted) = told.split_first().expect("entries");
    assert_eq!(first.0, "company.restored_from_backup");
    assert_eq!(first.1["to"], json!(backup));
    assert_eq!(first.1["reason"], "A disk failed");
    assert_eq!(deleted.len(), 3);
    let of = |category: &str| {
        let mut found = deleted.iter().filter(|(_, p)| p["category"] == category);
        found.next().expect("an entry").1.clone()
    };
    assert_eq!(of("erasure")["title"], Value::Null, "no name of it is kept");
    assert_eq!(of("erasure")["reason"], WHY);
    assert_eq!(of("clean_up")["title"], "Twice the same");
    assert_eq!(of("disposal")["number"], 2);
    // Read by the same people as the first delete.
    let read = async |person: i64| -> laravel::Result<usize> {
        let held = abilities::of(a, person).await?;
        let entries = activity::entries(a, person, held, 100).await?;
        Ok(entries
            .iter()
            .filter(|entry| entry.action.ends_with(".permanently_deleted"))
            .count())
    };
    assert_eq!((read(maria).await?, read(office.jose.id).await?), (3, 0));

    // The files go again too, and no copy of what was erased or disposed of.
    queue.assert_pushed_where::<RemoveFiles>(|job| job.company_id == a && !job.every_copy);
    queue.assert_pushed_where::<RemoveFiles>(|job| {
        job.company_id == a && job.every_copy && job.erased_document == Some(erased)
    });
    queue.assert_pushed_where::<RemoveFiles>(|job| {
        job.company_id == a && job.every_copy && job.erased_document.is_none()
    });

    // The share link is ended, and the log says so once.
    let links = async || -> laravel::Result<Option<i64>> {
        db::query!(
            "SELECT count(*) FROM share_links k, activity_log l
             WHERE k.id = {shared} AND k.ended_at IS NOT NULL AND k.ended_by IS NULL
               AND l.company_id = {a} AND l.action = 'company.share_links_ended'"
        )
        .scalar()
        .await
    };
    assert_eq!(links().await?, Some(1));

    // Once more finds nothing to do, and says nothing twice.
    app.command(&format!(
        "restore:finish {backup} \"A disk failed\" --leave={ours}"
    ))
    .await
    .assert_successful()
    .assert_output_contains(" 0 items deleted again");
    assert_eq!(restored(a).await?.len(), told.len());
    assert_eq!(links().await?, Some(1));
    let finished = rows().await?;
    let finished = finished.iter().filter(|r| r.event == "restore.finished");
    assert_eq!(finished.filter(|r| r.company == Some(a)).count(), 2);
    Ok(())
}

/// W11.4: a Contact, a Fact (W14.12), a comment (W10.6) and the details of an
/// entry that were erased after the backup are erased again, once, and a Contact nobody erased stays.
#[laravel::test(app = web)]
async fn a_person_erased_after_the_backup_is_erased_again(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let _queue = queue::fake();
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, office.pair.both.id);
    let by = (maria, abilities::of(a, maria).await?);
    let sent = |name| contacts::Sent {
        name: Some(name),
        kind: Some(contacts::Kind::Person),
        ..Default::default()
    };
    let ana = contacts::add(a, by, &sent("Ana Reyes"), true).await?;
    let ben = contacts::add(a, by, &sent("Ben Cruz"), true).await?;
    let entry: Option<Ulid> = db::query!(
        "SELECT id FROM activity_log WHERE action = 'contact.added' AND subject_id = {ben}"
    )
    .scalar()
    .await?;
    let entry = entry.expect("an entry");
    let (lease, ..) = lease(&office);
    let fact = fixtures::fact(a, lease, ben, "Ana Reyes", maria).await?;
    let comment = fixtures::comment(a, lease, "Ask Ana Reyes", maria).await?;
    let backup = a_moment_ago();
    then_restore(async || {
        delete(&office, Item::Comment(comment), Category::Erasure).await?;
        delete(&office, Item::Contact(ana), Category::Erasure).await?;
        delete(&office, Item::Entry(entry), Category::Erasure).await?;
        delete(&office, Item::Fact(fact), Category::Erasure).await?;
        assert_eq!(ledger::copy_outside(&storage()).await?, 4);
        Ok(())
    })
    .await;

    // Who it still names: in the Contacts, and in the Facts and the log.
    let named = async || -> laravel::Result<(Vec<String>, i64)> {
        let names =
            db::query!("SELECT name FROM contacts WHERE id IN ({ana}, {ben}) ORDER BY name")
                .select_as::<(String,)>()
                .await?;
        let entries: Option<i64> = db::query!(
            "SELECT count(*) FROM activity_payloads
             WHERE company_id = {a} AND (payload::text LIKE '%Ana Reyes%' OR payload::text LIKE '%Ben Cruz%')"
        )
        .scalar()
        .await?;
        let names = names.into_iter().map(|(name,)| name).collect();
        Ok((names, entries.unwrap_or_default()))
    };
    let said = async || -> laravel::Result<Option<String>> {
        db::query!("SELECT text_value FROM facts WHERE id = {fact}")
            .scalar()
            .await
            .map(Option::flatten)
    };
    let commented = async || -> laravel::Result<Option<String>> {
        db::query!("SELECT body FROM comments WHERE id = {comment}")
            .scalar()
            .await
            .map(Option::flatten)
    };
    assert_eq!(said().await?.as_deref(), Some("Ana Reyes"));
    assert_eq!(commented().await?.as_deref(), Some("Ask Ana Reyes"));
    let names = |names: [&str; 2]| names.map(str::to_owned).to_vec();
    assert_eq!(named().await?, (names(["Ana Reyes", "Ben Cruz"]), 2));
    for again in [4, 0] {
        app.command(&format!("restore:finish {backup} \"A disk failed\""))
            .await
            .assert_successful()
            .assert_output_contains(&format!(" {again} items deleted again"));
        assert_eq!(named().await?, (names(["Ben Cruz", "Erased Contact"]), 0));
        assert_eq!(said().await?, None);
        assert_eq!(commented().await?, None);
    }
    let checked = chain::check(a, &BTreeSet::new()).await?;
    assert!(checked.broken.is_none(), "{:?}", checked.broken);
    let by: Option<i64> = db::query!(
        "SELECT count(*) FROM activity_log WHERE company_id = {a} AND actor_id IS NULL
           AND action IN ('contact.erased', 'activity.details_erased', 'document.comment_deleted')"
    )
    .scalar()
    .await?;
    assert_eq!(by, Some(4), "nobody of the company did it");
    Ok(())
}

/// What the company holds of all that can be deleted for good: what is
/// there, and what it says. Whether something is in Trash is left out: that
/// is no delete, and a restore may bring it back.
async fn holds(company: Ulid, before: &[Ulid]) -> laravel::Result<Vec<String>> {
    let all: Option<String> = db::query!(
        "SELECT json_build_array(
            (SELECT string_agg(title, ', ' ORDER BY id) FROM documents WHERE company_id = {company}),
            (SELECT string_agg(v.document_id || ' ' || v.number || ' ' || s.state, ', ' ORDER BY v.id)
             FROM versions v JOIN version_states s ON s.version_id = v.id WHERE v.company_id = {company}),
            (SELECT string_agg(name, ', ' ORDER BY id) FROM contacts WHERE company_id = {company}),
            (SELECT string_agg(id || ' ' || coalesce(text_value, '-'), ', ' ORDER BY id)
             FROM facts WHERE company_id = {company}),
            (SELECT string_agg(id || ' ' || coalesce(body, '-'), ', ' ORDER BY id)
             FROM comments WHERE company_id = {company}),
            (SELECT string_agg(entry_id || ' ' || coalesce(payload::text, '-'), ', ' ORDER BY entry_id)
             FROM activity_payloads WHERE company_id = {company} AND entry_id IN ({...before}))
         )::text"
    )
    .scalar()
    .await?;
    let all: Vec<Option<String>> = serde_json::from_str(&all.expect("a list"))?;
    Ok(all.into_iter().map(Option::unwrap_or_default).collect())
}

/// Delete `deletes` after a backup, restore it, and compare with what was
/// there before the restore.
async fn restored_is_the_same(
    app: &Application,
    deletes: &[(Index, Index)],
) -> laravel::Result<()> {
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, office.pair.both.id);
    let by = (maria, abilities::of(a, maria).await?);
    let (lease, _, draft) = lease(&office);
    let deed = filed(a, office.contracts, "Deed of sale", maria).await?;
    let mut items = vec![
        Item::Document(lease),
        Item::Document(deed),
        Item::Version(draft),
        Item::Comment(fixtures::comment(a, lease, "Ask Ana", maria).await?),
        Item::Comment(fixtures::comment(a, deed, "Ask Ben", maria).await?),
    ];
    for name in ["Ana Reyes", "Ben Cruz"] {
        let sent = contacts::Sent {
            name: Some(name),
            kind: Some(contacts::Kind::Person),
            ..Default::default()
        };
        let contact = contacts::add(a, by, &sent, true).await?;
        items.push(Item::Contact(contact));
        let fact = fixtures::fact(a, lease, contact, name, maria).await?;
        items.push(Item::Fact(fact));
    }
    let entries: Vec<(Ulid,)> =
        db::query!("SELECT id FROM activity_log WHERE company_id = {a} ORDER BY id")
            .select_as()
            .await?;
    let entries: Vec<Ulid> = entries.into_iter().map(|(id,)| id).collect();
    // Two are enough, or most of what is deleted would be entries.
    items.extend(entries.iter().rev().take(2).copied().map(Item::Entry));
    let backup = a_moment_ago();

    let mut without = Vec::new();
    then_restore(async || {
        for (item, category) in deletes {
            let category = Category::ALL[category.index(Category::ALL.len())];
            let item = items[item.index(items.len())];
            // What is gone already is refused.
            was_refused(delete(&office, item, category).await)?;
        }
        ledger::copy_outside(&storage()).await?;
        without = holds(a, &entries).await?;
        Ok(())
    })
    .await;
    app.command(&format!("restore:finish {backup} \"A disk failed\""))
        .await
        .assert_successful();
    let with = holds(a, &entries).await?;
    ensure(with == without, || {
        format!("{with:#?}\nis not\n{without:#?}")
    })
}

/// Q4: whatever was deleted for good since the backup, and in whatever
/// order, a restore leaves the same as no restore.
#[laravel::test(app = web)]
async fn a_restore_leaves_what_no_restore_would_have(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let _queue = queue::fake();
    let deletes = vec((any::<Index>(), any::<Index>()), 4..12);
    // A company of its own for each, since its ledger stays in the storage.
    // Those before it stay too, under other names and as companies that
    // left: the command runs outside any transaction, so none can be undone.
    hold(8, deletes, async |deletes| {
        let held = restored_is_the_same(&app, deletes).await;
        db::query!("UPDATE users SET email = id || '@before.test'")
            .update()
            .await?;
        db::query!(
            "UPDATE companies SET slug = lower(id), status = 'suspended', suspended_at = now(), leaving_at = now(),
                                  deleted_at = now(), deleted_counts = '{{}}'"
        )
        .update()
        .await?;
        held
    })
    .await;
    Ok(())
}

/// The second criterion: the log shows the gap, and the nightly check
/// accepts it, and nothing that someone changes afterwards.
#[laravel::test(app = web)]
async fn the_log_shows_the_gap(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let _queue = queue::fake();
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, office.pair.both.id);
    let count = async || -> laravel::Result<i64> {
        let count: Option<i64> =
            db::query!("SELECT count(*) FROM activity_chain WHERE company_id = {a}")
                .scalar()
                .await?;
        Ok(count.unwrap_or_default())
    };
    let one = filed(a, office.contracts, "One", maria).await?;
    delete(&office, Item::Document(one), Category::CleanUp).await?;
    app.command("activity:verify --keep")
        .await
        .assert_successful();
    let (before, backup) = (count().await?, a_moment_ago());

    let mut lost = Vec::new();
    for title in ["Two", "Three"] {
        lost.push(filed(a, office.contracts, title, maria).await?);
    }
    then_restore(async || {
        for document in &lost {
            delete(&office, Item::Document(*document), Category::CleanUp).await?;
        }
        let now = chain::check(a, &BTreeSet::new()).await?.now();
        let before = digests::of(&storage(), a).await?;
        digests::keep(&storage(), None, a, (&before, &now.expect("whole"))).await?;
        Ok(())
    })
    .await;
    assert_eq!(count().await?, before);
    let mail = mail::fake();
    // Until it is said that this was a restore, it is trouble.
    app.command(&format!("activity:verify {a}"))
        .await
        .assert_exit_code(1)
        .assert_error_output_contains("BROKEN");

    app.command(&format!("restore:finish {backup} \"A disk failed\""))
        .await
        .assert_successful()
        .assert_output_contains(
            "2 entries of its Activity log known to be lost; 0 share links and 0 upload links ended; 0 people outside the company shut out.",
        );
    let told = restored(a).await?;
    let (action, says) = told.last().expect("an entry");
    assert_eq!(action, "company.restored_from_backup");
    assert_eq!(
        (&says["entries"], &says["lost"]),
        (&json!(before), &json!(2))
    );
    assert_eq!(count().await?, before + 1);

    // Also once the log is longer than what was lost.
    for document in &lost {
        delete(&office, Item::Document(*document), Category::CleanUp).await?;
    }
    app.command("activity:verify --keep")
        .await
        .assert_successful()
        .assert_output_contains("1 digest is of entries that went with a restore from backup.");
    mail.assert_queued_times::<Alert>(0);
    let kept = digests::of(&storage(), a).await?;
    assert_eq!((kept.kept.len(), kept.lost.len()), (3, 1));

    // It excuses that gap alone: what is cut off now shows.
    db::transaction(async |tx| {
        tx.query(
            "SET LOCAL session_replication_role = replica;
             DELETE FROM activity_chain c USING (
                 SELECT company_id, max(position) AS last FROM activity_chain GROUP BY 1) m
             WHERE c.company_id = m.company_id AND c.position = m.last;
             SET LOCAL session_replication_role = origin",
        )
        .unprepared()
        .await
        .map(|_| ())
    })
    .await?;
    app.command(&format!("activity:verify {a}"))
        .await
        .assert_exit_code(1);
    // Nor does the command itself accept a log that was changed.
    app.command(&format!("restore:finish {backup} \"Again\""))
        .await
        .assert_exit_code(1)
        .assert_error_output_contains("its Activity log is not as it was, apart from the restore")
        .assert_error_output_contains("Let nobody sign in yet.");
    Ok(())
}

/// What cannot go as it is now is left for a person and named; the rest
/// goes. What was deleted long before the backup is not looked for.
#[laravel::test(app = web)]
async fn what_cannot_go_is_named(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let _queue = queue::fake();
    let office = office().await?;
    let (a, admin) = (office.pair.a.company, office.pair.both.id);
    let (_, official, _) = lease(&office);
    let inbox = office.pair.a.documents[0];
    let there = trash::delete_again(a, Item::Version(official), Category::Disposal).await?;
    assert_eq!(there, Again::Stays, "the Official Version");
    let there = trash::delete_again(a, Item::Document(inbox), Category::Disposal).await?;
    assert_eq!(there, Again::Stays, "an Inbox item");
    // The other company's, by its own id.
    for item in [
        Item::Document(office.pair.b.documents[0]),
        Item::Version(office.pair.b.versions[0]),
    ] {
        let there = trash::delete_again(a, item, Category::Disposal).await?;
        assert_eq!(there, Again::Gone);
    }
    // In Trash already, at the backup.
    let in_trash = filed(a, office.contracts, "In Trash", admin).await?;
    trash_document(a, in_trash, admin).await?;
    let there = trash::delete_again(a, Item::Document(in_trash), Category::CleanUp).await?;
    assert_eq!(there, Again::Deleted);

    let only = filed(a, office.contracts, "One Version", admin).await?;
    let version: Option<Ulid> = db::query!("SELECT id FROM versions WHERE document_id = {only}")
        .scalar()
        .await?;
    let version = version.expect("a Version");
    then_restore(async || {
        db::transaction(async |tx| {
            ledger::note(tx, a, Item::Version(version), Category::Erasure).await
        })
        .await?;
        // This one, and the one deleted again above.
        assert_eq!(ledger::copy_outside(&storage()).await?, 2);
        Ok(())
    })
    .await;
    app.command(&format!(
        "restore:finish {} \"A disk failed\"",
        a_moment_ago()
    ))
    .await
    .assert_exit_code(1)
    .assert_error_output_contains(&format!(
        "The version {version} was deleted and is there again."
    ))
    .assert_error_output_contains("1 of 2 companies not finished. Let nobody sign in yet.");
    assert!(is_there(only).await?);

    app.travel(2.hours());
    app.command(&format!("restore:finish {} \"Another\"", a_moment_ago()))
        .await
        .assert_successful();
    Ok(())
}

/// Something in the ledger that is not an entry of ours may stand for a
/// delete nobody can read, so that company is not finished. Others are.
#[laravel::test(app = web)]
async fn what_cannot_be_read_in_the_ledger_is_named(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let office = office().await?;
    let (a, b) = (office.pair.a.company, office.pair.b.company);
    let storage = storage();
    let name = format!("{a}/notes.json");
    storage
        .ledger()?
        .put_object()
        .bucket(&storage.ledger_bucket)
        .key(&name)
        .checksum_algorithm(ChecksumAlgorithm::Sha256)
        .body(b"{}".to_vec().into())
        .send()
        .await
        .expect("the ledger's key adds");
    app.command(&format!(
        "restore:finish {} \"A disk failed\"",
        a_moment_ago()
    ))
    .await
    .assert_exit_code(1)
    .assert_error_output_contains(&format!(
        "({a}): NOT FINISHED: {name} is in the ledger and is not one of ours"
    ))
    .assert_output_contains(&format!("({b}): 0 items deleted again"));
    Ok(())
}

/// Nothing is done for a time that is not one, or without a reason.
#[laravel::test(app = web)]
async fn it_asks_for_a_time_and_a_reason(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let tomorrow = laravel::now().timestamp().as_second() + 86400;
    let tomorrow = Timestamp::from_second(tomorrow)?.to_string();
    for (backup, reason, says) in [
        (
            "yesterday",
            "A disk failed",
            "Give the moment of the backup",
        ),
        (
            "2026-12-27T10:00:00",
            "A disk failed",
            "Give the moment of the backup",
        ),
        (&tomorrow, "A disk failed", "Give the moment of the backup"),
        (
            "2026-12-27T10:00:00+08:00",
            " ",
            "Say why there was a restore",
        ),
    ] {
        app.command(&format!("restore:finish {backup} \"{reason}\""))
            .await
            .assert_exit_code(1)
            .assert_error_output_contains(says);
    }
    assert_eq!(restored(office.pair.a.company).await?, []);
    Ok(())
}

/// The database deletes nothing for good that is not on its way to the
/// ledger, whoever asks; and the app cannot read what waits or remove it.
#[laravel::test]
async fn nothing_goes_without_its_entry(_app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, admin) = (office.pair.a.company, office.pair.both.id);
    let document = filed(a, office.contracts, "Lease 2026", admin).await?;
    trash_document(a, document, admin).await?;
    let purge = async || {
        app::tenancy::within(a, async |tx| {
            db::query!(tx, "SELECT purge_trashed_document({document}, false)")
                .statement()
                .await
        })
        .await
    };
    let error = format!("{:#}", purge().await.expect_err("refused"));
    assert!(
        error.contains("a permanent delete is kept outside the database too"),
        "{error}"
    );
    let note = async |company: Ulid, item: Ulid| {
        app::tenancy::within(a, async |tx| {
            ledger::note(tx, company, Item::Document(item), Category::CleanUp).await
        })
        .await
    };
    // Another's entry does not count, and none can be added for another.
    note(a, office.pair.a.documents[1]).await?;
    assert!(purge().await.is_err());
    let error = format!(
        "{:#}",
        note(office.pair.b.company, document)
            .await
            .expect_err("refused")
    );
    assert!(error.contains("row-level security"), "{error}");
    note(a, document).await?;
    purge().await?;

    for sql in [
        "SELECT count(*) FROM deletions_due",
        "DELETE FROM deletions_due",
        "UPDATE deletions_due SET category = 'clean_up'",
        "INSERT INTO deletions_due (company_id, id, kind, item_id, category, deleted_at)
         SELECT app_company_id(), new_ulid(), 'document', new_ulid(), 'clean_up', now() - interval '1 year'",
    ] {
        let tried = app::tenancy::within(a, async |tx| tx.query(sql).unprepared().await).await;
        let error = format!("{:#}", tried.map(|_| ()).expect_err(sql));
        assert!(error.contains("permission denied for table deletions_due"), "{sql}: {error}");
    }
    Ok(())
}

/// While the storage refuses, each waits, and we are told once after fifteen
/// minutes and once when it is over.
#[laravel::test(app = refused)]
async fn what_cannot_be_kept_waits_and_is_told(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let _queue = queue::fake();
    let office = office().await?;
    let (_, _, draft) = lease(&office);
    delete(&office, Item::Version(draft), Category::CleanUp).await?;
    let now = laravel::now().timestamp().as_second();
    db::query!("UPDATE deletions_due SET deleted_at = to_timestamp({now})")
        .update()
        .await?;
    let mail = mail::fake();
    let run = async || {
        app.command("ledger:copy")
            .await
            .assert_exit_code(1)
            .assert_error_output_contains("The ledger is not up to date: ");
    };
    run().await;
    mail.assert_queued_times::<Alert>(0);
    app.travel(16.minutes());
    run().await;
    run().await;
    mail.assert_queued_times::<Alert>(1);
    mail.assert_queued_where::<Alert>(|email| {
        email.has_to("ops@recordant.test")
            && email.mailable().subject
                == "Permanent deletes are not being kept outside the database"
    });

    let mut storage = storage();
    storage.ledger_bucket = "recordant-ledger".to_owned();
    assert_eq!(ledger::copy_outside(&storage).await?, 1);
    app.command("ledger:copy").await.assert_successful();
    mail.assert_queued_times::<Alert>(2);
    app.command("schedule:list")
        .await
        .assert_output_contains("ledger:copy");
    Ok(())
}
