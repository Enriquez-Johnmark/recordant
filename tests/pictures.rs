//! W3.6 (D-192): what is shown of a file. The scan worker makes a picture of
//! each page, or its text, in containers that can reach nothing, and says why
//! where it cannot. The app gives a page only to someone who may open that
//! Version at that moment, with its Activity log entry first.

mod support;

use std::fmt::Write;
use std::time::Duration;

use app::activity::VIEW_NOT_LOGGED;
use app::jobs::MakePictures;
use app::ledger::{self, Item};
use app::models::User;
use app::quarantine::Unchecked;
use app::serving::{NOT_AS_STORED, NOT_NOW};
use app::storage::{Folder, Kept, Marks, Storage};
use app::testing::{fixtures, same_text};
use app::trash::Category;
use app::{leaving, tenancy, versions};
use laravel::db;
use laravel::queue;
use laravel::str::Ulid;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use sha2::{Digest, Sha256};
use support::folders::{Office, in_a, office};
use support::storage::{app_with_storage, configure_with_storage, storage_running};
use support::tools::tools_ready;
use support::trash::{lease, trash_document, trash_version};

/// A PDF of `pages` small pages, each a rectangle a little higher than the
/// one before.
fn pdf(pages: usize) -> Vec<u8> {
    let mut objects = vec!["<</Type/Catalog/Pages 2 0 R>>".to_owned(), String::new()];
    let mut kids = String::new();
    for page in 0..pages {
        let number = objects.len() + 1;
        let _ = write!(kids, "{number} 0 R ");
        let drawn = format!("0 0 50 {} re f", page % 20 + 1);
        objects.push(format!(
            "<</Type/Page/Parent 2 0 R/MediaBox[0 0 200 20]/Contents {} 0 R>>",
            number + 1
        ));
        objects.push(format!(
            "<</Length {}>>stream\n{drawn}\nendstream",
            drawn.len()
        ));
    }
    objects[1] = format!("<</Type/Pages/Count {pages}/Kids[{kids}]>>");
    written(&objects)
}

/// Two pages, of which the second never ends: it draws a form ten times, which
/// draws another ten times, and so on, twelve deep.
fn pdf_that_never_ends() -> Vec<u8> {
    let page = |more: &str| format!("<</Type/Page/Parent 2 0 R/MediaBox[0 0 200 20]{more}>>");
    let form = |more: &str, drawn: &str| {
        format!(
            "<</Type/XObject/Subtype/Form/BBox[0 0 200 20]{more}/Length {}>>stream\n{drawn}\nendstream",
            drawn.len()
        )
    };
    let mut objects = vec![
        "<</Type/Catalog/Pages 2 0 R>>".to_owned(),
        "<</Type/Pages/Count 2/Kids[3 0 R 4 0 R]>>".to_owned(),
        page(""),
        page("/Resources<</XObject<</F 5 0 R>>>>/Contents 5 0 R"),
    ];
    for next in 6..18 {
        let more = format!("/Resources<</XObject<</F {next} 0 R>>>>");
        objects.push(form(&more, &"/F Do ".repeat(10)));
    }
    objects.push(form("", "0 0 50 10 re f"));
    written(&objects)
}

/// The file that holds these, numbered from 1.
fn written(objects: &[String]) -> Vec<u8> {
    let mut file = "%PDF-1.4\n".to_owned();
    let mut places = Vec::new();
    for (number, object) in (1..).zip(objects) {
        places.push(file.len());
        let _ = write!(file, "{number} 0 obj\n{object}\nendobj\n");
    }
    let list = file.len();
    let _ = write!(file, "xref\n0 {}\n0000000000 65535 f \n", places.len() + 1);
    for place in &places {
        let _ = writeln!(file, "{place:010} 00000 n ");
    }
    let _ = write!(
        file,
        "trailer<</Size {}/Root 1 0 R>>\nstartxref\n{list}\n%%EOF\n",
        places.len() + 1
    );
    file.into_bytes()
}

/// A Version, and how its pages are asked for.
#[derive(Clone, Copy)]
struct Of {
    document: Ulid,
    id: Ulid,
    number: i32,
}

