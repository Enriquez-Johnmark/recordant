//! W7.3 (D-033, D-083, D-181): a company's records in a folder that needs
//! none of our software. In look-alike companies: every file as it was
//! accepted, checked again; every list, exact, with nothing of the other
//! company; what is missing or different named; the Activity log's chain
//! checked from the export alone; and who hears that it was made.

mod support;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use app::export::{self, Exported, LISTS, Refusal};
use app::storage::{Folder, Marks, Storage};
use app::testing::fixtures;
use app::testing::look_alike::{self, Pair};
use app::{abilities, activity, tenancy, trash, versions};
use laravel::db;
use laravel::str::{self, Ulid};
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use support::folders::logged;
use support::security::{CHROME_ON_WINDOWS, rows};
use support::storage::{app_with_storage, app_without_originals, pdf, storage_running};
use support::trash::trash_document;
use tempfile::TempDir;

const WHY: &str = "Client leaves on 31 January";

fn sha256(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

/// Accept `bytes` as the next Version of `document`, stored for real.
async fn accept(
    company: Ulid,
    document: Ulid,
    filename: &str,
    bytes: &[u8],
    by: i64,
) -> laravel::Result<Ulid> {
    let folder = TempDir::new()?;
    let file = folder.path().join("file");
    std::fs::write(&file, bytes)?;
    let config = laravel::config();
    let name = tenancy::within(company, async |tx| Folder::of(tx, company).await).await?;
    let stored = config
        .section::<Storage>()
        .put_original(
            (&name, document),
            &file,
            sha256(bytes),
            i64::try_from(bytes.len()).expect("a size"),
            "application/pdf",
            Marks::clean(Some(false)),
        )
        .await?;
    tenancy::within(company, async |tx| {
        Ok(
            versions::add(tx, company, document, &stored, filename, Some(by), None)
                .await?
                .id,
        )
    })
    .await
}

async fn export(company: Ulid, folder: &Path) -> laravel::Result<Exported> {
    let config = laravel::config();
    let storage = config.section::<Storage>();
    let done = export::run(company, storage, folder, "maria@bookkeeping.test", WHY).await?;
    Ok(done.expect("an export"))
}

fn read(folder: &Path, path: &str) -> Vec<u8> {
    std::fs::read(folder.join(path)).unwrap_or_else(|e| panic!("{path}: {e}"))
}

fn text(folder: &Path, path: &str) -> String {
    String::from_utf8(read(folder, path)).expect("UTF-8")
}

/// The rows of a list, from its JSON lines.
fn list(folder: &Path, name: &str) -> Vec<Value> {
    text(folder, &format!("lists/{name}.jsonl"))
        .lines()
        .map(|line| serde_json::from_str(line).expect("JSON"))
        .collect()
}

fn manifest(folder: &Path) -> Value {
    serde_json::from_slice(&read(folder, "manifest.json")).expect("JSON")
}

/// Every file of the export, by its path from the top.
fn files(folder: &Path) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    let mut folders = vec![folder.to_owned()];
    while let Some(next) = folders.pop() {
        for entry in std::fs::read_dir(next).expect("a folder") {
            let path = entry.expect("an entry").path();
            if path.is_dir() {
                folders.push(path);
            } else {
                let path = path.strip_prefix(folder).expect("inside");
                found.insert(path.to_str().expect("UTF-8").to_owned());
            }
        }
    }
    found
}

/// The pair, with company A's Lease given three real files, one a name no
/// Windows computer takes, and a permit that shares its file with company B.
struct Client {
    pair: Pair,
    lease: Ulid,
    /// Path, bytes.
    kept: BTreeMap<String, Vec<u8>>,
}

async fn client() -> laravel::Result<Client> {
    let pair = look_alike::create().await?;
    let (a, b, maria) = (pair.a.company, pair.b.company, pair.both.id);
    let lease = *pair.a.documents.last().expect("the Lease");
    let mut kept = BTreeMap::new();
    for (number, filename, safe, size) in [
        (3, "Lease 3B: signed?.pdf", "Lease 3B_ signed_.pdf", 900),
        (4, "../../Señor Niño.pdf", ".._.._Señor Niño.pdf", 70_000),
    ] {
        let bytes = pdf(size);
        accept(a, lease, filename, &bytes, maria).await?;
        kept.insert(format!("files/{lease}/v{number} - {safe}"), bytes);
    }
    let theirs = *pair.b.documents.last().expect("B's Lease");
    accept(b, theirs, "Secret of B.pdf", &pdf(333), maria).await?;
    Ok(Client { pair, lease, kept })
}

