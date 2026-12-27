//! W5.1 (D-161): the Activity log's hash chain. The database links every
//! entry as its transaction ends; `chain::check` works each fingerprint out
//! again on its own. Someone with full access to the database changes one
//! thing at a time here, every column of an entry, its payload and its link
//! included, and the check stops at that very entry. An erasure breaks
//! nothing, two look-alike companies' chains are apart, and an entry without
//! its link cannot be committed.

mod support;

use std::collections::BTreeSet;

use app::activity::{self, Access, Event, Origin};
use app::chain::{self, Break, Broken, Checked};
use app::ledger::{self, Item};
use app::tenancy;
use app::testing::fixtures;
use app::testing::look_alike::{self, Pair};
use laravel::db;
use laravel::str::{self, Ulid};
use laravel::testing::prelude::*;
use support::security::rows;

/// Company A of the pair with six entries: a Folder renamed, a Document
/// moved, one of its Versions withdrawn, a filter saved (no payload), the
/// Version downloaded, and the Folder renamed again.
struct Chain {
    pair: Pair,
    document: Ulid,
    version: Ulid,
    entries: Vec<Ulid>,
}

async fn renamed(company: Ulid, by: i64, folder: Ulid, new: &str) -> laravel::Result<()> {
    tenancy::within(company, async |tx| {
        let old = "Old, 3:name";
        activity::record(
            tx,
            company,
            Some(by),
            &Event::FolderRenamed { folder, old, new },
        )
        .await
    })
    .await
}

async fn chain() -> laravel::Result<Chain> {
    let pair = look_alike::create().await?;
    let (a, by) = (pair.a.company, pair.both.id);
    let (general, contracts) = (pair.a.folders[0], pair.a.folders[1]);
    let document = *pair.a.documents.last().expect("the Lease");
    let version = pair.a.versions[pair.a.versions.len() - 2];
    renamed(a, by, contracts, "Kontrata, niño").await?;
    tenancy::within(a, async |tx| {
        let moved = Event::DocumentMoved {
            document,
            from: general,
            to: contracts,
        };
        activity::record(tx, a, Some(by), &moved).await?;
        let withdrawn = Event::VersionWithdrawn {
            version,
            number: 1,
            reason: "Signed by mistake",
            note: None,
        };
        activity::record(tx, a, Some(by), &withdrawn).await?;
        let filter = pair.a.filters[0];
        activity::record(tx, a, None, &Event::FilterSaved { filter }).await
    })
    .await?;
    let origin = Origin::new(
        "203.0.113.7".parse().expect("an address"),
        "Firefox, 5:on Windows",
    );
    let _receipt = activity::record_access(a, by, Access::Viewed, document, 1, &origin).await?;
    renamed(a, by, contracts, "Contracts").await?;
    let entries = links(a).await?.into_iter().map(|link| link.entry).collect();
    Ok(Chain {
        pair,
        document,
        version,
        entries,
    })
}

struct Linked {
    position: i64,
    entry: Ulid,
    action: String,
    document: Option<Ulid>,
    document_previous: Option<String>,
    hash: String,
}

async fn links(company: Ulid) -> laravel::Result<Vec<Linked>> {
    db::query!(
        "SELECT c.position, c.entry_id, l.action, c.document_id, c.document_previous, c.hash
         FROM activity_chain c JOIN activity_log l ON l.company_id = c.company_id AND l.id = c.entry_id
         WHERE c.company_id = {company} ORDER BY c.position"
    )
    .select()
    .await?
    .iter()
    .map(|row| {
        Ok(Linked {
            position: row.try_get("position")?,
            entry: row.try_get("entry_id")?,
            action: row.try_get("action")?,
            document: row.try_get("document_id")?,
            document_previous: row.try_get("document_previous")?,
            hash: row.try_get("hash")?,
        })
    })
    .collect()
}

/// Run `sql` as someone with full access to the database, with every
/// trigger and reference switched off, and say what the check of `company`
/// then finds. Everything is put back.
async fn after(sql: &str, company: Ulid) -> laravel::Result<Checked> {
    let mut found = None;
    let undone: laravel::Result<()> = db::transaction(async |tx| {
        tx.query(db::AssertSqlSafe(format!(
            "SET LOCAL session_replication_role = replica; {sql}; SET LOCAL session_replication_role = origin"
        )))
        .unprepared()
        .await?;
        found = Some(chain::check(company, &BTreeSet::new()).await?);
        Err(laravel::Error::msg("undo"))
    })
    .await;
    let error = undone.expect_err("it was not undone").to_string();
    assert!(error.contains("undo"), "{sql}: {error}");
    Ok(found.expect("a check"))
}

