//! W4.1 (D-201): the text of every file, page by page: read on our own
//! servers, kept beside the file and never in it.

mod support;

use app::jobs::{ReadMissing, ReadVersion};
use app::reading::{self, How, Turn};
use app::search::Postgres;
use app::storage::Marks;
use app::tenancy;
use app::testing::{fixtures, look_alike};
use app::tools::Tools;
use laravel::db;
use laravel::queue;
use laravel::str::Ulid;
use laravel::testing::prelude::*;
use support::arriving::{scan, sent};
use support::reading::{
    AN_HOUR, pages, progress, read, read_whole, sample, storage, tools, version_of,
};
use support::search::titles;
use support::storage::{app_with_storage, configure_with_storage, storage_running};
use support::tools::tools_ready;
use tempfile::TempDir;

/// The stored file, as storage has it now.
async fn stored(version: Ulid) -> laravel::Result<Vec<u8>> {
    let key: Option<String> =
        db::query!("SELECT storage_key FROM original_files WHERE version_id = {version}")
            .scalar()
            .await?;
    let body = storage().original(&key.expect("a key")).await?;
    let content = body.expect("the file").collect().await;
    Ok(content
        .map_err(app::storage::s3_error)?
        .into_bytes()
        .to_vec())
}

const PDF: &str = "application/pdf";

#[test]
fn every_kind_we_show_is_read_and_no_other() {
    for (kind, expected) in [
        (PDF, Some(How::Pdf)),
        ("application/msword", Some(How::Office("doc"))),
        ("application/vnd.ms-excel", Some(How::Office("xls"))),
        ("application/vnd.ms-powerpoint", Some(How::Office("ppt"))),
        ("application/rtf", Some(How::Office("rtf"))),
        ("application/vnd.visio", Some(How::Office("vsd"))),
        ("image/heif", Some(How::Photo)),
        ("text/csv", Some(How::Words)),
        ("message/rfc822", Some(How::Email)),
        ("application/vnd.jgraph.mxfile", Some(How::Diagram)),
        ("image/svg+xml", None),
        ("application/zip", None),
        ("image/vnd.dwg", None),
        ("application/x-ole-storage", None),
    ] {
        assert_eq!(reading::how(kind), expected, "{kind}");
    }
}

/// A page with words of its own, a scanned one in Filipino and an empty one:
/// each is read the way it needs, and the file stays as it came.
#[laravel::test(app = app_with_storage)]
async fn a_scanned_page_is_read_and_the_file_stays(_app: Application) -> laravel::Result<()> {
    if !storage_running() || !tools_ready() {
        return Ok(());
    }
    let pair = look_alike::create().await?;
    let mixed = sample("reading/mixed.pdf");
    let version = version_of(&pair, &mixed, PDF, Marks::clean(Some(false))).await?;
    assert_eq!(read(&pair, version).await?, Turn::Over);

    assert_eq!(progress(version).await?, read_whole(3));
    let pages = pages(version).await?;
    let [(own, from, sure), (seen, picture, how_sure), empty] = pages.as_slice() else {
        panic!("three pages: {pages:?}");
    };
    // The page with words was not read as a picture.
    assert_eq!((from.as_str(), sure), ("file", &None));
    assert!(own.contains("KASUNDUAN SA PAGPAPAUPA"), "{own}");
    assert_eq!(picture, "picture");
    assert!(how_sure.is_some_and(|sure| sure >= 80), "{how_sure:?}");
    for words in [
        "KASUNDUAN SA PAGPAPAUPA",
        "ika-14 ng Marso 2026",
        "Barangay Poblacion",
    ] {
        assert!(seen.contains(words), "{words} in {seen}");
    }
    assert_eq!(empty, &(String::new(), "nothing".to_owned(), None));
    assert_eq!(stored(version).await?, mixed);

    // Once is enough: nothing is even started.
    let mut none = tools();
    none.engine = "/nonexistent/docker".to_owned();
    let of = (pair.a.company, version);
    let again = reading::read(&storage(), &none, of, AN_HOUR).await?;
    assert_eq!(again, Turn::Over);
    assert_eq!(self::pages(version).await?.len(), 3);
    Ok(())
}

