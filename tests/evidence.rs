//! W11.5 (D-214): the evidence pack of one Version. Who makes one; what is
//! in it, read by programs that are not ours; that its file is the one with
//! the SHA-256 it states, or the pack has no end; and its entry in the log.

mod support;

use std::io::Write;
use std::net::{IpAddr, Ipv4Addr};
use std::pin::pin;
use std::process::Command;

use app::activity::{Access, DOWNLOAD_NOT_LOGGED, Origin, Reader};
use app::evidence::{self, ASK_FIRST};
use app::models::User;
use app::reentry::NEEDED;
use app::serving::NOT_AS_STORED;
use app::storage::Storage;
use app::testing::fixtures;
use app::{abilities, activity};
use futures_util::StreamExt;
use laravel::db;
use laravel::str::{self, Ulid};
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use support::folders::{Office, in_a, office, refused};
use support::pdfs::text_of;
use support::storage::{app_with_storage, storage_running, stored};
use support::tools::tools_ready;
use support::trash::{lease, trash_version};

const FILE: &[u8] = b"%PDF the deed of the Makati office";

fn storage() -> Storage {
    laravel::config().section::<Storage>().clone()
}

fn address(document: Ulid, number: i32) -> String {
    format!("/documents/{document}/versions/{number}/evidence-pack")
}

/// Working in company A, with the password typed just now.
fn reentered(office: &Office) -> Value {
    let mut session = in_a(office);
    session["reentry.confirmed_at"] = json!(laravel::now().timestamp().as_second());
    session
}

/// Someone of company A whose role may do `may`, with `level` on Contracts.
async fn person(office: &Office, name: &str, may: &[&str], level: &str) -> laravel::Result<User> {
    let a = office.pair.a.company;
    let email = format!("{}@delacruz.test", name.to_lowercase());
    fixtures::role(a, name, may).await?;
    let user = fixtures::user(name, &email).await?;
    fixtures::member(a, user.id, name).await?;
    fixtures::grant_person(a, office.contracts, user.id, level).await?;
    Ok(user)
}

/// Who made a pack, as the Activity log has it, of which Version.
async fn made(company: Ulid) -> laravel::Result<Vec<(i64, i32)>> {
    db::query!(
        "SELECT actor_id, version FROM activity_log
         WHERE company_id = {company} AND action = 'document.evidence_packed' ORDER BY id"
    )
    .select()
    .await?
    .iter()
    .map(|row| Ok((row.try_get("actor_id")?, row.try_get("version")?)))
    .collect()
}

async fn checked(document: Ulid, day: &str, outcome: &str) -> laravel::Result<()> {
    db::query!(
        "INSERT INTO fixity_checks (company_id, version_id, checked_at, outcome)
         SELECT company_id, id, {day}::timestamptz, {outcome} FROM versions WHERE document_id = {document}"
    )
    .insert()
    .await?;
    Ok(())
}

/// The key of the file of `document`'s Version 1.
async fn key_of(document: Ulid) -> laravel::Result<String> {
    let key: Option<String> = db::query!(
        "SELECT o.storage_key FROM original_files o JOIN versions v ON v.id = o.version_id
         WHERE v.document_id = {document}"
    )
    .scalar()
    .await?;
    Ok(key.expect("a key"))
}