/// The fingerprint a link should have, by the database's own functions: what
/// someone who knows how it is made would write.
const FORGE: &str = "UPDATE activity_chain c SET hash = encode(sha256(convert_to(chain_text(
        'recordant-chain-1', c.company_id, c.position::text, c.previous, c.document_id, c.document_previous,
        c.from_before::text, (extract(epoch FROM c.chained_at) * 1000000)::bigint::text,
        l.id, (extract(epoch FROM l.occurred_at) * 1000000)::bigint::text, l.actor_id::text, l.action,
        l.subject_type, l.subject_id, l.version::text, l.ip::text, l.device,
        (extract(epoch FROM l.bucket) * 1000000)::bigint::text, c.payload_hash), 'UTF8')), 'hex')
    FROM activity_log l WHERE l.company_id = c.company_id AND l.id = c.entry_id";

fn broken(entry: Ulid, position: i64, why: Break) -> Broken {
    Broken {
        entry: Some(entry),
        position: Some(position),
        why,
    }
}

async fn columns(table: &str) -> laravel::Result<Vec<String>> {
    db::query!(
        "SELECT column_name::text AS v FROM information_schema.columns
         WHERE table_schema = 'public' AND table_name = {table} ORDER BY ordinal_position"
    )
    .select()
    .await?
    .iter()
    .map(|row| row.try_get("v"))
    .collect()
}

/// Every column of an entry, of its payload and of its link is covered: a
/// column added later fails here until the chain covers it too.
#[laravel::test]
async fn a_change_to_any_field_breaks_the_chain_at_that_entry(
    _app: Application,
) -> laravel::Result<()> {
    let chain = chain().await?;
    let (a, b) = (chain.pair.a.company, chain.pair.b.company);
    let whole = chain::check(a, &BTreeSet::new()).await?;
    assert_eq!((whole.entries, whole.erased, whole.from_before), (6, 0, 0));
    assert_eq!(whole.broken, None);

    // The view, the fifth, has every field set.
    let (entry, fifth) = (chain.entries[4], 5);
    for column in columns("activity_log").await? {
        let (value, why) = match column.as_str() {
            "id" => (format!("'{}'", str::ulid()), Break::EntryMissing),
            "company_id" => (format!("'{b}'"), Break::EntryMissing),
            "occurred_at" => (
                "occurred_at + interval '1 microsecond'".into(),
                Break::Changed,
            ),
            "actor_id" => (
                "(SELECT min(id) FROM users WHERE id <> actor_id)".into(),
                Break::Changed,
            ),
            "action" => ("'document.downloaded'".into(), Break::Changed),
            "subject_type" => ("'version'".into(), Break::Changed),
            "subject_id" => (format!("'{}'", chain.version), Break::Changed),
            "version" => ("2".into(), Break::Changed),
            "ip" => ("'203.0.113.8'".into(), Break::Changed),
            "device" => ("device || ' '".into(), Break::Changed),
            "bucket" => ("bucket + interval '10 minutes'".into(), Break::Changed),
            other => {
                panic!("activity_log.{other} is not in the chain's fingerprint, or not tested here")
            }
        };
        // Someone with full access is not held by a table's own rules either.
        let sql = format!(
            "SET CONSTRAINTS ALL IMMEDIATE;
             ALTER TABLE activity_log DROP CONSTRAINT activity_log_only_access_records_where_from;
             UPDATE activity_log SET {column} = {value} WHERE id = '{entry}'"
        );
        let found = after(&sql, a).await?;
        assert_eq!(found.broken, Some(broken(entry, fifth, why)), "{column}");
        assert_eq!(found.entries, 4, "{column}");
    }

    // The second has a payload.
    let (entry, second) = (chain.entries[1], 2);
    for column in columns("activity_payloads").await? {
        let (value, why) = match column.as_str() {
            "company_id" => (format!("'{b}'"), Break::PayloadMissing),
            "entry_id" => (format!("'{}'", chain.entries[3]), Break::PayloadMissing),
            "payload" => (
                r#"payload || '{"by": "nobody"}'"#.into(),
                Break::PayloadChanged,
            ),
            "secret" => ("sha256('guessed')".into(), Break::PayloadChanged),
            // An erasure is allowed for, and counted; the constraint keeps
            // the date from being set on a payload that is whole.
            "redacted_at" => continue,
            other => panic!(
                "activity_payloads.{other} is not in the chain's fingerprint, or not tested here"
            ),
        };
        let sql =
            format!("UPDATE activity_payloads SET {column} = {value} WHERE entry_id = '{entry}'");
        let found = after(&sql, a).await?;
        assert_eq!(found.broken, Some(broken(entry, second, why)), "{column}");
    }

    let (entry, fifth) = (chain.entries[4], 5);
    let other = "'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa'";
    for column in columns("activity_chain").await? {
        let value = match column.as_str() {
            "company_id" => format!("'{b}', position = 900"),
            "position" => "900".into(),
            "entry_id" => format!("'{}'", str::ulid()),
            "document_id" => "NULL".into(),
            "payload_hash" | "previous" | "document_previous" | "hash" => other.into(),
            "from_before" => "true".into(),
            "chained_at" => "chained_at + interval '1 microsecond'".into(),
            other => panic!("activity_chain.{other} is not in the fingerprint, or not tested here"),
        };
        let sql =
            format!("UPDATE activity_chain SET {column} = {value} WHERE entry_id = '{entry}'");
        let found = after(&sql, a).await?;
        let expected = match column.as_str() {
            "company_id" | "position" => (None, Break::LinkMissing),
            // Another entry's link: the one it names is not there.
            "entry_id" => (found.broken.and_then(|b| b.entry), Break::EntryMissing),
            _ => (Some(entry), Break::Changed),
        };
        let place = found.broken.map(|b| (b.entry, b.why));
        assert_eq!(place, Some(expected), "{column}");
        assert_eq!(
            found.broken.and_then(|b| b.position),
            Some(fifth),
            "{column}"
        );
    }
    Ok(())
}