#[laravel::test(app = app_with_storage)]
async fn every_file_is_there_as_it_was_accepted(_app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let client = client().await?;
    let (a, folder) = (client.pair.a.company, TempDir::new()?);
    let folder = folder.path();
    let exported = export(a, folder).await?;
    assert_eq!(exported.files, client.kept.len());
    assert_eq!(exported.documents, 3);

    for (path, bytes) in &client.kept {
        assert_eq!(&read(folder, path), bytes, "{path}");
    }
    let versions = list(folder, "versions");
    for (path, bytes) in &client.kept {
        let row = versions
            .iter()
            .find(|row| row["file"] == json!(path))
            .expect("its Version");
        assert_eq!(row["sha256"], json!(sha256(bytes)));
        assert_eq!(row["size_bytes"], json!(bytes.len()));
        assert_eq!(row["document_id"], json!(client.lease));
    }
    assert!(
        versions
            .iter()
            .any(|row| row["filename"] == json!("../../Señor Niño.pdf"))
    );

    // The manifest and the sums name every file, with what it really is.
    let manifest = manifest(folder);
    let mut named: BTreeSet<_> = ["manifest.json".to_owned(), "SHA256SUMS".to_owned()].into();
    for file in manifest["files"].as_array().expect("files") {
        let path = file["path"].as_str().expect("a path");
        let bytes = read(folder, path);
        assert_eq!(file["sha256"], json!(sha256(&bytes)), "{path}");
        assert_eq!(file["size"], json!(bytes.len()), "{path}");
        named.insert(path.to_owned());
    }
    assert_eq!(named, files(folder));
    let sums = text(folder, "SHA256SUMS");
    let mut summed: BTreeSet<_> = ["SHA256SUMS".to_owned()].into();
    for line in sums.lines() {
        let (sum, path) = line.split_once("  ").expect("two columns");
        assert_eq!(sum, sha256(&read(folder, path)), "{path}");
        summed.insert(path.to_owned());
    }
    assert_eq!(summed, named);
    assert!(text(folder, "README.txt").contains("SHA256SUMS"));

    assert_eq!(manifest["format"], json!("recordant-export-1"));
    assert_eq!(
        manifest["company"],
        json!({ "id": a, "name": client.pair.a.name })
    );
    assert_eq!(manifest["time_zone"], json!("Asia/Manila"));
    let made_at = manifest["made_at"].as_str().expect("a time");
    assert!(made_at.ends_with("+08:00"), "{made_at}");
    assert_eq!(manifest["asked_by"], json!(client.pair.both.id));
    assert_eq!(manifest["reason"], json!(WHY));

    // Nobody else on the computer reads it.
    use std::os::unix::fs::PermissionsExt;
    for path in files(folder) {
        let mode = std::fs::metadata(folder.join(&path))?.permissions().mode();
        assert_eq!(mode & 0o777, 0o600, "{path}");
    }
    let mode = std::fs::metadata(folder.join("files"))?
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o700);
    Ok(())
}

#[laravel::test(app = app_with_storage)]
async fn what_is_missing_or_different_is_named_and_stops_nothing(
    app: Application,
) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let client = client().await?;
    let (a, maria) = (client.pair.a.company, client.pair.both.id);
    let permit = client.pair.a.documents[0];
    let changed = accept(a, permit, "Permit.pdf", &pdf(50), maria).await?;
    // Another file of the same size is now where the accepted one was.
    let config = laravel::config();
    let storage = config.section::<Storage>();
    let key: Option<String> =
        db::query!("SELECT storage_key FROM original_files WHERE version_id = {changed}")
            .scalar()
            .await?;
    let mut swapped = pdf(50);
    swapped[49] = b'y';
    storage
        .originals()?
        .put_object()
        .bucket(&storage.originals_bucket)
        .key(key.expect("its key"))
        .body(swapped.clone().into())
        .send()
        .await
        .expect("storage takes it");

    let folder = TempDir::new()?;
    let folder = folder.path().join("made by it");
    let run = app
        .command(&format!(
            "company:export {a} \"{}\" maria@bookkeeping.test \"{WHY}\"",
            folder.display()
        ))
        .await;
    let manifest = manifest(&folder);
    assert_eq!(manifest["complete"], json!(false));
    let problems = manifest["problems"].as_array().expect("problems");
    // The pair's own Versions name files that were never stored.
    let never: BTreeSet<_> = client
        .pair
        .a
        .versions
        .iter()
        .map(|id| json!(id).to_string())
        .collect();
    let mut missing = BTreeSet::new();
    for problem in problems {
        let path = problem["path"].as_str().expect("a path");
        run.assert_error_output_contains(path);
        if problem["version_id"] == json!(changed) {
            assert!(
                problem["problem"]
                    .as_str()
                    .expect("why")
                    .contains("differs")
            );
            assert_eq!(read(&folder, path), swapped, "kept, to look into");
        } else {
            assert_eq!(problem["problem"], json!("It is not in storage."));
            assert!(!folder.join(path).exists());
            missing.insert(problem["version_id"].to_string());
        }
    }
    assert_eq!(missing, never);
    assert_eq!(problems.len(), never.len() + 1);
    run.assert_exit_code(1);
    for (path, bytes) in &client.kept {
        assert_eq!(&read(&folder, path), bytes, "{path}");
    }
    Ok(())
}

