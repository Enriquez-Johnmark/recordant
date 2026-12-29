//! W2.11 (D-159, D-031, D-049): a digitally signed PDF is found when it
//! arrives, keeps its exact bytes through everything the app does with it,
//! and never has a PDF made from it. The sample files in `tests/files/` were
//! signed with a certificate made for them; Poppler's `pdfsig` calls each
//! signature valid.

mod support;

use app::jobs::ScanUpload;
use app::models::User;
use app::signatures::{self, Finder, State};
use app::storage::Storage;
use app::tenancy;
use app::testing::fixtures;
use app::tools::Tools;
use laravel::db;
use laravel::http::client;
use laravel::str::{self, Ulid};
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use support::storage::{app_with_storage, configure_with_storage, storage_running};
use support::tools::tools_ready;

/// Which of them opens only with a password, as the file tools say.
const NEEDS_A_PASSWORD: &str = "signed-encrypted.pdf";

/// Signed: once, by two people, certified as final, in an encrypted file,
/// and in one whose other objects are compressed.
const SIGNED: [(&str, &[u8]); 5] = [
    ("signed.pdf", include_bytes!("files/signed.pdf")),
    ("signed-twice.pdf", include_bytes!("files/signed-twice.pdf")),
    ("certified.pdf", include_bytes!("files/certified.pdf")),
    (
        "signed-encrypted.pdf",
        include_bytes!("files/signed-encrypted.pdf"),
    ),
    (
        "signed-compressed.pdf",
        include_bytes!("files/signed-compressed.pdf"),
    ),
];

/// Not signed: a plain PDF, and one with an empty place to sign.
const UNSIGNED: [(&str, &[u8]); 2] = [
    ("unsigned.pdf", include_bytes!("files/unsigned.pdf")),
    (
        "unsigned-field.pdf",
        include_bytes!("files/unsigned-field.pdf"),
    ),
];

fn found(pieces: &[&[u8]]) -> bool {
    let mut finder = Finder::default();
    for piece in pieces {
        finder.read(piece);
    }
    finder.found()
}

#[test]
fn every_signed_sample_is_found_and_no_other() {
    for (name, file) in SIGNED {
        assert!(found(&[file]), "{name}");
    }
    for (name, file) in UNSIGNED {
        assert!(!found(&[file]), "{name}");
    }
}

/// Storage sends the file in pieces of any size.
#[test]
fn a_signature_is_found_wherever_the_file_is_cut() {
    let (_, file) = SIGNED[0];
    for cut in 0..=file.len() {
        assert!(found(&[&file[..cut], &file[cut..]]), "cut at {cut}");
    }
    let bytes: Vec<&[u8]> = file.chunks(1).collect();
    assert!(found(&bytes), "one byte at a time");
}

#[test]
fn the_name_is_found_as_a_pdf_may_write_it() {
    for name in [
        "/ByteRange",
        "/ByteRange[0 10 20 30]",
        "/Type/Sig/ByteRange [0 10",
        "/Byte#52ange",
        "/#42#79#74#65#52#61#6e#67#65",
        "/#42#79#74#65#52#61#6E#67#65",
        "/Byte#/ByteRange",
        "//ByteRange",
        "/Byte/ByteRange",
    ] {
        assert!(found(&[name.as_bytes()]), "{name}");
    }
    for name in [
        "ByteRange",
        "/Byte Range",
        "/ByteRang",
        "/byterange",
        "/Byte#5",
        "/Byte#5zange",
        "/Byte##52ange",
        "/Byte#53ange",
        "/FT /Sig",
    ] {
        assert!(!found(&[name.as_bytes()]), "{name}");
    }
}

async fn admin_of(name: &str, slug: &str) -> laravel::Result<(Ulid, User)> {
    let company = fixtures::company(name, slug).await?;
    let user = fixtures::user("Alice", &format!("alice@{slug}.test")).await?;
    fixtures::member(company, user.id, "Admin").await?;
    Ok((company, user))
}