#[laravel::test]
async fn removing_adding_and_forging_entries_is_found(_app: Application) -> laravel::Result<()> {
    let chain = chain().await?;
    let a = chain.pair.a.company;
    let e = &chain.entries;
    let new = str::ulid();
    let gone = |entry: Ulid| format!("DELETE FROM activity_log WHERE id = '{entry}'");
    let unlinked = |entry: Ulid| format!("DELETE FROM activity_chain WHERE entry_id = '{entry}'");
    let renumbered = "UPDATE activity_chain SET position = position - 1 WHERE position > 3";
    let slipped_in = format!(
        "INSERT INTO activity_log (company_id, id, action, occurred_at)
         VALUES ('{a}', '{new}', 'folder.deleted', now() - interval '1 year')"
    );
    let added = format!(
        "INSERT INTO activity_payloads (company_id, entry_id, payload) VALUES ('{a}', '{}', '{{\"x\": 1}}')",
        e[3]
    );
    let forged = format!(
        "UPDATE activity_log SET actor_id = NULL WHERE id = '{}'; {FORGE}",
        e[2]
    );
    let forged_document = format!(
        "UPDATE activity_chain SET document_previous = NULL WHERE entry_id = '{}'; {FORGE} AND c.position = 3",
        e[2]
    );
    for (name, sql, expected) in [
        (
            "an entry removed",
            gone(e[2]),
            broken(e[2], 3, Break::EntryMissing),
        ),
        (
            "with its link",
            format!("{}; {}", gone(e[2]), unlinked(e[2])),
            Broken {
                entry: None,
                position: Some(3),
                why: Break::LinkMissing,
            },
        ),
        (
            "and the rest renumbered",
            format!("{}; {}; {renumbered}", gone(e[2]), unlinked(e[2])),
            broken(e[3], 3, Break::Changed),
        ),
        (
            "two entries changing places",
            "UPDATE activity_chain SET position = 900 WHERE position = 3;
             UPDATE activity_chain SET position = 3 WHERE position = 4;
             UPDATE activity_chain SET position = 4 WHERE position = 900"
                .into(),
            broken(e[3], 3, Break::Changed),
        ),
        // The forged entry reads right; the one after it still names the old.
        (
            "an entry forged with its own fingerprint",
            format!("{forged} AND c.position = 3"),
            broken(e[3], 4, Break::OutOfPlace),
        ),
        (
            "a Document's link forged",
            forged_document,
            broken(e[2], 3, Break::DocumentOutOfPlace),
        ),
        (
            "a payload added",
            added,
            broken(e[3], 4, Break::PayloadAdded),
        ),
        (
            "an entry slipped in",
            slipped_in,
            Broken {
                entry: Some(new),
                position: None,
                why: Break::NotLinked,
            },
        ),
        (
            "the newest entry's link removed",
            unlinked(e[5]),
            Broken {
                entry: Some(e[5]),
                position: None,
                why: Break::NotLinked,
            },
        ),
    ] {
        assert_eq!(after(&sql, a).await?.broken, Some(expected), "{name}");
    }

    // The limit the owner accepted until W5.2 keeps a digest elsewhere:
    // cutting the newest entries off, links and all, leaves a chain that holds.
    let cut = format!("{}; {}", gone(e[5]), unlinked(e[5]));
    let found = after(&cut, a).await?;
    assert_eq!((found.entries, found.broken), (5, None));
    assert_eq!(chain::check(a, &BTreeSet::new()).await?.broken, None);
    Ok(())
}