#[laravel::test(app = app_with_storage)]
async fn it_holds_the_file_and_what_is_known_of_it(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, &office.pair.both);
    let document = stored(a, office.contracts, maria.id, FILE).await?;
    let title = "Deed {of} sale, Peña \\ Cruz";
    db::query!(
        "UPDATE documents SET title = {title}, paper_original = 'kept', paper_location = 'Cabinet B', paper_keeper = 'Accounting' WHERE id = {document}"
    )
    .update()
    .await?;
    // How Versions arrive is kept from W3.7 on; this one is as if it had come
    // since, which only the test's superuser can make of it.
    db::query!("ALTER TABLE versions DISABLE TRIGGER USER")
        .statement()
        .await?;
    db::query!("UPDATE versions SET channel = 'person', sent_from = 'Chrome on Windows' WHERE document_id = {document}")
        .update()
        .await?;
    db::query!("ALTER TABLE versions ENABLE TRIGGER USER")
        .statement()
        .await?;
    // It was split off a scan (W14.4).
    let upload = fixtures::upload(a, maria.id, "Deed.pdf", "clean", Some(document)).await?;
    db::query!(
        "INSERT INTO scan_parts (company_id, id, upload_id, scan_sha256, pages, split_by)
         VALUES ({a}, {upload}, {upload}, repeat('e', 64), '1-4,6', {maria.id})"
    )
    .insert()
    .await?;
    checked(document, "2026-12-01 20:00+00", "changed").await?;
    checked(document, "2026-12-02 20:00+00", "sound").await?;
    let origin = Origin::new(IpAddr::V4(Ipv4Addr::new(203, 0, 113, 7)), "curl/8.0");
    for access in [Access::Viewed, Access::Downloaded] {
        let _seen = activity::record_access(a, maria.id, access, document, 1, &origin).await?;
    }

    let reader = Reader {
        user: maria.id,
        abilities: abilities::Abilities::NONE.with(abilities::Ability::Admin),
    };
    let (name, content) = evidence::pack(&storage(), (a, reader), (document, 1), &origin).await?;
    assert_eq!(name, "Deed {of} sale, Peña _ Cruz v1 evidence pack.zip");
    let file = tempfile::NamedTempFile::new()?;
    let mut content = pin!(content);
    while let Some(piece) = content.next().await {
        file.as_file().write_all(&piece?)?;
    }

    let script = r"
import csv, hashlib, io, json, sys, zipfile
zip = zipfile.ZipFile(sys.argv[1])
assert zip.testzip() is None
sums = dict(reversed(line.split('  ', 1)) for line in zip.read('SHA256SUMS').decode().splitlines())
for name in zip.namelist():
    if name != 'SHA256SUMS':
        assert hashlib.sha256(zip.read(name)).hexdigest() == sums.pop(name), name
assert not sums, sums
rows = lambda name: list(csv.reader(io.StringIO(zip.read(name).decode('utf-8-sig'))))
print(json.dumps({
    'names': zip.namelist(), 'original': zip.read('original/Deed, Peña.pdf').decode(),
    'about': zip.read('about.txt').decode(), 'readme': zip.read('README.txt').decode(),
    'checks': rows('checks.csv'), 'activity': rows('activity.csv'),
    'affidavit': zip.read('affidavit-draft.rtf').decode('ascii'),
}))";
    let said = Command::new("python3")
        .args(["-I", "-X", "utf8", "-c", script])
        .arg(file.path())
        .output()?;
    let errors = String::from_utf8_lossy(&said.stderr);
    assert!(said.status.success(), "{errors}");
    let said: Value = serde_json::from_slice(&said.stdout)?;
    let text = |name: &str| said[name].as_str().expect("a text").to_owned();
    let sha256 = hex::encode(Sha256::digest(FILE));

    assert_eq!(
        said["names"],
        json!([
            "README.txt",
            "about.txt",
            "checks.csv",
            "activity.csv",
            "how-files-are-kept.txt",
            "affidavit-draft.rtf",
            "original/Deed, Peña.pdf",
            "SHA256SUMS"
        ])
    );
    assert_eq!(text("original").as_bytes(), FILE);
    let about = text("about");
    let last = "2026-12-03 04:00:00 +08:00";
    for line in [
        format!("Document:           {title}"),
        "Folder:             Contracts".to_owned(),
        "Version:            1 (draft)".to_owned(),
        "File name:          Deed, Peña.pdf".to_owned(),
        format!("Size:               {} bytes", FILE.len()),
        format!("SHA-256:            {sha256}"),
        format!("By:                 {}", maria.name),
        "How it arrived:     sent from Chrome on Windows,".to_owned(),
        "Digital signature:  none found".to_owned(),
        "Virus check:        nothing found".to_owned(),
        "Paper original:     kept at Cabinet B by Accounting".to_owned(),
        format!(
            "Compared with its SHA-256 since then: 2 times, of which once not the same: see checks.csv. The same when last compared, on {last}."
        ),
    ] {
        assert!(about.lines().any(|said| said == line), "{line} in\n{about}");
    }
    let from = "in a scan that Recordant split: this file is a copy of\n                    pages 1 to 4 and 6 of it. SHA-256 of the scan:\n                    eeeeeeee";
    assert!(about.contains(from), "{about}");
    assert!(text("readme").contains(&format!("{title}, Version 1\n{}", office.pair.a.name)));
    assert_eq!(
        said["checks"],
        json!([
            ["Time (Asia/Manila)", "Result"],
            ["2026-12-02 04:00:00 +08:00", "Not the same"],
            [last, "The same"]
        ])
    );
    // Views and downloads too, with where they came from.
    let activity = said["activity"].as_array().expect("rows");
    assert_eq!(
        activity[0],
        json!(["Time (Asia/Manila)", "Who", "What happened", "Details"])
    );
    assert_eq!(activity.len(), 3, "{activity:?}");
    for (row, did) in [(1, "viewed v1"), (2, "downloaded v1")] {
        assert_eq!(activity[row][1], json!(maria.name));
        assert_eq!(activity[row][2], did);
        let place = activity[row][3].as_str().expect("where");
        assert!(place.contains("203.0.113.7"), "{place}");
    }
    assert_eq!(made(a).await?, [(maria.id, 1)]);

    // The draft opens in a word processor, with every word in its place.
    if tools_ready() {
        let draft = text_of(text("affidavit").as_bytes(), "rtf");
        for words in [
            "DRAFT, NOT TO BE SIGNED AS IT IS.".to_owned(),
            "AFFIDAVIT OF THE CUSTODIAN OF RECORDS".to_owned(),
            format!("of {} (the \"Company\")", office.pair.a.name),
            format!("\"{title}\", Version 1. It is an electronic file named \"Deed, Peña.pdf\""),
            format!("It is {sha256}."),
            format!(
                "It has done so 2 times. The file was not the same once, because ______________________________. It was the same when last compared, on {last}."
            ),
        ] {
            assert!(draft.contains(&words), "{words} in\n{draft}");
        }
    }
    drop(app);
    Ok(())
}