/// The next Version of company A's Lease, a Draft, with `content` in storage.
async fn stored(
    office: &Office,
    name: &str,
    media_type: &'static str,
    content: &[u8],
) -> laravel::Result<Of> {
    let signed = (media_type == "application/pdf").then_some(false);
    marked(office, name, media_type, content, Marks::clean(signed)).await
}

async fn marked(
    office: &Office,
    name: &str,
    media_type: &'static str,
    content: &[u8],
    marks: Marks,
) -> laravel::Result<Of> {
    let (document, _, _) = lease(office);
    added_to(office, document, name, media_type, content, marks).await
}

async fn added_to(
    office: &Office,
    document: Ulid,
    name: &str,
    media_type: &'static str,
    content: &[u8],
    marks: Marks,
) -> laravel::Result<Of> {
    let company = office.pair.a.company;
    let config = laravel::config();
    let storage = config.section::<Storage>();
    let file = tempfile::NamedTempFile::new()?;
    std::fs::write(file.path(), content)?;
    let folder = tenancy::within(company, async |tx| Folder::of(tx, company).await).await?;
    let size = i64::try_from(content.len())?;
    let stored = storage
        .put_original(
            (&folder, document),
            file.path(),
            hex::encode(Sha256::digest(content)),
            size,
            media_type,
            marks,
        )
        .await?;
    let version = tenancy::within(company, async |tx| {
        let by = Some(office.jose.id);
        versions::add(tx, company, document, &stored, name, by, None).await
    })
    .await?;
    Ok(Of {
        document,
        id: version.id,
        number: version.number,
    })
}

fn job(office: &Office, version: Of) -> MakePictures {
    MakePictures {
        company_id: office.pair.a.company,
        version_id: version.id,
        again: false,
        later: false,
    }
}

/// What is said of the Version's pages: how many it has, how many are there,
/// whether it has more than is shown, and why the rest is not.
async fn said(version: Of) -> laravel::Result<Option<(i32, i32, bool, Option<String>)>> {
    let row = db::query!(
        "SELECT pages, ready, cut, problem FROM previews WHERE version_id = {version.id}"
    )
    .select_one()
    .await?;
    row.map(|row| {
        Ok((
            row.try_get("pages")?,
            row.try_get("ready")?,
            row.try_get("cut")?,
            row.try_get("problem")?,
        ))
    })
    .transpose()
}

/// The pages the Version has, with where each is kept.
async fn pages(version: Of) -> laravel::Result<Vec<(i32, String)>> {
    db::query!(
        "SELECT page, storage_key FROM derived_files
         WHERE version_id = {version.id} AND kind = 'preview' ORDER BY page"
    )
    .select()
    .await?
    .iter()
    .map(|row| Ok((row.try_get("page")?, row.try_get("storage_key")?)))
    .collect()
}

/// How many files storage holds that were made for the company.
async fn in_storage(office: &Office) -> laravel::Result<usize> {
    let company = office.pair.a.company;
    let folder = tenancy::within(company, async |tx| Folder::of(tx, company).await).await?;
    let config = laravel::config();
    let storage = config.section::<Storage>();
    let (found, more) = storage.files_in(&folder, Kept::Derived, None).await?;
    assert!(more.is_none());
    Ok(found.len())
}

async fn get(
    app: &Application,
    office: &Office,
    user: &User,
    version: Of,
    page: i32,
) -> TestResponse {
    let Of {
        document, number, ..
    } = version;
    app.get(format!(
        "/documents/{document}/versions/{number}/pages/{page}"
    ))
    .acting_as(user)
    .with_session(in_a(office))
    .await
}

/// Who opened which Version, by the company's Activity log.
async fn views(office: &Office) -> laravel::Result<Vec<(i64, i32)>> {
    let company = office.pair.a.company;
    db::query!(
        "SELECT actor_id, version FROM activity_log
         WHERE company_id = {company} AND action = 'document.viewed' AND ip IS NOT NULL ORDER BY id"
    )
    .select()
    .await?
    .iter()
    .map(|row| Ok((row.try_get("actor_id")?, row.try_get("version")?)))
    .collect()
}

fn can_run() -> bool {
    storage_running() && tools_ready()
}