/// What stands where on a page: the words, where they begin across and down,
/// which way they run, how long and how tall they are.
type Place = (String, f64, f64, f64, f64, f64);

async fn places(version: Ulid) -> laravel::Result<Vec<Place>> {
    let places: Option<String> =
        db::query!("SELECT places::text FROM page_places WHERE version_id = {version}")
            .scalar()
            .await?;
    Ok(serde_json::from_str(&places.expect("one page"))?)
}

/// Two words on a page that is white otherwise, too little for the reader at
/// first: it finds them, and says where they stand on the page.
#[laravel::test(app = app_with_storage)]
async fn two_words_on_a_white_page_are_read(_app: Application) -> laravel::Result<()> {
    if !storage_running() || !tools_ready() {
        return Ok(());
    }
    let pair = look_alike::create().await?;
    let sheet = sample("reading/annex.jpg");
    let version = version_of(&pair, &sheet, "image/jpeg", Marks::clean(None)).await?;
    read(&pair, version).await?;
    assert_eq!(pages(version).await?[0].0, "Annex A");
    // They begin 700 across and 1,536 down on a picture 1,654 wide, in
    // ten-thousandths of that, with a little room around them.
    let places = places(version).await?;
    let [(_, x, y, ..)] = places.as_slice() else {
        panic!("one piece: {places:?}");
    };
    assert!((x - 4_232.0).abs() < 130.0, "{x} across");
    assert!((y - 9_287.0).abs() < 130.0, "{y} down");
    Ok(())
}

/// The reader makes a large picture smaller before it looks, and still says
/// where the words stand on the picture itself: the same page twice, once as
/// large as a scanner makes it.
#[laravel::test(app = app_with_storage)]
async fn words_stand_where_they_are_however_large_the_picture(
    _app: Application,
) -> laravel::Result<()> {
    if !storage_running() || !tools_ready() {
        return Ok(());
    }
    let pair = look_alike::create().await?;
    let at = async |size: &str| -> laravel::Result<Vec<Place>> {
        let photo = sample(&format!("reading/invoice-{size}.jpg"));
        let version = version_of(&pair, &photo, "image/jpeg", Marks::clean(None)).await?;
        read(&pair, version).await?;
        places(version).await
    };
    let (small, large) = (at("straight").await?, at("full-size").await?);
    let mut same = 0;
    for (words, x, y, ..) in &small {
        let of_both = |place: &&Place| place.0 == *words && (place.2 - y).abs() < 2_000.0;
        let Some((_, x_too, y_too, ..)) = large.iter().find(of_both) else {
            continue;
        };
        for (one, other) in [(x, x_too), (y, y_too)] {
            assert!((one - other).abs() < 100.0, "{words}: {one} and {other}");
        }
        same += 1;
    }
    assert!(
        same >= 10,
        "{same} pieces are the same: {small:?} {large:?}"
    );
    Ok(())
}

/// W9.4 (D-211): a page the reader was unsure of, and a file it found no
/// words in, are told to whoever sees the Version, and in the Inbox. A good
/// scan, and the empty back of one, are not.
#[laravel::test(app = app_with_storage)]
async fn a_page_that_was_hard_to_read_is_told(_app: Application) -> laravel::Result<()> {
    if !storage_running() || !tools_ready() {
        return Ok(());
    }
    let pair = look_alike::create().await?;
    let how = async |file: &str, kind: &'static str| -> laravel::Result<(Vec<i32>, bool)> {
        let signed = (kind == PDF).then_some(false);
        let version = version_of(&pair, &sample(file), kind, Marks::clean(signed)).await?;
        read(&pair, version).await?;
        let read = tenancy::within(pair.a.company, async |tx| {
            reading::how_read(tx, &[version]).await
        });
        let read = read.await?.remove(&version).expect("it was read");
        Ok((read.hard_pages, read.no_words))
    };
    const JPEG: &str = "image/jpeg";
    for (file, kind, told) in [
        ("reading/invoice-straight.jpg", JPEG, (vec![], false)),
        ("reading/invoice-photo.jpg", JPEG, (vec![], false)),
        // Two words in five are lost.
        ("reading/invoice-blurred.jpg", JPEG, (vec![1], false)),
        ("reading/invoice-unreadable.jpg", JPEG, (vec![], true)),
        // A page of words, a scan and an empty one.
        ("reading/mixed.pdf", PDF, (vec![], false)),
    ] {
        assert_eq!(how(file, kind).await?, told, "{file}");
    }
    Ok(())
}