/// D-061: erasing a payload keeps the chain, and leaves nothing to guess it
/// from. Here through the app's own way, a permanent delete with erasure.
#[laravel::test]
async fn an_erased_payload_keeps_the_chain(_app: Application) -> laravel::Result<()> {
    let chain = chain().await?;
    let (a, document) = (chain.pair.a.company, chain.document);
    let before = links(a).await?;
    support::trash::trash_document(a, document, chain.pair.both.id).await?;
    tenancy::within(a, async |tx| {
        ledger::note(
            tx,
            a,
            Item::Document(document),
            app::trash::Category::Erasure,
        )
        .await?;
        db::query!(tx, "SELECT purge_trashed_document({document}, true)")
            .select()
            .await
    })
    .await?;
    let left: Vec<(bool, bool)> = db::query!(
        "SELECT payload = '{{}}' AS blank, secret IS NULL AS secret_gone FROM activity_payloads
         WHERE company_id = {a} AND redacted_at IS NOT NULL"
    )
    .select()
    .await?
    .iter()
    .map(|row| Ok((row.try_get("blank")?, row.try_get("secret_gone")?)))
    .collect::<laravel::Result<_>>()?;
    assert_eq!(left, [(true, true); 2]);

    let found = chain::check(a, &BTreeSet::new()).await?;
    assert_eq!((found.broken, found.erased), (None, 2));
    assert_eq!(
        found.entries,
        i64::try_from(before.len()).unwrap_or_default()
    );
    // No link changed for it.
    let hashes = |links: &[Linked]| links.iter().map(|l| l.hash.clone()).collect::<Vec<_>>();
    assert_eq!(hashes(&links(a).await?), hashes(&before));
    // An entry about what is gone can still be changed by nobody.
    let entry = chain.entries[1];
    let sql = format!("UPDATE activity_log SET actor_id = NULL WHERE id = '{entry}'");
    assert_eq!(
        after(&sql, a).await?.broken,
        Some(broken(entry, 2, Break::Changed))
    );
    // A secret kept back is refused.
    let whole = chain.entries[3];
    let kept = db::query!(
        "INSERT INTO activity_payloads (company_id, entry_id, payload, redacted_at)
         VALUES ({a}, {whole}, '{{}}', now())"
    )
    .insert()
    .await;
    let error = format!("{:#}", kept.expect_err("a blank payload kept its secret"));
    assert!(
        error.contains("activity_payloads_secret_goes_with_the_payload"),
        "{error}"
    );
    Ok(())
}

#[laravel::test]
async fn two_companies_chains_are_apart(_app: Application) -> laravel::Result<()> {
    let chain = chain().await?;
    let (a, b) = (&chain.pair.a, &chain.pair.b);
    let by = chain.pair.both.id;
    for n in 0..3 {
        renamed(b.company, by, b.folders[1], &format!("B {n}")).await?;
        renamed(a.company, by, a.folders[1], &format!("A {n}")).await?;
    }
    let theirs = links(b.company).await?;
    assert_eq!(
        theirs.iter().map(|l| l.position).collect::<Vec<_>>(),
        [1, 2, 3]
    );
    let ours = links(a.company).await?;
    assert_eq!(ours.last().map(|l| l.position), Some(9));

    // Breaking A's leaves B's as it was, and the other way round.
    let whole = chain::check(b.company, &BTreeSet::new()).await?;
    assert_eq!((whole.entries, whole.broken), (3, None));
    let sql = format!(
        "UPDATE activity_log SET action = 'x' WHERE company_id = '{}'",
        a.company
    );
    assert_eq!(after(&sql, b.company).await?, whole);
    assert_eq!(
        after(&sql, a.company).await?.broken.map(|b| b.position),
        Some(Some(1))
    );
    // B's entry cannot stand in for A's: the company is in the fingerprint.
    let swapped = format!(
        "DELETE FROM activity_log WHERE id = '{}';
         UPDATE activity_log SET company_id = '{}' WHERE id = '{}';
         UPDATE activity_chain SET entry_id = '{}' WHERE company_id = '{}' AND position = 9",
        ours[8].entry, a.company, theirs[2].entry, theirs[2].entry, a.company
    );
    assert_eq!(
        after(&swapped, a.company).await?.broken,
        Some(broken(theirs[2].entry, 9, Break::Changed))
    );
    Ok(())
}