/// Upload `file` through the routes; the scan has run when this returns.
/// Gives the upload.
async fn send(app: &Application, user: &User, name: &str, file: &[u8]) -> laravel::Result<String> {
    let started = app
        .post("/uploads")
        .acting_as(user)
        .json(json!({ "filename": name, "mime_type": "application/pdf", "size": file.len() }))
        .await;
    started.assert_ok();
    let started: Value = started.json();
    let id = started["id"].as_str().expect("id").to_owned();
    let signed = app
        .post(format!("/uploads/{id}/parts"))
        .acting_as(user)
        .json(json!({ "parts": [1] }))
        .await;
    signed.assert_ok();
    let signed: Value = signed.json();
    let url = signed["parts"][0]["url"].as_str().expect("url");
    let sent = client::put(url)
        .body(file.to_vec(), "application/octet-stream")
        .await?;
    assert!(sent.status().is_success(), "storage refused {name}");
    app.post(format!("/uploads/{id}/complete"))
        .acting_as(user)
        .json(json!({}))
        .await
        .assert_ok();
    Ok(id)
}

/// [`send`], and the Document it became.
async fn upload(app: &Application, user: &User, name: &str, file: &[u8]) -> laravel::Result<Ulid> {
    let id = send(app, user, name, file).await?;
    if name == NEEDS_A_PASSWORD {
        // It waits for an admin first (W3.3), which Alice is.
        let confirmed = laravel::now().timestamp().as_second();
        app.post(format!("/uploads/{id}/accept"))
            .acting_as(user)
            .with_session(json!({ "reentry.confirmed_at": confirmed }))
            .await
            .assert_redirect();
    }
    let row = db::query!("SELECT document_id FROM uploads WHERE id = {id}")
        .select_one()
        .await?
        .expect("the upload");
    let document: Option<Ulid> = row.try_get("document_id")?;
    Ok(document.unwrap_or_else(|| panic!("{name} became no Document")))
}

/// Version 1 of `document`: its id, storage key, recorded hash and mark.
async fn original(document: Ulid) -> laravel::Result<(Ulid, String, String, Option<bool>)> {
    let row = db::query!(
        "SELECT o.version_id, o.storage_key, o.sha256, o.digitally_signed
         FROM original_files o JOIN versions v ON v.company_id = o.company_id AND v.id = o.version_id
         WHERE v.document_id = {document}"
    )
    .select_one()
    .await?
    .expect("Version 1");
    Ok((
        row.try_get("version_id")?,
        row.try_get("storage_key")?,
        row.try_get("sha256")?,
        row.try_get("digitally_signed")?,
    ))
}

async fn in_storage(key: &str) -> Vec<u8> {
    let config = laravel::config();
    let storage = config.section::<Storage>();
    storage
        .originals()
        .expect("originals bucket")
        .get_object()
        .bucket(&storage.originals_bucket)
        .key(key)
        .send()
        .await
        .expect("the stored file")
        .body
        .collect()
        .await
        .expect("body")
        .into_bytes()
        .to_vec()
}

/// Record a file made from `version` as the worker, which makes them.
async fn derive(company: Ulid, version: Ulid, kind: &str, media_type: &str) -> laravel::Result<()> {
    let id = str::ulid();
    tenancy::within_for_worker(company, async |tx| {
        db::query!(
            tx,
            "INSERT INTO derived_files (company_id, id, version_id, kind, storage_key, sha256, size_bytes, media_type)
             VALUES ({company}, {id}, {version}, {kind}, (SELECT storage_folder || '/d' FROM companies WHERE id = {company}), repeat('b', 64), 5, {media_type})"
        )
        .insert()
        .await?;
        Ok(())
    })
    .await
}

const REFUSED: &str = "no PDF is made from a signed or unchecked PDF";

fn refused(result: laravel::Result<()>, what: &str) {
    let error = result.expect_err(what).to_string();
    assert!(error.contains(REFUSED), "{what}: {error}");
}