#[laravel::test(app = app_with_storage)]
async fn a_whole_export_ends_well(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let company = fixtures::company("Reyes Law", "reyes-law").await?;
    let maria = fixtures::user("Maria Santos", "maria@bookkeeping.test").await?;
    fixtures::member(company, maria.id, "Admin").await?;
    let deed = fixtures::document(company, "Deed", maria.id).await?;
    accept(company, deed, "Deed.pdf", &pdf(20), maria.id).await?;
    let gone = fixtures::document(company, "Draft deed", maria.id).await?;
    let version = accept(company, gone, "Draft.pdf", &pdf(21), maria.id).await?;
    fixtures::file(company, gone, fixtures::general(company).await?).await?;

    let folder = TempDir::new()?;
    app.command(&format!(
        "company:export {company} {} \" Maria@Bookkeeping.test \" \"{WHY}\"",
        folder.path().display()
    ))
    .await
    .assert_output_contains("2 Documents and 2 files")
    .assert_error_output_contains("Every file is the one that was accepted.")
    .assert_successful();
    assert_eq!(manifest(folder.path())["complete"], json!(true));

    // What is there already is never written over.
    let before = text(folder.path(), "manifest.json");
    app.command(&format!(
        "company:export {company} {} maria@bookkeeping.test \"{WHY}\"",
        folder.path().display()
    ))
    .await
    .assert_error_output_contains("Give a folder that is empty or not there yet.")
    .assert_exit_code(1);
    assert_eq!(text(folder.path(), "manifest.json"), before);

    // Deleted for good after the lists were read, and before its file was.
    let folder = TempDir::new()?;
    let begun = export::begin(company, folder.path(), "maria@bookkeeping.test", WHY)
        .await?
        .expect("begun");
    let key: Option<String> =
        db::query!("SELECT storage_key FROM original_files WHERE version_id = {version}")
            .scalar()
            .await?;
    trash_document(company, gone, maria.id).await?;
    let held = abilities::of(company, maria.id).await?;
    trash::delete_document(
        &app::testing::reentered(),
        company,
        maria.id,
        held,
        gone,
        trash::Category::CleanUp,
        "Uploaded twice",
    )
    .await?;
    let config = laravel::config();
    let storage = config.section::<Storage>();
    storage.remove(&key.expect("its key")).await?;
    let done = export::finish(begun, storage).await?;
    assert_eq!(done.problems, []);
    assert_eq!(done.deleted, [version]);
    assert_eq!(done.files, 1);
    let manifest = manifest(folder.path());
    assert_eq!(manifest["complete"], json!(true));
    assert_eq!(manifest["deleted_meanwhile"], json!([version]));
    Ok(())
}

/// The lists of the pair's company A, without its files.
async fn lists_of_a(pair: &Pair, folder: &Path) -> laravel::Result<()> {
    export::begin(pair.a.company, folder, "maria@bookkeeping.test", WHY)
        .await?
        .expect("begun");
    Ok(())
}