#[laravel::test(app = app_with_storage)]
async fn each_page_becomes_a_picture_that_whoever_can_open_it_sees(
    app: Application,
) -> laravel::Result<()> {
    if !can_run() {
        return Ok(());
    }
    let office = office().await?;
    let version = stored(&office, "Lease.pdf", "application/pdf", &pdf(23)).await?;
    assert_eq!(said(version).await?, None);
    app.job(job(&office, version)).await.assert_succeeded();

    assert_eq!(said(version).await?, Some((23, 23, false, None)));
    let kept = pages(version).await?;
    let numbers: Vec<i32> = kept.iter().map(|(page, _)| *page).collect();
    assert_eq!(numbers, (1..=23).collect::<Vec<_>>());

    // Vera, a Viewer, may not download and can look at every page of the
    // Official Version. Turning pages is one entry in the log.
    let company = office.pair.a.company;
    fixtures::grant_person(company, office.contracts, office.vera.id, "view").await?;
    fixtures::state(company, version.id, "official").await?;
    let mut seen = Vec::new();
    for page in [1, 2, 20, 23] {
        let answer = get(&app, &office, &office.vera, version, page).await;
        answer
            .assert_ok()
            .assert_header("content-type", "image/jpeg")
            .assert_header("x-content-type-options", "nosniff")
            .assert_header("content-security-policy", "sandbox; default-src 'none'")
            .assert_header("cache-control", "no-store")
            .assert_header_missing("content-disposition");
        let picture = answer.text();
        assert!(picture.contains("JFIF"), "page {page}");
        assert!(!seen.contains(&picture), "page {page} is another");
        seen.push(picture);
    }
    assert_eq!(views(&office).await?, [(office.vera.id, version.number)]);

    // Once they are there, nothing is made twice.
    app.job(job(&office, version)).await.assert_succeeded();
    assert_eq!(pages(version).await?, kept);
    assert_eq!(in_storage(&office).await?, 23);
    Ok(())
}

#[laravel::test(app = app_with_storage)]
async fn every_kind_is_shown_or_says_why_not(app: Application) -> laravel::Result<()> {
    if !can_run() {
        return Ok(());
    }
    let office = office().await?;
    let sample = |name: &str| std::fs::read(format!("tests/files/formats/{name}"));
    let text = "text/plain; charset=utf-8";
    for (name, count, kind) in [
        ("letter.docx", 1, "image/jpeg"),
        ("sheet.xls", 1, "image/jpeg"),
        ("slide.pptx", 1, "image/jpeg"),
        ("letter.rtf", 1, "image/jpeg"),
        ("two-pages.tiff", 2, "image/jpeg"),
        ("photo.heic", 1, "image/jpeg"),
        ("drawing.svg", 1, "image/png"),
        ("note.txt", 1, text),
        ("list.csv", 1, text),
        ("email.eml", 1, text),
    ] {
        let version = stored(&office, name, "application/x-any", &sample(name)?).await?;
        app.job(job(&office, version)).await.assert_succeeded();
        assert_eq!(
            said(version).await?,
            Some((count, count, false, None)),
            "{name}"
        );
        let answer = get(&app, &office, &office.jose, version, count).await;
        answer.assert_ok().assert_header("content-type", kind);
        // The text of the note, and of the SVG nothing but its picture.
        match name {
            "note.txt" => assert!(answer.text().contains("Peñaflor"), "{name}"),
            "drawing.svg" => assert!(!answer.text().contains("<svg")),
            _ => {}
        }
        get(&app, &office, &office.jose, version, count + 1)
            .await
            .assert_not_found();
    }

    let damaged = b"%PDF-1.7\nnothing of the kind".to_vec();
    for (name, content, problem) in [
        ("archive.zip", sample("archive.zip")?, "kind"),
        ("diagram.vsdx", sample("diagram.vsdx")?, "kind"),
        ("locked.pdf", sample("locked.pdf")?, "password"),
        ("damaged.pdf", damaged, "unreadable"),
        // Came in before programs were refused.
        ("old.exe", b"MZ\x90\0\x03\0\0\0".to_vec(), "kind"),
    ] {
        let version = stored(&office, name, "application/x-any", &content).await?;
        app.job(job(&office, version)).await.assert_succeeded();
        let expected = Some((0, 0, false, Some(problem.to_owned())));
        assert_eq!(said(version).await?, expected, "{name}");
        get(&app, &office, &office.jose, version, 1)
            .await
            .assert_not_found();
    }
    Ok(())
}