/// The roadmap's first criterion: upload, security check, filing as the
/// Official Version and a second run of the check leave the signed file as
/// it was sent, byte for byte.
#[laravel::test(app = app_with_storage)]
async fn a_signed_pdf_keeps_its_exact_bytes_through_the_pipeline(
    app: Application,
) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let (company, alice) = admin_of("Acme Law", "acme").await?;
    let folder = fixtures::folder(company, None, "Contracts", false).await?;

    for (signed, samples) in [(true, SIGNED.as_slice()), (false, UNSIGNED.as_slice())] {
        for (name, file) in samples {
            if *name == NEEDS_A_PASSWORD && !tools_ready() {
                continue;
            }
            let document = upload(&app, &alice, name, file).await?;
            let sent = hex::encode(Sha256::digest(file));
            let (version, key, recorded, mark) = original(document).await?;
            assert_eq!(mark, Some(signed), "{name}");
            assert_eq!(recorded, sent, "{name}");

            fixtures::file(company, document, folder).await?;
            fixtures::state(company, version, "official").await?;
            // Its text is kept beside it, but for a file nobody could check.
            if *name != NEEDS_A_PASSWORD {
                derive(company, version, "text", "text/plain").await?;
            }
            let upload_id: Ulid =
                db::query!("SELECT id FROM uploads WHERE document_id = {document}")
                    .scalar()
                    .await?
                    .expect("the upload");
            ScanUpload {
                company_id: company,
                upload_id,
            }
            .dispatch()
            .await?;

            assert_eq!(in_storage(&key).await, *file, "{name} was changed");
            assert_eq!(
                original(document).await?,
                (version, key, sent, Some(signed))
            );
        }
    }

    Ok(())
}

/// The roadmap's second criterion, before OCR exists: the text of a signed
/// PDF goes beside it, and no copy of the PDF with a text layer can be
/// recorded, whatever kind it is said to be. A PDF nobody checked counts as
/// signed; an unsigned one and an Office file do not. The look-alike
/// company's files change nothing here.
#[laravel::test]
async fn no_pdf_is_made_from_a_signed_or_unchecked_pdf(_app: Application) -> laravel::Result<()> {
    let (acme, alice) = admin_of("Acme Law", "acme").await?;
    let (bravo, bob) = admin_of("Acme Law Partners", "acme-partners").await?;

    let version = async |company: Ulid,
                         user: &User,
                         mark: Option<bool>,
                         media_type: &str|
           -> laravel::Result<Ulid> {
        let document = fixtures::document(company, "Lease, Unit 3B", user.id).await?;
        let id = str::ulid();
        db::query!(
            "INSERT INTO original_files (company_id, version_id, storage_key, sha256, size_bytes, media_type, filename, digitally_signed)
             VALUES ({company}, {id}, (SELECT storage_folder || '/k' FROM companies WHERE id = {company}), repeat('a', 64), 10, {media_type}, 'lease', {mark})"
        )
        .insert()
        .await?;
        db::query!(
            "INSERT INTO versions (company_id, id, document_id, created_by)
             VALUES ({company}, {id}, {document}, {user.id})"
        )
        .insert()
        .await?;
        Ok(id)
    };
    let pdf = "application/pdf";
    let word = "application/vnd.openxmlformats-officedocument.wordprocessingml.document";
    let signed = version(acme, &alice, Some(true), pdf).await?;
    let unchecked = version(acme, &alice, None, pdf).await?;
    let unsigned = version(acme, &alice, Some(false), pdf).await?;
    let letter = version(acme, &alice, None, word).await?;
    let theirs = version(bravo, &bob, Some(false), pdf).await?;
    let theirs_signed = version(bravo, &bob, Some(true), pdf).await?;

    for (id, what) in [(signed, "signed"), (unchecked, "unchecked")] {
        for media_type in [
            pdf,
            "Application/PDF",
            "application/pdf; version=2",
            "application/x-pdf",
        ] {
            refused(derive(acme, id, "preview", media_type).await, what);
            refused(derive(acme, id, "text", media_type).await, what);
        }
        derive(acme, id, "text", "text/plain").await?;
        derive(acme, id, "preview", "image/webp").await?;
    }
    derive(acme, unsigned, "text", pdf).await?;
    derive(acme, letter, "preview", pdf).await?;
    derive(bravo, theirs, "text", pdf).await?;
    refused(derive(bravo, theirs_signed, "text", pdf).await, "theirs");

    Ok(())
}