/// What was read is found by search, a scan in Filipino and one in English
/// alike (W4.4, D-204).
#[laravel::test(app = app_with_storage)]
async fn what_was_read_is_found(_app: Application) -> laravel::Result<()> {
    if !storage_running() || !tools_ready() {
        return Ok(());
    }
    let pair = look_alike::create().await?;
    let (company, maria) = (pair.a.company, pair.both.id);
    let general = fixtures::folder(company, None, "Scans", false).await?;
    for (title, file, typed) in [
        ("Kasunduan", "reading/scan.jpg", "dalawang deposito"),
        ("Bill", "reading/invoice-straight.jpg", "cement 29,400"),
    ] {
        let version = version_of(&pair, &sample(file), "image/jpeg", Marks::clean(None)).await?;
        db::query!(
            "UPDATE documents SET title = {title}, status = 'filed', filed_at = now(), filed_by = {maria}, folder_id = {general}
             WHERE id = (SELECT document_id FROM versions WHERE id = {version})"
        )
        .update()
        .await?;
        let nothing = titles(&Postgres, company, maria, typed).await?;
        assert_eq!(nothing, [""; 0], "before it is read");
        read(&pair, version).await?;
        assert_eq!(titles(&Postgres, company, maria, typed).await?, [title]);
    }
    Ok(())
}

/// A signed scan: its text is kept beside it, and not a byte of it changes.
#[laravel::test(app = app_with_storage)]
async fn a_signed_scan_keeps_its_every_byte(app: Application) -> laravel::Result<()> {
    if !storage_running() || !tools_ready() {
        return Ok(());
    }
    let pair = look_alike::create().await?;
    let mut signed = sample("reading/scan.pdf");
    signed.extend_from_slice(b"\n% /Type /Sig /ByteRange [0 10 20 30]\n");
    let upload = sent(pair.a.company, &pair.both, "Kasunduan.pdf", &signed, None).await?;
    let sent_on = queue::fake();
    app.job(scan(pair.a.company, upload))
        .await
        .assert_succeeded();
    let row = db::query!(
        "SELECT o.version_id, o.digitally_signed FROM uploads u
         JOIN versions v ON v.document_id = u.document_id
         JOIN original_files o ON o.version_id = v.id WHERE u.id = {upload}"
    )
    .select_one()
    .await?
    .expect("a Version");
    let version: Ulid = row.try_get("version_id")?;
    assert_eq!(row.try_get::<Option<bool>>("digitally_signed")?, Some(true));

    // The scan sent it to be read, in the queue behind its own.
    sent_on.assert_pushed_where::<ReadVersion>(|job| {
        job.company_id == pair.a.company && job.version_id == version && !job.later
    });
    app.job(ReadVersion {
        company_id: pair.a.company,
        version_id: version,
        later: false,
    })
    .await
    .assert_succeeded();
    let pages = pages(version).await?;
    assert_eq!(pages.len(), 1);
    assert!(pages[0].0.contains("NAGPAPAUPA"), "{pages:?}");
    assert_eq!(stored(version).await?, signed);
    let derived: Option<i64> = db::query!("SELECT count(*) FROM derived_files")
        .scalar()
        .await?;
    assert_eq!(derived, Some(0));
    Ok(())
}

/// How many of the words `said` has in the order of `written`, in hundredths.
fn in_order(written: &str, said: &str) -> usize {
    let said: Vec<_> = said.split_whitespace().collect();
    let mut row = vec![0; said.len() + 1];
    for word in written.split_whitespace() {
        let mut before = 0;
        for (at, other) in said.iter().enumerate() {
            let here = row[at + 1];
            row[at + 1] = if word == *other {
                before + 1
            } else {
                here.max(row[at])
            };
            before = here;
        }
    }
    row[said.len()] * 100 / written.split_whitespace().count()
}