/// Nobody could look into it, so nothing of ours is made of it (D-193), and
/// the night does not ask for it either.
#[laravel::test(app = app_with_storage)]
async fn nothing_is_made_of_a_file_nobody_could_check(app: Application) -> laravel::Result<()> {
    if !can_run() {
        return Ok(());
    }
    let office = office().await?;
    let marks = Marks {
        unchecked: Some(Unchecked::Unfinished),
        ..Marks::clean(Some(false))
    };
    let kind = "application/pdf";
    let unchecked = marked(&office, "Plan.pdf", kind, &pdf(1), marks).await?;
    let damaged = stored(&office, "Lease.pdf", kind, &pdf(1)).await?;
    let infected = stored(&office, "Permit.pdf", kind, &pdf(1)).await?;
    db::query!(
        "INSERT INTO virus_checks (company_id, version_id, checked_at, virus, found_at)
         VALUES ({office.pair.a.company}, {infected.id}, now(), 'Eicar', now())"
    )
    .insert()
    .await?;
    db::query!(
        "INSERT INTO fixity_checks (company_id, version_id, checked_at, outcome)
         VALUES ({office.pair.a.company}, {damaged.id}, now(), 'changed')"
    )
    .insert()
    .await?;
    for version in [unchecked, damaged, infected] {
        app.job(job(&office, version)).await.assert_succeeded();
        assert_eq!(said(version).await?, None);
    }
    assert_eq!(in_storage(&office).await?, 0);

    let queue = queue::fake();
    app.travel(2.hours());
    app.command("previews:make").await.assert_successful();
    let asked = queue.pushed::<MakePictures>();
    assert!(!asked.is_empty());
    assert!(
        asked
            .iter()
            .all(|job| ![unchecked.id, damaged.id, infected.id].contains(&job.version_id))
    );
    Ok(())
}

/// A subject may hold a line break in disguise: what follows it is no line of
/// ours, such as who sent it.
#[laravel::test(app = app_with_storage)]
async fn an_email_cannot_pass_its_subject_off_as_a_sender(app: Application) -> laravel::Result<()> {
    if !can_run() {
        return Ok(());
    }
    let office = office().await?;
    let email = b"Subject: =?utf-8?q?Lease=0D=0AFrom:_The_Bank_=3Cinfo@bank.test=3E?=\r\nFrom: Ana <ana@delacruz.test>\r\nTo: Ben <ben@delacruz.test>\r\nMIME-Version: 1.0\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nPlease sign.\r\n";
    let version = stored(&office, "Lease.eml", "message/rfc822", email).await?;
    app.job(job(&office, version)).await.assert_succeeded();
    let text = get(&app, &office, &office.jose, version, 1).await.text();
    let senders: Vec<&str> = text
        .lines()
        .filter(|line| line.starts_with("From:"))
        .collect();
    assert_eq!(senders, ["From: Ana <ana@delacruz.test>"]);
    assert!(text.contains("The Bank") && text.contains("Please sign."));
    Ok(())
}

#[laravel::test(app = app_with_storage)]
async fn a_very_long_file_shows_its_first_200_pages(app: Application) -> laravel::Result<()> {
    if !can_run() {
        return Ok(());
    }
    let office = office().await?;
    let version = stored(&office, "Annex.pdf", "application/pdf", &pdf(201)).await?;
    app.job(job(&office, version)).await.assert_succeeded();
    assert_eq!(said(version).await?, Some((201, 200, true, None)));
    assert_eq!(pages(version).await?.len(), 200);
    // As for one that is done.
    app.job(job(&office, version)).await.assert_succeeded();
    assert_eq!(in_storage(&office).await?, 200);
    Ok(())
}