/// The mark is a fact about the file: only a PDF has one, and nobody
/// changes it, the app's role or the database's owner.
#[laravel::test]
async fn the_mark_never_changes(_app: Application) -> laravel::Result<()> {
    let (acme, alice) = admin_of("Acme Law", "acme").await?;
    let document = fixtures::document(acme, "Lease, Unit 3B", alice.id).await?;
    let version = fixtures::version(acme, document, alice.id).await?;

    let as_app = tenancy::within(acme, async |tx| {
        db::query!(
            tx,
            "UPDATE original_files SET digitally_signed = false WHERE version_id = {version}"
        )
        .update()
        .await
    })
    .await
    .expect_err("the app changed the mark")
    .to_string();
    assert!(
        as_app.contains("permission denied for table original_files"),
        "{as_app}"
    );
    let as_owner = db::transaction(async |tx| {
        db::query!(
            tx,
            "UPDATE original_files SET digitally_signed = false WHERE version_id = {version}"
        )
        .update()
        .await
    })
    .await
    .expect_err("the owner changed the mark")
    .to_string();
    assert!(
        as_owner.contains("original_files is write-once: UPDATE is not allowed"),
        "{as_owner}"
    );

    let id = str::ulid();
    let picture = tenancy::within(acme, async |tx| {
        db::query!(
            tx,
            "INSERT INTO original_files (company_id, version_id, storage_key, sha256, size_bytes, media_type, filename, digitally_signed)
             VALUES ({acme}, {id}, (SELECT storage_folder || '/k' FROM companies WHERE id = {acme}), repeat('a', 64), 10, 'image/png', 'scan.png', false)"
        )
        .insert()
        .await
    })
    .await
    .expect_err("a picture was marked")
    .to_string();
    assert!(
        picture.contains("original_files_only_pdfs_are_checked_for_signatures"),
        "{picture}"
    );

    Ok(())
}

/// The Inbox says a signature is there; an unsigned PDF and a picture say
/// nothing, and a PDF from before the check says nobody looked.
#[laravel::test]
async fn the_inbox_says_a_signature_is_there(app: Application) -> laravel::Result<()> {
    let (acme, alice) = admin_of("Acme Law", "acme").await?;
    for (minute, name, media_type, mark, state) in [
        (1, "signed.pdf", "application/pdf", Some(true), None),
        (2, "unsigned.pdf", "application/pdf", Some(false), None),
        (3, "older.pdf", "application/pdf", None, None),
        (4, "scan.png", "image/png", None, None),
        (
            5,
            "altered.pdf",
            "application/pdf",
            Some(true),
            Some("changed"),
        ),
    ] {
        let document = fixtures::document(acme, name, alice.id).await?;
        let version = str::ulid();
        db::query!(
            "INSERT INTO original_files (company_id, version_id, storage_key, sha256, size_bytes, media_type, filename, digitally_signed, signature_state)
             VALUES ({acme}, {version}, (SELECT storage_folder || '/k' FROM companies WHERE id = {acme}), repeat('a', 64), 10, {media_type}, {name}, {mark}, {state})"
        )
        .insert()
        .await?;
        db::query!(
            "INSERT INTO versions (company_id, id, document_id, created_by)
             VALUES ({acme}, {version}, {document}, {alice.id})"
        )
        .insert()
        .await?;
        let upload = str::ulid();
        db::query!(
            "INSERT INTO uploads (company_id, id, user_id, filename, mime_type, size_bytes, storage_key, s3_upload_id, status, document_id, created_at)
             VALUES ({acme}, {upload}, {alice.id}, {name}, {media_type}, 10, (SELECT storage_folder || '/q' FROM companies WHERE id = {acme}), 'u', 'clean', {document}, now() + make_interval(mins => {minute}))"
        )
        .insert()
        .await?;
    }

    app.get("/inbox")
        .acting_as(&alice)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Inbox")
        .equals("items.0.signature", "signed")
        .equals("items.1.signature", Value::Null)
        .equals("items.2.signature", "not_checked")
        .equals("items.3.signature", Value::Null)
        .equals("items.4.signature", "changed");

    Ok(())
}