#[laravel::test]
async fn every_list_is_exact_and_holds_nothing_of_another_company(
    _app: Application,
) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let (a, b, maria) = (pair.a.company, pair.b.company, pair.both.id);
    let lease = *pair.a.documents.last().expect("the Lease");
    // A title a spreadsheet would run, an amount no number keeps, and a time.
    db::query!(
        "UPDATE documents SET title = '=1+1 \"Señor\", a ''deed''', amount = 1234567890123.10, currency = 'PHP',
                filed_at = '2026-12-31 16:30:00.123456+00' WHERE id = {lease}"
    )
    .update()
    .await?;
    // More rows than are read at a time.
    db::query!(
        "INSERT INTO contacts (company_id, id, name, kind, client, supplier, created_by)
         SELECT {a}, lpad(n::text, 26, '0'), 'Client ' || n, 'organisation', true, false, {maria}
         FROM generate_series(1, 1500) n"
    )
    .insert()
    .await?;
    // Line items someone confirmed, and some that nobody did (W14.5).
    let lines = support::findings::lines();
    let [confirmed, proposed] = [pair.a.versions[0], pair.a.versions[1]];
    for version in [confirmed, proposed] {
        support::findings::found(a, version, Some("OR-1"), Some(&lines)).await?;
    }
    db::query!(
        "UPDATE version_findings SET lines_state = 'confirmed', decided_by = {maria}, decided_at = now()
         WHERE version_id = {confirmed}"
    )
    .update()
    .await?;
    // An amount in a Fact, as exact (W14.12).
    let fact = fixtures::fact(a, lease, pair.a.contacts[0], "=R. Ang", maria).await?;
    db::query!(
        "INSERT INTO facts (company_id, id, contact_id, name, kind, amount_value, currency, valid_from, valid_to, recorded_by, source_version_id, source_page)
         SELECT company_id, lpad('7', 26, '0'), contact_id, 'Rent', 'amount', 1234567890123.10, 'PHP', '2025-01-01', '2026-01-01', recorded_by, source_version_id, source_page
         FROM facts WHERE id = {fact}"
    )
    .insert()
    .await?;
    db::query!(
        "INSERT INTO fact_sources (company_id, fact_id, version_id, page, added_by)
         SELECT company_id, lpad('7', 26, '0'), version_id, page, added_by FROM fact_sources WHERE fact_id = {fact}"
    )
    .insert()
    .await?;
    let folder = TempDir::new()?;
    let folder = folder.path();
    lists_of_a(&pair, folder).await?;

    let facts = list(folder, "facts");
    assert_eq!(facts.len(), 2);
    assert_eq!(facts[0]["amount_value"], json!("1234567890123.10"));
    assert_eq!(facts[0]["valid_to"], json!("2026-01-01"));
    assert_eq!(facts[1]["text_value"], json!("=R. Ang"));
    let sources = list(folder, "fact_sources");
    assert_eq!(sources.len(), 2, "none of company B's");
    assert_eq!(sources[1]["fact_id"], json!(fact));
    assert_eq!(
        sources[1]["version_id"],
        json!(pair.a.versions[pair.a.versions.len() - 2])
    );

    let items = list(folder, "line_items");
    assert_eq!(items.len(), 12, "three lines of four cells");
    assert!(items.iter().all(|row| {
        row["version_id"] == json!(confirmed) && row["confirmed_by"] == json!(maria)
    }));
    let cell = &items[5];
    let place = [
        &cell["line"],
        &cell["column"],
        &cell["heading"],
        &cell["cell"],
    ];
    let expected = [
        json!(2),
        json!(2),
        json!("Particulars"),
        json!("=Cooking oil"),
    ];
    assert_eq!(place, expected.each_ref());
    assert!(text(folder, "lists/line_items.csv").contains("\"'=Cooking oil\""));

    let documents = list(folder, "documents");
    let row = documents
        .iter()
        .find(|row| row["id"] == json!(lease))
        .expect("the Lease");
    assert_eq!(row["title"], json!("=1+1 \"Señor\", a 'deed'"));
    assert_eq!(row["amount"], json!("1234567890123.10"));
    assert_eq!(row["filed_at"], json!("2027-01-01T00:30:00.123456+08:00"));
    let csv = text(folder, "lists/documents.csv");
    assert!(csv.starts_with("\u{feff}\"id\",\"title\","));
    assert!(csv.contains("\"'=1+1 \"\"Señor\"\", a 'deed'\""));
    assert!(csv.contains("\"1234567890123.10\""));
    // In Trash and in the Inbox too.
    assert_eq!(documents.len(), pair.a.documents.len());

    // Every row the company has, and none of B's.
    let counts = db::query!(
        "SELECT 'roles' AS list, count(*) AS rows FROM roles WHERE company_id = {a}
         UNION ALL SELECT 'people', count(*) FROM memberships WHERE company_id = {a}
         UNION ALL SELECT 'folders', count(*) FROM folders WHERE company_id = {a}
         UNION ALL SELECT 'folder_grants', count(*) FROM folder_grants WHERE company_id = {a}
         UNION ALL SELECT 'document_types', count(*) FROM document_types WHERE company_id = {a}
         UNION ALL SELECT 'document_type_facts', count(*) FROM document_type_facts WHERE company_id = {a}
         UNION ALL SELECT 'document_type_fields', count(*) FROM document_type_fields WHERE company_id = {a}
         UNION ALL SELECT 'document_type_steps', count(*) FROM document_type_steps WHERE company_id = {a}
         UNION ALL SELECT 'approvals', count(*) FROM approvals WHERE company_id = {a}
         UNION ALL SELECT 'approval_steps', count(*) FROM approval_steps WHERE company_id = {a}
         UNION ALL SELECT 'sensitivity_folders', count(*) FROM sensitivity_folders WHERE company_id = {a}
         UNION ALL SELECT 'checklists', count(*) FROM checklists WHERE company_id = {a}
         UNION ALL SELECT 'record_checklists', count(*) FROM record_checklists WHERE company_id = {a}
         UNION ALL SELECT 'document_requests', count(*) FROM document_requests WHERE company_id = {a}
         UNION ALL SELECT 'contacts', count(*) FROM contacts WHERE company_id = {a}
         UNION ALL SELECT 'projects', count(*) FROM projects WHERE company_id = {a}
         UNION ALL SELECT 'link_types', count(*) FROM link_types WHERE company_id = {a}
         UNION ALL SELECT 'documents', count(*) FROM documents WHERE company_id = {a}
         UNION ALL SELECT 'versions', count(*) FROM versions WHERE company_id = {a}
         UNION ALL SELECT 'activity', count(*) FROM activity_log WHERE company_id = {a}"
    )
    .select()
    .await?;
    assert_eq!(counts.len(), 20);
    for row in &counts {
        let (name, expected): (String, i64) = (row.try_get("list")?, row.try_get("rows")?);
        let rows = list(folder, &name);
        assert!(!rows.is_empty(), "{name} proves nothing");
        assert_eq!(i64::try_from(rows.len()).expect("few"), expected, "{name}");
        let lines = text(folder, &format!("lists/{name}.csv"));
        let columns = LISTS.iter().find(|(list, _)| *list == name).expect("it").1;
        assert_eq!(
            lines.lines().next(),
            Some(heading(columns).as_str()),
            "{name}"
        );
    }
    let theirs: Vec<String> = pair
        .b
        .ids()
        .iter()
        .map(Ulid::to_string)
        .chain([b.to_string()])
        .collect();
    for path in files(folder) {
        let whole = text(folder, &path);
        for id in &theirs {
            assert!(
                !whole.contains(id),
                "{path} names {id} of the other company"
            );
        }
        assert!(!whole.contains(pair.b.colleague_email), "{path}");
    }

    // Maria's private filter is hers, though she asked.
    let filters: Vec<_> = list(folder, "saved_filters")
        .iter()
        .map(|row| row["name"].clone())
        .collect();
    assert_eq!(filters, [json!("Our leases")]);
    let people = list(folder, "people");
    assert!(
        people
            .iter()
            .any(|row| row["user_id"] == json!(maria) && row["name"] == json!("Maria Santos"))
    );
    Ok(())
}