/// R14's C+ (D-161): each link about a Document, or a Version of it, holds
/// the fingerprint of the Document's link before it.
#[laravel::test]
async fn a_documents_entries_are_linked_to_each_other(_app: Application) -> laravel::Result<()> {
    let chain = chain().await?;
    let (a, by) = (chain.pair.a.company, chain.pair.both.id);
    let document = chain.document;
    // A Version deleted permanently is named by the entry that says so.
    support::trash::trash_version(a, *chain.pair.a.versions.last().expect("the Draft"), by).await?;
    let draft = *chain.pair.a.versions.last().expect("the Draft");
    let folder = chain.pair.a.folders[1];
    tenancy::within(a, async |tx| {
        ledger::note(tx, a, Item::Version(draft), app::trash::Category::CleanUp).await?;
        db::query!(tx, "SELECT purge_trashed_version({draft}, false)")
            .select()
            .await?;
        let deleted = Event::VersionPermanentlyDeleted {
            version: draft,
            document,
            folder,
            category: app::trash::Category::CleanUp,
            reason: "Filed twice",
            title: None,
            deleted: &app::trash::DeletedVersion {
                number: 2,
                sha256: "x".into(),
                size: 1,
            },
        };
        activity::record(tx, a, Some(by), &deleted).await
    })
    .await?;
    // Another Document's entry in between.
    let other = chain.pair.a.documents[0];
    tenancy::within(a, async |tx| {
        let to = folder;
        let moved = Event::DocumentMoved {
            document: other,
            from: to,
            to,
        };
        activity::record(tx, a, Some(by), &moved).await
    })
    .await?;

    let links = links(a).await?;
    let about: Vec<&Linked> = links
        .iter()
        .filter(|l| l.document == Some(document))
        .collect();
    let actions: Vec<&str> = about.iter().map(|l| l.action.as_str()).collect();
    assert_eq!(
        actions[..3],
        ["document.moved", "version.withdrawn", "document.viewed"]
    );
    assert_eq!(actions.last(), Some(&"version.permanently_deleted"));
    assert_eq!(about[0].document_previous, None);
    for pair in about.windows(2) {
        assert_eq!(pair[1].document_previous.as_ref(), Some(&pair[0].hash));
    }
    let last = links.last().expect("the other Document's");
    assert_eq!(
        (last.document, &last.document_previous),
        (Some(other), &None)
    );
    // What is about no Document has no such link.
    assert!(
        links
            .iter()
            .filter(|l| l.document.is_none())
            .all(|l| l.document_previous.is_none())
    );
    assert_eq!(chain::check(a, &BTreeSet::new()).await?.broken, None);
    Ok(())
}