#[laravel::test(app = app_with_storage)]
async fn another_attempt_goes_on_where_the_last_one_stopped(
    app: Application,
) -> laravel::Result<()> {
    if !can_run() {
        return Ok(());
    }
    let office = office().await?;
    let version = stored(&office, "Lease.pdf", "application/pdf", &pdf(23)).await?;
    app.job(job(&office, version)).await.assert_succeeded();
    let all = pages(version).await?;
    let stop_at_20 = async |problem: Option<&str>| {
        db::query!("DELETE FROM derived_files WHERE version_id = {version.id} AND page > 20")
            .delete()
            .await?;
        db::query!(
            "UPDATE previews SET ready = 20, problem = {problem} WHERE version_id = {version.id}"
        )
        .update()
        .await
    };

    stop_at_20(None).await?;
    app.job(job(&office, version)).await.assert_succeeded();
    assert_eq!(said(version).await?, Some((23, 23, false, None)));
    let now = pages(version).await?;
    assert_eq!(now[..20], all[..20]);
    assert_eq!(now.len(), 23);
    assert_ne!(now[20..], all[20..]);

    // What could not be shown stays so until someone asks for it again.
    stop_at_20(Some("took_too_long")).await?;
    app.job(job(&office, version)).await.assert_succeeded();
    let stopped = Some((23, 20, false, Some("took_too_long".to_owned())));
    assert_eq!(said(version).await?, stopped);
    let again = MakePictures {
        again: true,
        ..job(&office, version)
    };
    app.job(again).await.assert_succeeded();
    assert_eq!(said(version).await?, Some((23, 23, false, None)));
    Ok(())
}

/// The tools get two seconds for a task, where they have minutes otherwise.
fn app_in_a_hurry() -> Application {
    configure_with_storage()
        .with_env("TOOLS_SECONDS", "2")
        .create()
}

/// W3.4: a file that makes a tool hang is stopped at the limit and marked. The
/// pages before the one that hangs are shown.
#[laravel::test(app = app_in_a_hurry)]
async fn a_page_that_never_ends_is_given_up(app: Application) -> laravel::Result<()> {
    if !can_run() {
        return Ok(());
    }
    let office = office().await?;
    let file = pdf_that_never_ends();
    let version = stored(&office, "Plan.pdf", "application/pdf", &file).await?;
    app.job(job(&office, version)).await.assert_succeeded();
    let given_up = Some((2, 1, false, Some("took_too_long".to_owned())));
    assert_eq!(said(version).await?, given_up);
    get(&app, &office, &office.jose, version, 1)
        .await
        .assert_ok();
    get(&app, &office, &office.jose, version, 2)
        .await
        .assert_not_found();
    Ok(())
}

/// Its Document went while its pages were drawn: none of them stays.
#[laravel::test(app = app_with_storage)]
async fn a_file_deleted_meanwhile_leaves_no_picture(app: Application) -> laravel::Result<()> {
    if !can_run() {
        return Ok(());
    }
    let office = office().await?;
    let version = stored(&office, "Lease.pdf", "application/pdf", &pdf(20)).await?;
    let gone = async {
        while said(version).await?.is_none() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        db::query!("DELETE FROM previews WHERE version_id = {version.id}")
            .delete()
            .await?;
        db::query!("UPDATE version_states SET trashed_at = now(), trashed_by = {office.jose.id} WHERE version_id = {version.id}")
            .update()
            .await?;
        let company = office.pair.a.company;
        tenancy::within(company, async |tx| {
            ledger::note(tx, company, Item::Version(version.id), Category::CleanUp).await?;
            db::query!(
                tx,
                "SELECT storage_key FROM purge_trashed_version({version.id}, false)"
            )
            .select()
            .await
            .map(drop)
        })
        .await
    };
    let (made, gone) = tokio::join!(app.job(job(&office, version)), gone);
    gone?;
    made.assert_succeeded();
    assert_eq!(said(version).await?, None);
    assert_eq!(in_storage(&office).await?, 0);
    // And one that is gone before its turn is no error.
    app.job(job(&office, version)).await.assert_succeeded();
    Ok(())
}