fn heading(columns: &[&str]) -> String {
    let cells: Vec<_> = columns
        .iter()
        .map(|column| format!("\"{column}\""))
        .collect();
    format!("\u{feff}{}", cells.join(","))
}

/// What the export leaves out, and why. A column of a company's table that
/// is neither in a list nor here fails the test below: a new one is given to
/// clients, or named here, on purpose.
const LEFT_OUT: &[(&str, &[&str])] = &[
    // Whose rows they are: the company's own id is in `company`.
    ("*", &["company_id"]),
    // Files refused or still being checked, and where a file was sent.
    ("uploads", &["*"]),
    ("upload_attachments", &["*"]),
    // Who was told what, for 90 days; what happened is in the Activity log
    // (W10.5).
    ("notifications", &["*"]),
    ("reminders", &["*"]),
    // The reports of imports, for whoever made them, for 90 days (W15.4). What
    // came in is in the lists.
    ("imports", &["*"]),
    ("import_files", &["*"]),
    ("import_results", &["*"]),
    // What a file is made of, until it is made (W14.10).
    ("upload_templates", &["*"]),
    // Made from the files, and made again when needed (D-149).
    ("derived_files", &["*"]),
    ("previews", &["*"]),
    ("version_texts", &["*"]),
    ("page_texts", &["*"]),
    ("page_places", &["*"]),
    ("searchable_copies", &["*"]),
    // Made from the Facts, which are in their list, and read again when
    // needed (W14.18, D-246).
    ("fact_meanings", &["*"]),
    // A view: which of the files above is read (W14.7).
    ("readable_files", &["*"]),
    // What asking AI cost (W14.1): the Activity log says who asked for what.
    ("ai_calls", &["*"]),
    ("ai_months", &["*"]),
    // Proposals for an item that waits in the Inbox (W14.2): what someone
    // took of them is in the details.
    ("ai_readings", &["*"]),
    // And the Facts it proposes (W14.15): those a person recorded are among
    // the Facts, and none is one before.
    ("fact_proposals", &["*"]),
    ("proposals_to_check", &["*"]),
    ("proposals_waiting", &["*"]),
    // The copy without a password is made again by who knows it (W14.7), and
    // the Activity log says who did.
    (
        "unlockings",
        &[
            "state", "reason", "sealed", "asked_by", "asked_at", "told_at",
        ],
    ),
    // When a file was last shown to the virus scanner (W16.8), and that the
    // admins were told of what it found.
    ("virus_checks", &["checked_at", "found_at", "told_at"]),
    // What a code or a table says is only proposed (W14.5): a number someone
    // took is in the details, and lines are here once confirmed.
    (
        "version_findings",
        &[
            "text_of",
            "reference",
            "reference_page",
            "reference_square",
            "papers",
            "lines_state",
        ],
    ),
    // Who split a scan and when is in the Activity log (W14.4, D-249); a
    // paper of it is found by its Version.
    (
        "scan_parts",
        &["id", "upload_id", "split_by", "created_at", "deleted"],
    ),
    // The words of what is in the export already, for search (D-204).
    ("documents", &["words"]),
    // The last two are worked out from `merged_into`.
    ("contacts", &["words", "stands", "merged_into_stands"]),
    ("contact_people", &["words"]),
    ("projects", &["words", "stands", "merged_into_stands"]),
    ("folders", &["words"]),
    // One of its sources, which are in a list of their own.
    ("facts", &["words", "source_version_id", "source_page"]),
    // Whom one mentions is with the comment.
    ("comments", &["words"]),
    // Worked out from its type, its days and its Projects (W11.1).
    ("retention", &["*"]),
    // Our own number of who asked; their name is there (W9.1). The Folders
    // are with it.
    ("support_accesses", &["staff_id"]),
    ("support_access_folders", &["*"]),
    // The last reminder of one that is open is with nobody but us (W10.3).
    ("document_requests", &["reminded_days", "words"]),
    // With its checklist, whose kind says which records can have it.
    ("checklist_types", &["checklist_id", "document_type_id"]),
    ("record_checklists", &["is_for"]),
    ("comment_mentions", &["*"]),
    // Its number is nowhere else; which files storage has locked is ours (W11.2).
    ("hold_items", &["id"]),
    ("held_files", &["*"]),
    // What a pack added is in the lists of types and Folders; which pack it
    // came from is ours to know (W13.1).
    ("company_packs", &["*"]),
    ("pack_parts", &["*"]),
    // How much we read for it, which is on its settings page (D-097).
    ("pages_read", &["*"]),
    // Ours: how often people searched, never for what (D-205).
    ("search_counts", &["*"]),
    // The exports themselves (W9.6); the Activity log says who made one.
    ("company_exports", &["*"]),
    // Ours, not the company's: ids and event names alone (D-148).
    ("security_log", &["*"]),
    // Our own keys, and what would open an account.
    ("original_files", &["storage_key", "created_at"]),
    // Where our storage keeps the company's files (D-188, D-070).
    ("companies", &["storage_folder"]),
    ("shared_files", &["*"]),
    // On its way to our ledger of permanent deletes (W7.4); the log has it.
    ("deletions_due", &["*"]),
    // That we told its admins of a file (W5.3).
    ("fixity_notices", &["*"]),
    ("invitations", &["token_hash"]),
    // What a key is checked against (W15.1).
    ("connections", &["key_hash"]),
    // What opens a share link; how often each was is in its list, and the
    // Activity log has when and from where (W12.1).
    ("outside_people", &["token_hash"]),
    ("share_links", &["token_hash", "password_hash", "words"]),
    ("share_link_openings", &["*"]),
    // What opens an upload link, and the browser that took it (W12.3).
    ("upload_links", &["token_hash", "taken_by", "words"]),
    // The address itself lets mail in; where a message waited, and when the
    // admins were told of it; and which file of its message an upload is, as
    // the Version says of whom it is (W10.4).
    ("mail_addresses", &["word"]),
    ("mail_senders", &["words"]),
    ("mail_messages", &["storage_key", "told_at", "words"]),
    ("mail_files", &["*"]),
    // Where a connection's software listens, the secret both have, and what
    // waits to be told (W15.2); the Activity log says who chose what.
    ("webhooks", &["*"]),
    ("webhook_events", &["*"]),
    // Which filters are private: none of those is here (D-160).
    ("saved_filters", &["private_to"]),
    // Where a person works in another tab.
    // How each person uses the app.
    ("memberships", &["last_used_at", "notification_emails"]),
];