/// W4.2 (D-202): however a page lay on the scanner, its lines are read from
/// the top down, and an amount stays beside what it is for.
#[laravel::test(app = app_with_storage)]
async fn a_page_reads_the_same_however_it_lay(_app: Application) -> laravel::Result<()> {
    if !storage_running() || !tools_ready() {
        return Ok(());
    }
    let pair = look_alike::create().await?;
    let written = String::from_utf8(sample("reading/invoice.txt"))?;
    for lay in ["straight", "askew", "upside-down", "on-its-side", "photo"] {
        let photo = sample(&format!("reading/invoice-{lay}.jpg"));
        let version = version_of(&pair, &photo, "image/jpeg", Marks::clean(None)).await?;
        read(&pair, version).await?;
        let pages = pages(version).await?;
        let (said, from, sure) = &pages[0];
        let right = in_order(&written, said);
        assert!(right >= 90, "{lay}: {right}% of {said}");
        assert!(
            said.lines()
                .any(|line| line.contains("cement") && line.contains("29,400.00")),
            "{lay}: {said}"
        );
        assert_eq!(from, "picture");
        assert!(sure.is_some_and(|sure| sure >= 90), "{lay}: {sure:?}");
    }
    Ok(())
}

/// Word, Excel and PowerPoint files, photos, emails, lists and diagrams.
#[laravel::test(app = app_with_storage)]
async fn each_kind_gives_its_words(_app: Application) -> laravel::Result<()> {
    if !storage_running() || !tools_ready() {
        return Ok(());
    }
    let pair = look_alike::create().await?;
    let office = |kind: &str| format!("application/vnd.openxmlformats-officedocument.{kind}");
    let word = office("wordprocessingml.document").leak();
    let excel = office("spreadsheetml.sheet").leak();
    let slides = office("presentationml.presentation").leak();
    for (file, kind, count, words, from) in [
        ("formats/letter.docx", &*word, 1, "", "file"),
        ("formats/sheet.xlsx", &*excel, 1, "", "file"),
        ("formats/slide.pptx", &*slides, 1, "", "file"),
        (
            "reading/scan.jpg",
            "image/jpeg",
            1,
            "dalawang buwang deposito",
            "picture",
        ),
        (
            "reading/two-scans.tiff",
            "image/tiff",
            2,
            "SERVICE INVOICE",
            "picture",
        ),
        (
            "formats/email.eml",
            "message/rfc822",
            1,
            "Subject: Signed lease",
            "file",
        ),
        ("formats/list.csv", "text/csv", 1, "", "file"),
        (
            "formats/diagram.vsdx",
            "application/vnd.ms-visio.drawing",
            1,
            "Approve invoice",
            "file",
        ),
        (
            "formats/diagram.drawio",
            "application/vnd.jgraph.mxfile",
            1,
            "Approve invoice",
            "file",
        ),
    ] {
        let version = version_of(&pair, &sample(file), kind, Marks::clean(None)).await?;
        assert_eq!(read(&pair, version).await?, Turn::Over, "{file}");
        assert_eq!(progress(version).await?, read_whole(count), "{file}");
        let pages = pages(version).await?;
        assert!(pages[0].0.contains(words), "{file}: {pages:?}");
        assert!(!pages[0].0.is_empty(), "{file}: {pages:?}");
        assert_eq!(pages[0].1, from, "{file}");
    }
    Ok(())
}

fn app_with_short_turns() -> Application {
    configure_with_storage()
        .with_env("READING_SECONDS", "0")
        .create()
}