/// Linked in the order they were written, as the transaction ends; what is
/// rolled back leaves nothing; grouped views add one.
#[laravel::test]
async fn entries_are_linked_as_their_transaction_ends(_app: Application) -> laravel::Result<()> {
    let chain = chain().await?;
    let (a, by) = (chain.pair.a.company, chain.pair.both.id);
    let actions: Vec<String> = links(a).await?.into_iter().map(|l| l.action).collect();
    assert_eq!(
        actions,
        [
            "folder.renamed",
            "document.moved",
            "version.withdrawn",
            "filter.saved",
            "document.viewed",
            "folder.renamed"
        ]
    );
    let folder = chain.pair.a.folders[1];
    let event = |new: &'static str| Event::FolderRenamed {
        folder,
        old: "x",
        new,
    };
    tenancy::within(a, async |tx| {
        activity::record(tx, a, Some(by), &event("kept")).await?;
        let undone: laravel::Result<()> = db::transaction(async |tx| {
            activity::record(tx, a, Some(by), &event("undone")).await?;
            Err(laravel::Error::msg("undo"))
        })
        .await;
        assert!(undone.is_err());
        // Nothing is linked yet: it is the last thing done.
        let linked: Option<i64> = db::query!(tx, "SELECT count(*) FROM activity_chain")
            .scalar()
            .await?;
        assert_eq!(linked, Some(6));
        activity::record(tx, a, Some(by), &event("kept too")).await
    })
    .await?;
    assert_eq!(links(a).await?.len(), 8);
    let failed: laravel::Result<()> = tenancy::within(a, async |tx| {
        activity::record(tx, a, Some(by), &event("failed")).await?;
        Err(laravel::Error::msg("undo"))
    })
    .await;
    assert!(failed.is_err());
    let origin = Origin::new(
        "203.0.113.7".parse().expect("an address"),
        "Firefox, 5:on Windows",
    );
    let _again = activity::record_access(a, by, Access::Viewed, chain.document, 1, &origin).await?;
    let found = chain::check(a, &BTreeSet::new()).await?;
    assert_eq!((found.entries, found.broken), (8, None));

    // The console's functions write outside the guard, and link at once.
    let company = fixtures::company("Bagong Kompanya", "bago").await?;
    let staff = fixtures::staff("Ops", "ops@recordant.test").await?.id;
    let (id, token) = (str::ulid(), app::invitations::hash("token"));
    let sent: Option<String> = db::query!(
        "SELECT console_invite_first_admin({company}, {id}, 'ana@bago.test', 'Ana', {token}, {staff}, now(), now() + interval '7 days')"
    )
    .scalar()
    .await?;
    assert_eq!(sent.as_deref(), Some("sent"));
    let found = chain::check(company, &BTreeSet::new()).await?;
    assert_eq!((found.entries, found.broken), (1, None));
    Ok(())
}

/// The app reads the chain and cannot write it; an entry left out of it
/// cannot be committed, and only the purge role removes one, when a company
/// leaves.
#[laravel::test]
async fn the_database_guards_the_chain(_app: Application) -> laravel::Result<()> {
    let chain = chain().await?;
    let a = chain.pair.a.company;
    let entry = str::ulid();
    // As a company's transaction in production, up to its commit, but with
    // no link made.
    let unlinked = db::transaction(async |tx| {
        tx.query(db::AssertSqlSafe(format!(
            "SET LOCAL ROLE recordant_app; SELECT set_config('app.company_id', '{a}', true);
             SELECT activity_add('{a}', '{entry}', NULL, 'folder.created', 'folder', NULL, NULL);
             SET LOCAL ROLE NONE; SELECT set_config('app.company_id', '', true);
             SET CONSTRAINTS ALL IMMEDIATE"
        )))
        .unprepared()
        .await
    })
    .await;
    let error = format!(
        "{:#}",
        unlinked.expect_err("an entry without its link went through")
    );
    assert!(error.contains("activity_log_is_chained"), "{error}");

    let as_role = async |role: &str, sql: String| {
        let done: laravel::Result<()> = db::transaction(async |tx| {
            tx.query(db::AssertSqlSafe(format!(
                "SELECT set_config('app.company_id', '{a}', true); SET LOCAL ROLE {role}; {sql}; SET LOCAL ROLE NONE;
                 SET CONSTRAINTS ALL IMMEDIATE"
            )))
            .unprepared()
            .await?;
            Err(laravel::Error::msg("undo"))
        })
        .await;
        format!("{:#}", done.expect_err("undone"))
    };
    let link = format!(
        "INSERT INTO activity_chain (company_id, position, entry_id, previous, from_before, chained_at, hash)
         VALUES ('{a}', 7, '{entry}', repeat('a', 64), false, now(), repeat('b', 64))"
    );
    for (role, sql, reason) in [
        (
            "recordant_app",
            link.clone(),
            "permission denied for table activity_chain",
        ),
        (
            "recordant_app",
            "UPDATE activity_chain SET from_before = true".into(),
            "permission denied for table activity_chain",
        ),
        (
            "recordant_app",
            "DELETE FROM activity_chain".into(),
            "permission denied for table activity_chain",
        ),
        (
            "recordant_app",
            format!("SELECT chain_entry('{a}', '{entry}', false)"),
            "permission denied for function chain_entry",
        ),
        (
            "recordant_console",
            "SELECT hash FROM activity_chain".into(),
            "permission denied for table activity_chain",
        ),
        (
            "recordant_chain",
            "UPDATE activity_chain SET from_before = true".into(),
            "permission denied for table activity_chain",
        ),
        (
            "recordant_chain",
            "SELECT title FROM documents".into(),
            "permission denied for table documents",
        ),
        // Not even the owner, or someone with every right.
        (
            "NONE",
            "UPDATE activity_chain SET from_before = true".into(),
            "activity_chain is write-once: UPDATE is not allowed",
        ),
        (
            "NONE",
            "DELETE FROM activity_chain".into(),
            "activity_chain is write-once: DELETE is not allowed",
        ),
        (
            "NONE",
            "SET CONSTRAINTS ALL IMMEDIATE; TRUNCATE activity_chain, activity_log, activity_payloads".into(),
            "is write-once: TRUNCATE is not allowed",
        ),
        // A link names an entry there is.
        ("NONE", link, "activity_chain_links_an_entry"),
        // An entry goes with its link or not at all.
        (
            "recordant_purge",
            format!("DELETE FROM activity_log WHERE id = '{}'", chain.entries[3]),
            "activity_chain_links_an_entry",
        ),
        (
            "recordant_purge",
            format!(
                "DELETE FROM activity_chain WHERE entry_id = '{}'",
                chain.entries[3]
            ),
            "activity_log_is_chained",
        ),
        (
            "recordant_purge",
            "DELETE FROM activity_payloads; DELETE FROM activity_log; DELETE FROM activity_chain"
                .into(),
            "undo",
        ),
    ] {
        let error = as_role(role, sql.clone()).await;
        assert!(error.contains(reason), "{role}: {sql}: {error}");
    }
    // The app sees its own company's links alone.
    let seen: Option<i64> = tenancy::within(chain.pair.b.company, async |tx| {
        db::query!(tx, "SELECT count(*) FROM activity_chain")
            .scalar()
            .await
    })
    .await?;
    assert_eq!(seen, Some(0));
    Ok(())
}