/// A table's columns that go by another name in a list, or that a list
/// joins from another table under the same name.
const NAMED: &[(&str, &str, &str, &str)] = &[
    ("activity_log", "company_id", "", ""),
    ("activity_chain", "entry_id", "activity", "id"),
    ("activity_payloads", "entry_id", "activity", "id"),
    ("document_type_folders", "type_id", "document_types", "id"),
    (
        "document_type_folders",
        "folder_id",
        "document_types",
        "default_folder_id",
    ),
    ("original_files", "version_id", "versions", "id"),
    ("version_states", "version_id", "versions", "id"),
    ("unlockings", "version_id", "versions", "id"),
    ("virus_checks", "version_id", "versions", "id"),
    ("scan_parts", "pages", "versions", "scan_pages"),
    ("version_findings", "lines", "line_items", "cell"),
    (
        "version_findings",
        "decided_by",
        "line_items",
        "confirmed_by",
    ),
    (
        "version_findings",
        "decided_at",
        "line_items",
        "confirmed_at",
    ),
];

fn list_of(table: &str) -> &str {
    match table {
        "memberships" => "people",
        "original_files" | "version_states" | "unlockings" | "virus_checks" | "scan_parts" => {
            "versions"
        }
        "version_findings" => "line_items",
        "activity_log" | "activity_chain" | "activity_payloads" => "activity",
        other => other,
    }
}

#[laravel::test]
async fn every_column_is_exported_or_left_out_on_purpose(_app: Application) -> laravel::Result<()> {
    let columns = db::query!(
        "SELECT c.table_name::text AS \"table\", c.column_name::text AS \"column\"
         FROM information_schema.columns c
         JOIN information_schema.columns k ON k.table_schema = c.table_schema
          AND k.table_name = c.table_name AND k.column_name = 'company_id'
         WHERE c.table_schema = 'public'"
    )
    .select()
    .await?;
    assert!(columns.len() > 100, "every company table");
    let listed = |list: &str, column: &str| {
        LISTS
            .iter()
            .any(|(name, columns)| *name == list && columns.contains(&column))
    };
    let mut forgotten = Vec::new();
    for row in &columns {
        let (table, column): (String, String) = (row.try_get("table")?, row.try_get("column")?);
        let left_out = LEFT_OUT.iter().any(|(of, names)| {
            (*of == "*" || *of == table)
                && (names.contains(&"*") || names.contains(&column.as_str()))
        });
        let renamed = NAMED
            .iter()
            .any(|(of, from, list, to)| *of == table && *from == column && listed(list, to));
        if !left_out && !renamed && !listed(list_of(&table), &column) {
            forgotten.push(format!("{table}.{column}"));
        }
    }
    assert_eq!(forgotten, Vec::<String>::new());
    Ok(())
}