#[laravel::test(app = app_with_storage)]
async fn a_page_is_given_as_its_file_is(app: Application) -> laravel::Result<()> {
    if !can_run() {
        return Ok(());
    }
    let office = office().await?;
    let company = office.pair.a.company;
    let version = stored(&office, "Note.txt", "text/plain", b"the Lease of 2026").await?;
    app.job(job(&office, version)).await.assert_succeeded();
    get(&app, &office, &office.jose, version, 1)
        .await
        .assert_ok()
        .assert_see("the Lease of 2026");

    fixtures::grant_person(company, office.contracts, office.vera.id, "view").await?;
    // With View a Draft is the same as no Version at all.
    let none = Of {
        number: 9,
        ..version
    };
    let nowhere = same_text(&get(&app, &office, &office.vera, none, 1).await);
    let hidden = get(&app, &office, &office.vera, version, 1).await;
    hidden.assert_not_found();
    let nowhere = nowhere.replace("\\/9\\/pages", "\\/3\\/pages");
    assert_eq!(same_text(&hidden), nowhere);
    // Nor one of another Folder, to someone who works for both companies.
    let theirs = Of {
        document: *office.pair.b.documents.last().expect("B's Lease"),
        number: 1,
        ..version
    };
    for (user, of) in [(&office.pair.both, theirs), (&office.pia, theirs)] {
        get(&app, &office, user, of, 1).await.assert_not_found();
    }

    let before = views(&office).await?;
    let nothing = async |why: &str| {
        let answer = get(&app, &office, &office.pair.both, version, 1).await;
        answer.assert_status(503).assert_see(why);
        assert!(!answer.text().contains("the Lease of 2026"));
        Ok::<_, laravel::Error>(())
    };
    // The log cannot be written.
    db::query!("REVOKE INSERT ON activity_log FROM recordant_app")
        .statement()
        .await?;
    nothing(VIEW_NOT_LOGGED).await?;
    db::query!("GRANT INSERT ON activity_log TO recordant_app")
        .statement()
        .await?;
    // The file is no longer what was stored (D-196).
    db::query!(
        "INSERT INTO fixity_checks (company_id, version_id, checked_at, outcome) VALUES ({company}, {version.id}, now(), 'changed')"
    )
    .insert()
    .await?;
    nothing(NOT_AS_STORED).await?;
    db::query!("DELETE FROM fixity_checks WHERE version_id = {version.id}")
        .delete()
        .await?;
    // Storage does not give it.
    let (_, key) = pages(version).await?.remove(0);
    let config = laravel::config();
    config.section::<Storage>().drop_derived(&key).await?;
    nothing(NOT_NOW).await?;
    assert_eq!(views(&office).await?, before);

    trash_version(company, version.id, office.jose.id).await?;
    get(&app, &office, &office.jose, version, 1)
        .await
        .assert_not_found();
    let next = stored(&office, "Note.txt", "text/plain", b"another").await?;
    app.job(job(&office, next)).await.assert_succeeded();
    trash_document(company, next.document, office.jose.id).await?;
    get(&app, &office, &office.jose, next, 1)
        .await
        .assert_not_found();
    Ok(())
}

/// Files that were here before, and those whose job was lost.
#[laravel::test]
async fn what_has_no_pictures_yet_is_asked_for(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let office = office().await?;
    let (a, b) = (office.pair.a.company, office.pair.b.company);
    let (document, _, _) = lease(&office);
    let by = office.jose.id;
    let mut of = Vec::new();
    for state in ["none", "half", "done", "cut", "stopped"] {
        let version = fixtures::version(a, document, by).await?;
        let row = match state {
            "half" => Some((30, 20, None)),
            "done" => Some((3, 3, None)),
            "cut" => Some((300, 200, None)),
            "stopped" => Some((0, 0, Some("password"))),
            _ => None,
        };
        if let Some((pages, ready, problem)) = row {
            db::query!(
                "INSERT INTO previews (company_id, version_id, pages, ready, problem)
                 VALUES ({a}, {version}, {pages}, {ready}, {problem})"
            )
            .insert()
            .await?;
        }
        of.push(version);
    }
    // A file that has just arrived has its job.
    app.command("previews:make").await.assert_successful();
    queue.assert_not_pushed::<MakePictures>();
    app.travel(2.hours());
    let asked = |version: Ulid, again: bool| {
        let pushed = queue.pushed::<MakePictures>();
        pushed
            .iter()
            .filter(|job| job.version_id == version && job.again == again)
            .count()
    };
    let of_b = || {
        let pushed = queue.pushed::<MakePictures>();
        pushed.iter().filter(|job| job.company_id == b).count()
    };

    app.command(&format!("previews:make {a}"))
        .await
        .assert_successful();
    let found: Vec<usize> = of.iter().map(|version| asked(*version, false)).collect();
    assert_eq!(found, [1, 1, 0, 0, 0]);
    queue.assert_pushed_where::<MakePictures>(|job| job.later && job.queue() == "pictures-later");
    assert_eq!(of_b(), 0);

    app.command(&format!("previews:make {a} --again"))
        .await
        .assert_successful();
    let found: Vec<usize> = of.iter().map(|version| asked(*version, true)).collect();
    assert_eq!(found, [1, 1, 0, 0, 1]);

    app.command("previews:make").await.assert_successful();
    assert!(of_b() > 0);
    // Nothing is made for a company that is leaving (D-200).
    let before = of_b();
    leaving::set(b, true).await?;
    app.command("previews:make").await.assert_successful();
    assert_eq!(of_b(), before);
    app.command("previews:make nobody")
        .await
        .assert_exit_code(1)
        .assert_error_output_contains("No company has the id nobody.");
    Ok(())
}