/// A chain longer than one read, and entries from before the chain began.
#[laravel::test]
async fn a_long_chain_and_one_from_before_are_checked_whole(
    _app: Application,
) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let (a, folder) = (pair.a.company, pair.a.folders[0]);
    for _ in 0..2 {
        let ids: Vec<String> = (0..500).map(|_| str::ulid().to_string()).collect();
        let ids = ids.join(" ");
        tenancy::within(a, async |tx| {
            db::query!(
                tx,
                "SELECT activity_add({a}, id::varchar(26), NULL, 'folder.renamed', 'folder', {folder}, jsonb_build_object('n', n))
                 FROM unnest(string_to_array({ids}, ' ')) WITH ORDINALITY u (id, n)"
            )
            .select()
            .await
        })
        .await?;
    }
    // Exactly one read full, then one more.
    assert_eq!(chain::check(a, &BTreeSet::new()).await?.entries, 1000);
    renamed(a, pair.both.id, folder, "Last").await?;
    let found = chain::check(a, &BTreeSet::new()).await?;
    assert_eq!(
        (found.entries, found.broken, found.began),
        (1001, None, None)
    );
    let last = links(a).await?.pop().expect("the last").entry;
    let sql = format!("UPDATE activity_log SET actor_id = NULL WHERE id = '{last}'");
    assert_eq!(
        after(&sql, a).await?.broken,
        Some(broken(last, 1001, Break::Changed))
    );

    // As the migration links what was there, oldest first.
    let b = pair.b.company;
    for name in ["One", "Two"] {
        renamed(b, pair.both.id, pair.b.folders[0], name).await?;
    }
    let from_before = format!(
        "DELETE FROM activity_chain WHERE company_id = '{b}';
         SELECT chain_entry(company_id, id, true) FROM (
             SELECT company_id, id FROM activity_log WHERE company_id = '{b}' ORDER BY occurred_at, id) l"
    );
    let found = after(&from_before, b).await?;
    assert_eq!(
        (found.entries, found.from_before, found.broken),
        (2, 2, None)
    );
    assert!(found.began.is_some());
    Ok(())
}