/// As README.txt says how, from the JSON lines alone.
#[laravel::test]
async fn the_activity_log_can_be_checked_from_the_export_alone(
    _app: Application,
) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let (a, maria, colleague) = (pair.a.company, pair.both.id, pair.a.colleague_email);
    let lease = *pair.a.documents.last().expect("the Lease");
    let jose: Option<i64> = db::query!("SELECT id FROM users WHERE email = {colleague}")
        .scalar()
        .await?;
    let jose = jose.expect("Jose");
    let opened = activity::Origin::new([203, 0, 113, 7].into(), CHROME_ON_WINDOWS);
    let _logged =
        activity::record_access(a, jose, activity::Access::Viewed, lease, 1, &opened).await?;
    trash_document(a, lease, maria).await?;
    let folder = TempDir::new()?;
    lists_of_a(&pair, folder.path()).await?;

    let lines = text(folder.path(), "lists/activity.jsonl");
    let mut previous = Value::Null;
    let mut position = 0;
    for line in lines.lines() {
        let row: Value = serde_json::from_str(line).expect("JSON");
        position += 1;
        assert_eq!(row["position"], json!(position));
        assert_eq!(row["previous"], previous);
        let field = |name: &str| match &row[name] {
            Value::Null => None,
            Value::String(text) => Some(text.clone()),
            other => Some(other.to_string()),
        };
        let micros = |name: &str| {
            field(name).map(|at| {
                at.parse::<laravel::time::Timestamp>()
                    .expect("a time")
                    .as_microsecond()
                    .to_string()
            })
        };
        let parts = [
            Some("recordant-chain-1".to_owned()),
            Some(a.to_string()),
            field("position"),
            field("previous"),
            field("document_id"),
            field("document_previous"),
            field("from_before"),
            micros("chained_at"),
            field("id"),
            micros("occurred_at"),
            field("actor_id"),
            field("action"),
            field("subject_type"),
            field("subject_id"),
            field("version"),
            field("ip").map(|ip| format!("{ip}/32")),
            field("device"),
            micros("bucket"),
            field("payload_hash"),
        ];
        let whole: Vec<_> = parts
            .iter()
            .map(|part| {
                part.as_ref()
                    .map_or_else(|| "-".to_owned(), |part| format!("{}:{part}", part.len()))
            })
            .collect();
        assert_eq!(
            field("hash"),
            Some(sha256(whole.join(",").as_bytes())),
            "{line}"
        );
        previous = row["hash"].clone();
        if let Some(secret) = field("secret") {
            // As it stands in the line: between its name and the next one.
            let from = line.find("\"payload\":").expect("a payload") + 10;
            let to = line.find(",\"redacted_at\":").expect("what follows");
            let mut bytes = hex::decode(secret).expect("hexadecimal");
            bytes.extend_from_slice(&line.as_bytes()[from..to]);
            assert_eq!(field("payload_hash"), Some(sha256(&bytes)), "{line}");
        }
    }
    assert!(position > 1, "a chain of more than one");
    assert!(lines.contains("203.0.113.7"));
    Ok(())
}

#[laravel::test]
async fn only_for_an_admin_who_asked_and_a_reason_into_an_empty_folder(
    app: Application,
) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let a = pair.a.company;
    let gone = fixtures::user("Old Admin", "old@delacruz.test").await?;
    fixtures::member(a, gone.id, "Admin").await?;
    db::query!("UPDATE memberships SET deactivated_at = now(), deactivated_by = {pair.both.id} WHERE user_id = {gone.id}")
        .update()
        .await?;
    fixtures::user("Ana Lim", "ana@reyes.test").await?;
    let long = "x".repeat(301);
    let used = TempDir::new()?;
    std::fs::write(used.path().join("mine.txt"), "mine")?;
    let empty = TempDir::new()?;
    let (used, empty) = (used.path(), empty.path());
    let maria = "maria@bookkeeping.test";
    for (folder, by, reason, refusal) in [
        (empty, pair.a.colleague_email, WHY, Refusal::NotAnAdmin),
        (empty, "old@delacruz.test", WHY, Refusal::NotAnAdmin),
        (empty, "ana@reyes.test", WHY, Refusal::NotAnAdmin),
        (empty, "", WHY, Refusal::NotAnAdmin),
        (empty, maria, " ", Refusal::NoReason),
        (empty, maria, "two\nlines", Refusal::NoReason),
        (empty, maria, &long, Refusal::NoReason),
        (used, maria, WHY, Refusal::FolderInUse),
    ] {
        let found = export::begin(a, folder, by, reason).await?.err();
        assert_eq!(found, Some(refusal), "{by} {reason}");
    }
    assert_eq!(files(empty), BTreeSet::new());
    assert_eq!(files(used), ["mine.txt".to_owned()].into());
    assert_eq!(logged(a, "company.exported").await?, []);
    assert_eq!(rows().await?, []);

    // Without the worker's keys, or for a company there is not, nothing starts.
    let config = laravel::config();
    let refused = export::run(a, config.section::<Storage>(), empty, maria, WHY).await;
    assert!(refused.is_err());
    assert_eq!(logged(a, "company.exported").await?, []);
    for company in [str::ulid().to_string(), "nonsense".to_owned()] {
        app.command(&format!(
            "company:export {company} {} {maria} Leaving",
            empty.display()
        ))
        .await
        .assert_error_output_contains(&format!("No company has the id {company}."))
        .assert_exit_code(1);
    }
    Ok(())
}