/// `file` with `new` in the place of what is at `at`.
fn with(file: &[u8], at: usize, new: &[u8]) -> Vec<u8> {
    let mut file = file.to_vec();
    file[at..at + new.len()].copy_from_slice(new);
    file
}

fn place_of(what: &[u8], file: &[u8]) -> usize {
    file.windows(what.len())
        .position(|there| there == what)
        .expect("in the sample")
}

/// What became of a signed PDF (W14.9, D-227), by the real tool: whatever is
/// changed is noticed, and so is what someone hid where the signature itself
/// is, which the tool alone calls valid.
#[laravel::test]
async fn a_change_after_signing_is_noticed(_app: Application) -> laravel::Result<()> {
    if !tools_ready() {
        return Ok(());
    }
    let sample = |name| {
        let mut all = SIGNED.iter().chain(&UNSIGNED);
        all.find(|(called, _)| *called == name).expect("a sample").1
    };
    let (once, twice) = (sample("signed.pdf"), sample("signed-twice.pdf"));
    let words = place_of(b"opensource", once);
    // The signature is a string of hex digits with zeros behind it.
    let starts = place_of(b"/Contents <", once).max(place_of(b"<30", once)) + 1;
    let ends = starts + place_of(b">", &once[starts..]);
    let hidden = b">/Reason(I agree to pay)/X<";
    let mut added = once.to_vec();
    added.extend_from_slice(b"\n% later\n");
    let mut short = once.to_vec();
    short.truncate(once.len() - 40);

    let config = laravel::config();
    let tools = config.section::<Tools>();
    for (what, file, expected) in [
        ("signed", once.to_vec(), State::Intact),
        ("signed by two", twice.to_vec(), State::Intact),
        ("certified", sample("certified.pdf").to_vec(), State::Intact),
        (
            "compressed",
            sample("signed-compressed.pdf").to_vec(),
            State::Intact,
        ),
        ("added to", added, State::AddedTo),
        ("one byte changed", with(once, words, b"O"), State::Changed),
        (
            "the first of two changed",
            with(twice, place_of(b"opensource", twice), b"O"),
            State::Changed,
        ),
        (
            "the second of two changed",
            with(twice, once.len() + 40, b"9"),
            State::Changed,
        ),
        (
            "words hidden in the signature",
            with(once, ends - hidden.len() - 20, hidden),
            State::Unclear,
        ),
        (
            "a broken signature",
            with(once, starts + 400, b"ffffffff"),
            State::Unclear,
        ),
        ("cut short", short, State::Unclear),
        (
            "with a password",
            sample(NEEDS_A_PASSWORD).to_vec(),
            State::Unclear,
        ),
        (
            "not signed",
            sample("unsigned.pdf").to_vec(),
            State::Unclear,
        ),
        (
            "an empty place to sign",
            sample("unsigned-field.pdf").to_vec(),
            State::Unclear,
        ),
    ] {
        let folder = tempfile::tempdir()?;
        let (copy, said) = (folder.path().join("file"), folder.path().join("said"));
        std::fs::write(&copy, file)?;
        std::fs::create_dir(&said)?;
        assert_eq!(
            signatures::state(tools, &copy, &said).await?,
            expected,
            "{what}"
        );
    }
    Ok(())
}