#[laravel::test(app = app_with_storage)]
async fn only_whoever_manages_it_and_may_take_it_along_makes_one(
    app: Application,
) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, &office.pair.both);
    let document = stored(a, office.contracts, maria.id, FILE).await?;
    let post = async |person: &User, number: i32, session: Value| {
        app.post(address(document, number))
            .acting_as(person)
            .with_session(session)
            .await
    };
    let get = async |person: &User, number: i32, session: Value| {
        app.get(format!("{}/download", address(document, number)))
            .acting_as(person)
            .with_session(session)
            .await
    };

    // Managing the Folder is not enough, and neither is the role.
    let ana = person(&office, "Ana", &["use", "download"], "manage").await?;
    let ben = person(&office, "Ben", &["use", "export"], "manage").await?;
    let cora = person(
        &office,
        "Cora",
        &["use", "download", "export"],
        "contribute",
    )
    .await?;
    for who in [&ana, &ben, &cora] {
        post(who, 1, reentered(&office)).await.assert_forbidden();
        get(who, 1, reentered(&office)).await.assert_forbidden();
    }
    for (reason, who) in [
        ("ability:export", &ana),
        ("ability:download", &ben),
        ("folder:manage", &cora),
    ] {
        assert_eq!(
            refused(reason).await?,
            [(Some(who.id), Some(a)); 2],
            "{reason}"
        );
    }

    // Dina may, after their password, for the one Version they asked for.
    let dina = person(&office, "Dina", &["use", "download", "export"], "manage").await?;
    post(&dina, 1, in_a(&office))
        .await
        .assert_invalid_messages(&[("reentry", NEEDED)]);
    get(&dina, 1, reentered(&office))
        .await
        .assert_forbidden()
        .assert_see(ASK_FIRST);
    post(&dina, 2, reentered(&office)).await.assert_not_found();
    get(&dina, 2, reentered(&office)).await.assert_not_found();
    assert_eq!(made(a).await?, []);
    let asked = post(&dina, 1, reentered(&office)).await;
    asked.assert_redirect_to(format!("/documents/{document}"));
    let pack = app
        .get(format!("{}/download", address(document, 1)))
        .acting_as(&dina)
        .with_cookies_from(&asked)
        .await;
    pack.assert_ok()
        .assert_header("content-type", "application/zip")
        .assert_header("x-content-type-options", "nosniff")
        .assert_header_contains("content-disposition", "attachment");
    assert!(pack.text().starts_with("PK"));
    assert_eq!(made(a).await?, [(dina.id, 1)]);
    let other = stored(a, office.contracts, maria.id, b"%PDF another").await?;
    app.get(format!("{}/download", address(other, 1)))
        .acting_as(&dina)
        .with_cookies_from(&asked)
        .await
        .assert_forbidden();

    // The page offers it to whoever manages the Folder.
    for (who, offered) in [(&dina, true), (&cora, false)] {
        let page = app
            .get(format!("/documents/{document}"))
            .acting_as(who)
            .with_session(in_a(&office))
            .await
            .assert_inertia();
        page.equals("versions.all.0.can.evidence", json!(offered));
    }

    // Of a Draft too, but nothing of a Version in Trash.
    let (contract, _, draft) = lease(&office);
    let ask = async || {
        app.post(address(contract, 2))
            .acting_as(&dina)
            .with_session(reentered(&office))
            .await
    };
    ask().await.assert_redirect();
    trash_version(a, draft, maria.id).await?;
    ask().await.assert_not_found();
    Ok(())
}