#[laravel::test]
async fn the_company_and_our_security_log_hear_of_it(_app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let (a, b, maria) = (pair.a.company, pair.b.company, pair.both.id);
    let folder = TempDir::new()?;
    lists_of_a(&pair, folder.path()).await?;
    let entry = activity::entries(a, maria, abilities::of(a, maria).await?, 1).await?;
    assert_eq!(entry[0].action, "company.exported");
    assert_eq!(entry[0].actor_id, None, "ours, not Maria's");
    assert_eq!(
        entry[0].payload,
        Some(json!({ "user_id": maria, "reason": WHY }))
    );
    // It was there before the lists were.
    let written = list(folder.path(), "activity");
    let last = written.last().expect("an entry");
    assert_eq!(last["action"], json!("company.exported"));
    assert_eq!(last["subject_type"], json!("company"), "the admins' alone");
    let colleague = pair.a.colleague_email;
    let jose: Option<i64> = db::query!("SELECT id FROM users WHERE email = {colleague}")
        .scalar()
        .await?;
    let jose = jose.expect("Jose");
    let his = activity::entries(a, jose, abilities::of(a, jose).await?, 100).await?;
    assert!(his.iter().all(|entry| entry.action != "company.exported"));
    let theirs = activity::entries(b, maria, abilities::of(b, maria).await?, 100).await?;
    assert!(
        theirs
            .iter()
            .all(|entry| entry.action != "company.exported")
    );
    let ours: Vec<_> = rows()
        .await?
        .into_iter()
        .map(|row| (row.event, row.actor, row.company))
        .collect();
    assert_eq!(ours, [("company.exported".to_owned(), None, Some(a))]);

    // The longest reason there may be.
    let (folder, longest) = (TempDir::new()?, "ñ".repeat(export::REASON_LENGTH));
    let done = export::begin(a, folder.path(), "maria@bookkeeping.test", &longest).await?;
    assert!(done.is_ok());
    Ok(())
}

#[test]
fn a_file_name_is_one_every_computer_takes() {
    let long = "ñ".repeat(200);
    for (name, safe) in [
        ("Deed.pdf", "Deed.pdf"),
        ("../../etc/passwd", ".._.._etc_passwd"),
        ("a\\b:c*d?e\"f<g>h|i.pdf", "a_b_c_d_e_f_g_h_i.pdf"),
        ("line\nbreak\t.pdf", "line_break_.pdf"),
        (" spaces and dots . . ", "spaces and dots"),
        ("no ending", "no ending"),
        (".hidden", ".hidden"),
        ("...", "file"),
        ("", "file"),
        ("v1.of the whole contract", "v1.of the whole contract"),
        // An ending is kept only while it is one.
        (
            &format!("a.{}", "b".repeat(300)),
            &format!("a.{}", "b".repeat(178)),
        ),
        (&format!("{long}.pdf"), &format!("{}.pdf", "ñ".repeat(90))),
    ] {
        assert_eq!(export::safe_name(name), safe, "{name}");
    }
}

/// Storage that refuses is no missing file: the export stops, and nobody is
/// told that a company's files are gone.
#[laravel::test(app = app_without_originals)]
async fn an_export_stops_when_storage_refuses(_app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    // Its Versions name files; no one has stored any.
    let pair = look_alike::create().await?;
    let folder = TempDir::new()?;
    let begun = export::begin(pair.a.company, folder.path(), "maria@bookkeeping.test", WHY)
        .await?
        .expect("begun");
    let config = laravel::config();
    let refused = export::finish(begun, config.section::<Storage>()).await;
    let Err(refused) = refused else {
        panic!("it went on without the files");
    };
    assert!(
        format!("{refused:?}").contains("AccessDenied"),
        "{refused:?}"
    );
    assert!(!folder.path().join("manifest.json").exists());
    Ok(())
}