/// A long file is read in turns, each going on where the last one stopped.
#[laravel::test(app = app_with_short_turns)]
async fn a_long_file_is_read_in_turns(app: Application) -> laravel::Result<()> {
    if !storage_running() || !tools_ready() {
        return Ok(());
    }
    let pair = look_alike::create().await?;
    let twelve = sample("reading/twelve.pdf");
    let version = version_of(&pair, &twelve, PDF, Marks::clean(Some(false))).await?;
    let job = || ReadVersion {
        company_id: pair.a.company,
        version_id: version,
        later: false,
    };
    let sent_on = queue::fake();
    app.job(job()).await.assert_succeeded();
    sent_on.assert_pushed_where::<ReadVersion>(|job| job.version_id == version);
    let so_far = Some(("reading".to_owned(), Some(12), 10, None));
    assert_eq!(progress(version).await?, so_far);

    app.job(job()).await.assert_succeeded();
    sent_on.assert_pushed_times::<ReadVersion>(1);
    assert_eq!(progress(version).await?, read_whole(12));
    for (number, (words, ..)) in (1..).zip(pages(version).await?) {
        let start = format!("Page {number} of the lease");
        assert!(words.starts_with(&start), "{number}: {words}");
    }
    Ok(())
}

/// A file nothing can be read of says why, and is not tried for ever.
#[laravel::test(app = app_with_storage)]
async fn a_file_that_cannot_be_read_says_why(_app: Application) -> laravel::Result<()> {
    if !storage_running() || !tools_ready() {
        return Ok(());
    }
    let pair = look_alike::create().await?;
    let marks = Marks::clean(Some(false));
    for (content, why) in [
        (sample("formats/locked.pdf"), "needs_password"),
        (b"%PDF-1.4 and nothing more".to_vec(), "unreadable"),
    ] {
        let version = version_of(&pair, &content, PDF, marks).await?;
        for _ in 0..2 {
            assert_eq!(read(&pair, version).await?, Turn::Over);
            let failed = Some(("failed".to_owned(), None, 0, Some(why.to_owned())));
            assert_eq!(progress(version).await?, failed);
        }
        assert_eq!(pages(version).await?, []);
    }
    Ok(())
}

/// A PDF with a page for each of `texts`, which are plain letters.
fn typed(texts: &[String]) -> Vec<u8> {
    let kids: Vec<String> = (0..texts.len())
        .map(|at| format!("{} 0 R", 4 + at * 2))
        .collect();
    let mut objects = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        format!(
            "<< /Type /Pages /Count {} /Kids [{}] >>",
            texts.len(),
            kids.join(" ")
        ),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_owned(),
    ];
    for (at, text) in texts.iter().enumerate() {
        let shown = format!("BT /F1 8 Tf 40 780 Td ({text}) Tj ET");
        objects.push(format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Resources << /Font << /F1 3 0 R >> >> /Contents {} 0 R >>",
            5 + at * 2
        ));
        objects.push(format!(
            "<< /Length {} >>\nstream\n{shown}\nendstream",
            shown.len()
        ));
    }
    let (mut pdf, mut places) = ("%PDF-1.4\n".to_owned(), String::new());
    for (number, object) in (1..).zip(&objects) {
        places += &format!("{:010} 00000 n \n", pdf.len());
        pdf += &format!("{number} 0 obj\n{object}\nendobj\n");
    }
    let (size, table) = (objects.len() + 1, pdf.len());
    pdf += &format!(
        "xref\n0 {size}\n0000000000 65535 f \n{places}trailer\n<< /Size {size} /Root 1 0 R >>\nstartxref\n{table}\n%%EOF\n"
    );
    pdf.into_bytes()
}

/// A page with a hundred letters of its own is not read as a picture, and one
/// with one less is. Only the second is counted.
#[laravel::test(app = app_with_storage)]
async fn a_hundred_letters_are_enough_of_its_own(_app: Application) -> laravel::Result<()> {
    if !storage_running() || !tools_ready() {
        return Ok(());
    }
    let pair = look_alike::create().await?;
    // Nine letters and digits each time.
    let less = "Contract 1 ".repeat(11);
    let file = typed(&[format!("{less}A"), less]);
    let version = version_of(&pair, &file, PDF, Marks::clean(Some(false))).await?;
    let (place, tools) = engine_refusing("nothing")?;
    let of = (pair.a.company, version);
    let turn = reading::read(&storage(), &tools, of, AN_HOUR).await?;
    assert_eq!(turn, Turn::Over);
    let own: Vec<usize> = pages(version)
        .await?
        .iter()
        .map(|page| page.0.chars().filter(|c| c.is_alphanumeric()).count())
        .collect();
    assert_eq!(own, [100, 99]);
    let asked = std::fs::read_to_string(place.path().join("asked"))?;
    let read = |pages: &str| asked.contains(&format!("read.py pdf {pages} "));
    assert!(read("2 2"), "{asked}");
    assert!(!read("1 2") && !read("1 1"), "{asked}");
    let counted: Option<i32> =
        db::query!("SELECT pages FROM pages_read WHERE company_id = {pair.a.company}")
            .scalar()
            .await?;
    assert_eq!(counted, Some(1));
    Ok(())
}