#[laravel::test]
async fn that_happens_every_night(app: Application) {
    app.command("schedule:list")
        .await
        .assert_successful()
        .assert_output_contains("15 20 * * *")
        .assert_output_contains("previews:make");
}

/// A file in the Inbox is shown before it is filed (W3.7), to whoever sees it
/// there and to nobody else, each time with its entry (D-060).
#[laravel::test(app = app_with_storage)]
async fn a_file_in_the_inbox_is_shown_to_who_can_file_it(app: Application) -> laravel::Result<()> {
    if !can_run() {
        return Ok(());
    }
    let office = office().await?;
    let company = office.pair.a.company;
    let (jose, pia, maria) = (&office.jose, &office.pia, &office.pair.both);
    let item = fixtures::document(company, "Note.txt", jose.id).await?;
    let marks = Marks::clean(None);
    let of = added_to(
        &office,
        item,
        "Note.txt",
        "text/plain",
        b"the Lease of 2026",
        marks,
    )
    .await?;
    fixtures::upload(company, jose.id, "Note.txt", "clean", Some(item)).await?;
    let page = async |user: &User, item: Ulid, page: i32| {
        app.get(format!("/inbox/{item}/pages/{page}"))
            .acting_as(user)
            .with_session(in_a(&office))
            .await
    };
    // Not drawn yet: the page says so, and asks again.
    page(jose, item, 1).await.assert_not_found();
    let inbox = async || {
        app.get("/inbox")
            .acting_as(jose)
            .with_session(in_a(&office))
            .await
    };
    inbox()
        .await
        .assert_inertia()
        .equals("items.1.document_id", item.to_string())
        .equals("items.1.preview", serde_json::Value::Null);
    app.job(job(&office, of)).await.assert_succeeded();
    inbox()
        .await
        .assert_inertia()
        .equals("items.1.preview.ready", 1);

    for user in [jose, maria] {
        page(user, item, 1)
            .await
            .assert_ok()
            .assert_see("the Lease of 2026");
    }
    let views = async || -> laravel::Result<Vec<i64>> {
        db::query!(
            "SELECT actor_id FROM activity_log WHERE action = 'document.viewed' AND subject_id = {item} ORDER BY id"
        )
        .select()
        .await?
        .iter()
        .map(|row| row.try_get("actor_id"))
        .collect()
    };
    assert_eq!(views().await?, [jose.id, maria.id]);

    // A colleague, the other company's, a page it has not, what is filed.
    page(pia, item, 1).await.assert_not_found();
    let theirs = office.pair.b.documents[0];
    page(maria, theirs, 1).await.assert_not_found();
    page(jose, item, 2).await.assert_not_found();
    // Nor one that has no file.
    let empty = fixtures::document(company, "Empty", jose.id).await?;
    page(jose, empty, 1).await.assert_not_found();
    let filed = lease(&office).0;
    page(jose, filed, 1).await.assert_not_found();
    // Out of the Inbox, it is not shown there either.
    db::query!("UPDATE documents SET put_aside_at = now(), put_aside_by = {jose.id}, put_aside_for = 'not_needed' WHERE id = {item}")
        .update()
        .await?;
    page(jose, item, 1).await.assert_not_found();
    assert_eq!(views().await?.len(), 2);
    Ok(())
}