/// The roadmap's criterion: a tampered signed PDF is told as not intact, from
/// its upload to its Document's page. It is kept like any other.
#[laravel::test(app = app_with_storage)]
async fn a_tampered_signed_pdf_is_shown_as_not_intact(app: Application) -> laravel::Result<()> {
    if !storage_running() || !tools_ready() {
        return Ok(());
    }
    let (company, alice) = admin_of("Acme Law", "acme").await?;
    let folder = fixtures::folder(company, None, "Contracts", false).await?;
    let signed = SIGNED[0].1;
    let tampered = with(signed, place_of(b"opensource", signed), b"O");
    let added = [signed, b"\n% later\n".as_slice()].concat();
    for (name, file, state) in [
        ("signed.pdf", signed, Some("intact")),
        ("added.pdf", added.as_slice(), Some("added_to")),
        ("tampered.pdf", tampered.as_slice(), Some("changed")),
        (NEEDS_A_PASSWORD, SIGNED[3].1, Some("unclear")),
        ("unsigned.pdf", UNSIGNED[0].1, None),
    ] {
        let document = upload(&app, &alice, name, file).await?;
        fixtures::file(company, document, folder).await?;
        app.get(format!("/documents/{document}"))
            .acting_as(&alice)
            .await
            .assert_ok()
            .assert_inertia()
            .equals("versions.all.0.signature", json!(state));
    }
    Ok(())
}

fn app_without_tools() -> Application {
    configure_with_storage()
        .with_envs([("TOOLS_ENGINE", "/nowhere/docker")])
        .create()
}

/// Without the tool nobody can say, so a signed PDF waits as every file does
/// without the scanner, and an unsigned one does not.
#[laravel::test(app = app_without_tools)]
async fn without_the_tool_a_signed_pdf_waits(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let (_, alice) = admin_of("Acme Law", "acme").await?;
    for (name, file, status) in [
        ("signed.pdf", SIGNED[0].1, "quarantined"),
        ("unsigned.pdf", UNSIGNED[0].1, "clean"),
    ] {
        let id = send(&app, &alice, name, file).await?;
        let now: Option<String> = db::query!("SELECT status FROM uploads WHERE id = {id}")
            .scalar()
            .await?;
        assert_eq!(now.as_deref(), Some(status), "{name}");
    }
    let kept: Option<i64> = db::query!("SELECT count(*) FROM original_files")
        .scalar()
        .await?;
    assert_eq!(kept, Some(1));
    Ok(())
}

/// The state is a signed PDF's alone, one of four words, and is never changed.
#[laravel::test]
async fn only_a_signed_pdf_has_a_state(_app: Application) -> laravel::Result<()> {
    let (acme, _) = admin_of("Acme Law", "acme").await?;
    for (signed, state, taken) in [
        (Some(true), Some("intact"), true),
        (Some(true), Some("added_to"), true),
        (Some(true), Some("changed"), true),
        (Some(true), Some("unclear"), true),
        (Some(true), None, true),
        (Some(false), None, true),
        (Some(true), Some("valid"), false),
        (Some(false), Some("intact"), false),
        (None, Some("intact"), false),
    ] {
        let id = str::ulid();
        let written = db::transaction(async |tx| {
            db::query!(
                tx,
                "INSERT INTO original_files (company_id, version_id, storage_key, sha256, size_bytes, media_type, filename, digitally_signed, signature_state)
                 VALUES ({acme}, {id}, (SELECT storage_folder || '/k' FROM companies WHERE id = {acme}), repeat('a', 64), 10, 'application/pdf', 'a.pdf', {signed}, {state})"
            )
            .insert()
            .await
        })
        .await;
        match written {
            Ok(_) => assert!(taken, "{signed:?} {state:?}"),
            Err(error) => {
                assert!(!taken, "{signed:?} {state:?}: {error}");
                let error = error.to_string();
                assert!(
                    error.contains("original_files_only_signed_pdfs_have_a_signature_state"),
                    "{error}"
                );
            }
        }
    }
    Ok(())
}