/// An engine that does what the real one does, except what `refused` names,
/// and writes down in `asked` what it is asked.
fn engine_refusing(refused: &str) -> laravel::Result<(TempDir, Tools)> {
    engine_that(&format!("case \"$*\" in {refused}) exit 1;; esac"))
}

/// An engine that writes down in `asked` what it is asked, runs the line
/// `first`, and then does what the real one does.
fn engine_that(first: &str) -> laravel::Result<(TempDir, Tools)> {
    use std::os::unix::fs::PermissionsExt;
    let place = TempDir::new()?;
    let program = place.path().join("engine");
    let mut tools = tools();
    let script = format!(
        "#!/bin/sh\necho \"$*\" >> {}/asked\n{first}\nexec {} \"$@\"\n",
        place.path().display(),
        tools.engine
    );
    std::fs::write(&program, script)?;
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755))?;
    tools.engine = program.display().to_string();
    Ok((place, tools))
}

/// A page the reader fails on does not take the others along.
#[laravel::test(app = app_with_storage)]
async fn one_bad_page_is_left_out_alone(_app: Application) -> laravel::Result<()> {
    if !storage_running() || !tools_ready() {
        return Ok(());
    }
    let pair = look_alike::create().await?;
    let mixed = sample("reading/mixed.pdf");
    let version = version_of(&pair, &mixed, PDF, Marks::clean(Some(false))).await?;
    let refused = r#"*"pdf 2 3"*|*"pdf 3 3"*"#;
    let (_place, tools) = engine_refusing(refused)?;
    let of = (pair.a.company, version);
    let turn = reading::read(&storage(), &tools, of, AN_HOUR).await?;
    assert_eq!(turn, Turn::Over);
    assert_eq!(progress(version).await?, read_whole(3));
    let from: Vec<_> = pages(version)
        .await?
        .into_iter()
        .map(|page| page.1)
        .collect();
    assert_eq!(from, ["file", "picture", "nothing"]);
    Ok(())
}

/// A reader that hands back fewer pages than it was asked for is asked for
/// each page alone.
#[laravel::test(app = app_with_storage)]
async fn a_page_that_did_not_come_back_is_asked_for_alone(
    _app: Application,
) -> laravel::Result<()> {
    if !storage_running() || !tools_ready() {
        return Ok(());
    }
    let pair = look_alike::create().await?;
    let mixed = sample("reading/mixed.pdf");
    let version = version_of(&pair, &mixed, PDF, Marks::clean(Some(false))).await?;
    let fewer = r#"for said; do shift; set -- "$@" "$(printf %s "$said" | sed 's/pdf 2 3/pdf 2 2/')"; done"#;
    let (place, tools) = engine_that(fewer)?;
    let of = (pair.a.company, version);
    let turn = reading::read(&storage(), &tools, of, AN_HOUR).await?;
    assert_eq!(turn, Turn::Over);
    let asked = std::fs::read_to_string(place.path().join("asked"))?;
    for pages in ["2 3", "2 2", "3 3"] {
        let read = asked.matches(&format!("read.py pdf {pages} ")).count();
        assert_eq!(read, 1, "{pages}: {asked}");
    }
    Ok(())
}