/// Everything the operator can be told: each break has its own stored name
/// and sentence, and the place is said whichever way the chain broke.
#[laravel::test]
async fn the_command_says_where_and_why(app: Application) -> laravel::Result<()> {
    let every = [
        Break::LinkMissing,
        Break::Changed,
        Break::OutOfPlace,
        Break::DocumentOutOfPlace,
        Break::EntryMissing,
        Break::PayloadChanged,
        Break::PayloadMissing,
        Break::PayloadAdded,
        Break::NotLinked,
        Break::NotAsKept,
        Break::CutOff,
    ];
    let names: BTreeSet<&str> = every.iter().map(|why| why.name()).collect();
    let sentences: BTreeSet<&str> = every.iter().map(|why| why.sentence()).collect();
    assert_eq!((names.len(), sentences.len()), (every.len(), every.len()));

    let chain = chain().await?;
    let a = chain.pair.a.company;
    let last = chain.entries[5];
    // The command opens its own transactions, so what it reads stays changed.
    let run = async |sql: String| -> laravel::Result<_> {
        db::transaction(async |tx| {
            tx.query(db::AssertSqlSafe(format!(
                "SET LOCAL session_replication_role = replica; {sql}; SET LOCAL session_replication_role = origin"
            )))
            .unprepared()
            .await
        })
        .await?;
        Ok(app.command(&format!("activity:verify {a}")).await)
    };
    // Erased details, and entries from before the chain, are no fault.
    run(format!(
        "UPDATE activity_payloads SET payload = '{{}}', secret = NULL, redacted_at = now() WHERE entry_id = '{last}';
         DELETE FROM activity_chain WHERE company_id = '{a}';
         SELECT chain_entry(company_id, id, true) FROM (
             SELECT company_id, id FROM activity_log WHERE company_id = '{a}' ORDER BY occurred_at, id) l"
    ))
    .await?
    .assert_successful()
    .assert_output_contains("6 entries in order, 1 with erased details; 6 of them from before the chain began on ");
    run(format!(
        "DELETE FROM activity_chain WHERE entry_id = '{last}'"
    ))
    .await?
    .assert_exit_code(1)
    .assert_error_output_contains(&format!(
        "BROKEN at entry {last}: it is not in the chain. Before it, 5 entries in order;"
    ));
    run("DELETE FROM activity_chain WHERE position = 2".into())
        .await?
        .assert_exit_code(1)
        .assert_error_output_contains("BROKEN at entry 2: its link is missing from the chain.");
    Ok(())
}

/// `activity:verify`, for our operator: what it says, how it ends, and the
/// row it leaves in our Security log; never what an entry says.
#[laravel::test]
async fn the_command_names_the_first_broken_entry(app: Application) -> laravel::Result<()> {
    let chain = chain().await?;
    let (a, b) = (chain.pair.a.company, chain.pair.b.company);
    app.command("activity:verify")
        .await
        .assert_successful()
        .assert_output_contains(&format!("Dela Cruz Trading ({a}): 6 entries in order."))
        .assert_output_contains(&format!(
            "Dela Cruz Trading Corp ({b}): 0 entries in order."
        ))
        .assert_error_output_contains("2 chains checked: nothing is broken.");
    app.command(&format!("activity:verify {}", str::ulid()))
        .await
        .assert_exit_code(1)
        .assert_error_output_contains("No company has the id");
    assert!(
        rows()
            .await?
            .iter()
            .all(|row| row.event != "activity_chain.broken")
    );

    let entry = chain.entries[1];
    db::transaction(async |tx| {
        tx.query(db::AssertSqlSafe(format!(
            "SET LOCAL session_replication_role = replica;
             UPDATE activity_payloads SET payload = '{{\"title\": \"SECRET\"}}' WHERE entry_id = '{entry}';
             SET LOCAL session_replication_role = origin"
        )))
        .unprepared()
        .await
    })
    .await?;
    let run = app.command("activity:verify").await;
    run.assert_exit_code(1)
        .assert_error_output_contains(&format!(
            "BROKEN at entry 2 ({entry}): its details were changed"
        ))
        .assert_error_output_contains("Before it, 1 entry in order.")
        .assert_output_contains(&format!(
            "Dela Cruz Trading Corp ({b}): 0 entries in order."
        ))
        .assert_error_output_contains("1 of 2 chains broken.")
        .assert_error_output_missing("SECRET");
    app.command(&format!("activity:verify {b}"))
        .await
        .assert_successful()
        .assert_error_output_contains("1 chain checked: nothing is broken.");
    let told: Vec<_> = rows()
        .await?
        .into_iter()
        .filter(|row| row.event == "activity_chain.broken")
        .map(|row| (row.actor, row.company, row.reason))
        .collect();
    assert_eq!(
        told,
        [(None, Some(a), Some("chain:payload_changed".to_owned()))]
    );
    Ok(())
}