/// Someone with a key of their own put another file in its place.
#[laravel::test(app = app_with_storage)]
async fn a_file_that_is_not_what_was_stored_has_no_pack(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, &office.pair.both);
    let document = stored(a, office.contracts, maria.id, FILE).await?;
    let storage = storage();
    storage
        .originals()?
        .put_object()
        .bucket(&storage.originals_bucket)
        .key(key_of(document).await?)
        .body(FILE.to_ascii_uppercase().into())
        .send()
        .await
        .map_err(|error| laravel::Error::msg(format!("{error:?}")))?;
    let asked = app
        .post(address(document, 1))
        .acting_as(maria)
        .with_session(reentered(&office))
        .await;
    let fetch = async || {
        app.get(format!("{}/download", address(document, 1)))
            .acting_as(maria)
            .with_cookies_from(&asked)
            .await
    };
    // It was the right size, so this shows at the end of the file alone.
    let broken = fetch().await;
    broken.assert_body_failed();
    assert!(!broken.text().contains("SHA256SUMS"));
    assert_eq!(made(a).await?, [(maria.id, 1)], "it was on its way");

    // Once we know, nothing is given and nothing is logged.
    checked(document, "2026-12-02 20:00+00", "changed").await?;
    fetch().await.assert_status(503).assert_see(NOT_AS_STORED);
    assert_eq!(made(a).await?.len(), 1);
    Ok(())
}

#[laravel::test(app = app_with_storage)]
async fn no_pack_without_its_entry(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, &office.pair.both);
    let document = stored(a, office.contracts, maria.id, FILE).await?;
    let asked = app
        .post(address(document, 1))
        .acting_as(maria)
        .with_session(reentered(&office))
        .await;
    db::query!("REVOKE INSERT ON activity_log FROM recordant_app")
        .statement()
        .await?;
    app.get(format!("{}/download", address(document, 1)))
        .acting_as(maria)
        .with_cookies_from(&asked)
        .await
        .assert_status(503)
        .assert_see(DOWNLOAD_NOT_LOGGED);
    assert_eq!(made(a).await?, []);
    Ok(())
}

/// A file with a password, and a copy of it without.
const UNLOCKED: &str = "password, unlocked";