/// A page the reader failed on when it was asked for alone is not asked for
/// again: that takes as long and says the same.
#[laravel::test(app = app_with_storage)]
async fn a_page_that_failed_alone_is_not_tried_twice(_app: Application) -> laravel::Result<()> {
    if !storage_running() || !tools_ready() {
        return Ok(());
    }
    let pair = look_alike::create().await?;
    let file = typed(&["Contract 1".to_owned()]);
    let version = version_of(&pair, &file, PDF, Marks::clean(Some(false))).await?;
    let (place, tools) = engine_refusing(r#"*"read.py pdf 1 1"*"#)?;
    let of = (pair.a.company, version);
    let turn = reading::read(&storage(), &tools, of, AN_HOUR).await?;
    assert_eq!(turn, Turn::Over);
    let asked = std::fs::read_to_string(place.path().join("asked"))?;
    assert_eq!(asked.matches("read.py pdf 1 1 ").count(), 1, "{asked}");
    Ok(())
}

/// Where no container starts the file waits, and one that is not what was
/// stored is never read.
#[laravel::test(app = app_with_storage)]
async fn a_file_waits_until_it_can_be_read(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let pair = look_alike::create().await?;
    let content = sample("reading/twelve.pdf");
    let version = version_of(&pair, &content, PDF, Marks::clean(Some(false))).await?;
    let of = (pair.a.company, version);
    let mut none = tools();
    none.engine = "/nonexistent/docker".to_owned();
    assert!(reading::read(&storage(), &none, of, AN_HOUR).await.is_err());
    let waiting = Some(("reading".to_owned(), None, 0, None));
    assert_eq!(progress(version).await?, waiting);

    let note = version_of(&pair, b"Before", "text/plain", Marks::clean(None)).await?;
    let key: Option<String> =
        db::query!("SELECT storage_key FROM original_files WHERE version_id = {note}")
            .scalar()
            .await?;
    let key = key.expect("a key");
    storage()
        .originals()?
        .put_object()
        .bucket(&storage().originals_bucket)
        .key(&key)
        .body(b"After!".to_vec().into())
        .send()
        .await
        .map_err(app::storage::s3_error)?;
    let job = ReadVersion {
        company_id: pair.a.company,
        version_id: note,
        later: false,
    };
    app.job(job).await.assert_succeeded();
    assert_eq!(progress(note).await?, waiting);
    assert_eq!(pages(note).await?, []);
    Ok(())
}

/// What nobody read is found at night: not what was read, is being read,
/// failed, is only kept, or may not be opened.
#[laravel::test(app = app_with_storage)]
async fn what_was_missed_is_found_at_night(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let pair = look_alike::create().await?;
    let a = pair.a.company;
    db::query!(
        "INSERT INTO version_texts (company_id, version_id, state, pages, pages_done)
         SELECT company_id, version_id, 'read', 0, 0 FROM original_files"
    )
    .insert()
    .await?;
    assert_eq!(reading::unread(a).await?, Vec::<Ulid>::new());

    let note = async |text: &str| {
        version_of(&pair, text.as_bytes(), "text/plain", Marks::clean(None)).await
    };
    let missed = note("one").await?;
    let lost = note("two").await?;
    let at_it = note("three").await?;
    let damaged = note("four").await?;
    version_of(&pair, b"PK", "application/zip", Marks::clean(None)).await?;
    let unchecked = Marks {
        digitally_signed: None,
        signature: None,
        unchecked: Some(app::quarantine::Unchecked::Unfinished),
    };
    let accepted = version_of(&pair, b"five", "text/plain", unchecked).await?;
    for (version, ago) in [(lost, 25), (at_it, 23)] {
        db::query!(
            "INSERT INTO version_texts (company_id, version_id, updated_at)
             VALUES ({a}, {version}, now() - make_interval(hours => {ago}))"
        )
        .insert()
        .await?;
    }
    db::query!(
        "INSERT INTO fixity_checks (company_id, version_id, checked_at, outcome)
         VALUES ({a}, {damaged}, now(), 'changed')"
    )
    .insert()
    .await?;
    assert_eq!(reading::unread(a).await?, [lost, missed]);
    // Nor when asked for by name.
    for version in [damaged, accepted] {
        assert_eq!(read(&pair, version).await?, Turn::Over);
        assert_eq!(progress(version).await?, None);
    }

    let sent_on = queue::fake();
    app.command(&format!("text:catch-up {a}"))
        .await
        .assert_successful();
    sent_on.assert_pushed_where::<ReadMissing>(|job| job.company_id == a && !job.again);
    app.job(ReadMissing {
        company_id: a,
        again: false,
    })
    .await
    .assert_succeeded();
    sent_on.assert_pushed_times::<ReadVersion>(2);
    sent_on.assert_pushed_where::<ReadVersion>(|job| job.later && job.queue() == "read-later");
    app.command("text:catch-up 01ARZ3NDEKTSV4RRFFQ69G5FAV")
        .await
        .assert_exit_code(1)
        .assert_error_output_contains("No company has the id");
    app.command("schedule:list")
        .await
        .assert_output_contains("text:catch-up");
    Ok(())
}

/// A company's text is its own, and the web server has no right to it yet.
#[laravel::test(app = app_with_storage)]
async fn text_is_for_the_worker_of_its_company_alone(_app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let pair = look_alike::create().await?;
    let version = version_of(&pair, b"Lihim", "text/plain", Marks::clean(None)).await?;
    // B's worker cannot read it, by its id either.
    let of = (pair.b.company, version);
    assert_eq!(
        reading::read(&storage(), &tools(), of, AN_HOUR).await?,
        Turn::Over
    );
    assert_eq!(progress(version).await?, None);
    assert_eq!(read(&pair, version).await?, Turn::Over);
    assert_eq!(
        pages(version).await?,
        [("Lihim".to_owned(), "file".to_owned(), None)]
    );

    let seen = async |company: Ulid| {
        tenancy::within_for_worker(company, async |tx| {
            db::query!(
                tx,
                "SELECT count(*) FROM version_texts WHERE version_id = {version}"
            )
            .scalar::<i64>()
            .await
        })
        .await
    };
    assert_eq!(seen(pair.a.company).await?, Some(1));
    assert_eq!(seen(pair.b.company).await?, Some(0));
    let web = tenancy::within(pair.a.company, async |tx| {
        db::query!(tx, "SELECT body FROM page_texts").select().await
    })
    .await;
    let why = format!("{:#}", web.expect_err("refused"));
    assert!(
        why.contains("permission denied for table page_texts"),
        "{why}"
    );
    Ok(())
}

/// A list too long for one page is cut between lines, and a letter that can
/// be written in two ways is kept in one.
#[laravel::test(app = app_with_storage)]
async fn a_long_list_is_kept_in_parts(_app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let pair = look_alike::create().await?;
    let line = "Pen\u{303}aflor, 1,250.00\n";
    let list = line.repeat(6000);
    let version = version_of(&pair, list.as_bytes(), "text/csv", Marks::clean(None)).await?;
    read(&pair, version).await?;
    let pages = pages(version).await?;
    assert_eq!(pages.len(), 2);
    let lines: Vec<_> = pages.iter().flat_map(|(words, ..)| words.lines()).collect();
    assert_eq!(lines, vec!["Pe\u{f1}aflor, 1,250.00"; 6000]);

    // The database takes no NUL, and one unbroken line is cut all the same.
    let mut unbroken = "a\0b".to_owned();
    unbroken.push_str(&"x".repeat(200_000));
    let version = version_of(&pair, unbroken.as_bytes(), "text/plain", Marks::clean(None)).await?;
    read(&pair, version).await?;
    let lengths: Vec<_> = self::pages(version)
        .await?
        .iter()
        .map(|page| page.0.len())
        .collect();
    assert_eq!(lengths, [199_999, 3]);

    // In the first half of a page it is not cut, and a file as long as we take
    // is there whole.
    let half = format!("{}\nand on", "x".repeat(100_000));
    let long = " ".repeat(20 * 1024 * 1024);
    for (text, count) in [(half, 1), (long, 104)] {
        let version = version_of(&pair, text.as_bytes(), "text/plain", Marks::clean(None)).await?;
        read(&pair, version).await?;
        assert_eq!(progress(version).await?, read_whole(count));
    }

    let nothing = version_of(&pair, b" \n \n", "text/plain", Marks::clean(None)).await?;
    read(&pair, nothing).await?;
    assert_eq!(progress(nothing).await?, read_whole(0));
    Ok(())
}