/// What was not checked, or could not be, is said and never passed over.
#[laravel::test(app = app_with_storage)]
async fn it_says_what_was_not_checked(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let office = office().await?;
    let (a, maria) = (office.pair.a.company, &office.pair.both);
    let document = stored(a, office.contracts, maria.id, FILE).await?;
    checked(document, "2026-12-01 20:00+00", "missing").await?;
    checked(document, "2026-12-02 20:00+00", "sound").await?;
    let origin = Origin::new(IpAddr::V4(Ipv4Addr::LOCALHOST), "curl/8.0");
    let reader = Reader {
        user: maria.id,
        abilities: abilities::Abilities::NONE.with(abilities::Ability::Admin),
    };
    let pdf = "application/pdf";
    for (media_type, signed, state, unchecked, paper, signature, viruses) in [
        (
            pdf,
            Some(true),
            None,
            None,
            None,
            "The file contains one. Whether it is intact is not known.",
            "nothing found",
        ),
        (
            pdf,
            None,
            None,
            Some("password"),
            Some("none"),
            "not looked for",
            "not possible, as the file has a password. An admin let it in.",
        ),
        // The same file, once there is a copy that opens without it (W14.7).
        (
            pdf,
            Some(false),
            None,
            Some(UNLOCKED),
            Some("none"),
            "none found",
            "nothing found, in a copy made with the file's password after an admin let it in",
        ),
        (
            "image/png",
            None,
            None,
            Some("unfinished"),
            Some("none"),
            "looked for in PDF files only",
            "not finished. An admin let it in.",
        ),
        (
            pdf,
            Some(true),
            Some("intact"),
            None,
            None,
            "The file contains one, and is as it was when it was last signed. Who signed was not checked.",
            "nothing found",
        ),
        (
            pdf,
            Some(true),
            Some("added_to"),
            None,
            None,
            "The file contains one. What was signed is as it was, and something was added after it. Who signed was not checked.",
            "nothing found",
        ),
        (
            pdf,
            Some(true),
            Some("changed"),
            None,
            None,
            "The file contains one, and was changed after it was signed, before Recordant had it.",
            "nothing found",
        ),
        (
            pdf,
            Some(true),
            Some("unclear"),
            None,
            None,
            "The file contains one. Whether it is intact is not known.",
            "nothing found",
        ),
    ] {
        let unlocked = unchecked == Some(UNLOCKED);
        let unchecked = if unlocked {
            Some("password")
        } else {
            unchecked
        };
        db::query!("UPDATE documents SET paper_original = {paper} WHERE id = {document}")
            .update()
            .await?;
        // A file record never changes, but for a superuser who says so.
        db::query!("SET LOCAL session_replication_role = replica")
            .statement()
            .await?;
        db::query!(
            "UPDATE original_files SET media_type = {media_type}, digitally_signed = {signed}, signature_state = {state}, unchecked = {unchecked}
             WHERE version_id = (SELECT id FROM versions WHERE document_id = {document})"
        )
        .update()
        .await?;
        db::query!("SET LOCAL session_replication_role = origin")
            .statement()
            .await?;
        if unlocked {
            let copy = str::ulid();
            db::query!(
                "INSERT INTO derived_files (company_id, id, version_id, kind, storage_key, sha256, size_bytes, media_type)
                 SELECT {a}, {copy}, id, 'unlocked',
                        (SELECT storage_folder || '/unlocked' FROM companies WHERE id = {a}), repeat('a', 64), 10, {media_type}
                 FROM versions WHERE document_id = {document}"
            )
            .insert()
            .await?;
        }
        let (_, content) = evidence::pack(&storage(), (a, reader), (document, 1), &origin).await?;
        let mut whole = Vec::new();
        let mut content = pin!(content);
        while let Some(piece) = content.next().await {
            whole.extend_from_slice(&piece?);
        }
        let file = tempfile::NamedTempFile::new()?;
        file.as_file().write_all(&whole)?;
        let script = "import sys, zipfile; z = zipfile.ZipFile(sys.argv[1]); print(z.read('about.txt').decode()); print(z.read('checks.csv').decode())";
        let said = Command::new("python3")
            .args(["-I", "-X", "utf8", "-c", script])
            .arg(file.path())
            .output()?;
        let said = String::from_utf8(said.stdout)?;
        for line in [
            format!("Digital signature:  {signature}"),
            format!("Virus check:        {viruses}"),
            format!("Paper original:     {}", paper.unwrap_or("not recorded")),
            r#""2026-12-02 04:00:00 +08:00","The file was not there""#.to_owned(),
        ] {
            assert!(said.lines().any(|one| one == line), "{line} in\n{said}");
        }
    }
    drop(app);
    Ok(())
}
