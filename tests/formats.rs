//! What each format of the matrix is judged to be, and what we do with it
//! (W3.4, D-044, D-186, D-190). The files in `tests/files/formats/` were made by
//! the programs people use; the rest are written here.

mod support;

use std::io::{Cursor, Write};

use app::formats::{Format, Kept, Treatment, judge, words};
use support::zips::zip;

const DOCX: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.document";
const XLSX: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";
const PPTX: &str = "application/vnd.openxmlformats-officedocument.presentationml.presentation";

fn judged(name: &str, content: &[u8]) -> Result<Format, String> {
    let size = i64::try_from(content.len()).expect("a small file");
    judge(&mut Cursor::new(content), name, size).expect("read from memory")
}

fn read(path: &str) -> Vec<u8> {
    std::fs::read(format!("{}/tests/files/{path}", env!("CARGO_MANIFEST_DIR")))
        .unwrap_or_else(|error| panic!("{path}: {error}"))
}

fn full(media_type: &'static str) -> Result<Format, String> {
    Ok(Format {
        media_type,
        treatment: Treatment::Full,
    })
}

fn kept(media_type: &'static str, why: Kept) -> Result<Format, String> {
    Ok(Format {
        media_type,
        treatment: Treatment::KeptOnly(why),
    })
}

/// The list of an Office file's parts, with this as the kind of its main one.
fn types(main: &str, also: &str) -> String {
    format!(
        r#"<Types><Default Extension="xml" ContentType="application/xml"/><Override PartName="/main.xml" ContentType="{main}"/>{also}</Types>"#
    )
}

/// A file of the older kind with these streams.
fn ole(streams: &[&str]) -> Vec<u8> {
    let mut file = cfb::CompoundFile::create(Cursor::new(Vec::new())).expect("in memory");
    for name in streams {
        file.create_stream(format!("/{name}"))
            .and_then(|mut stream| stream.write_all(b"content"))
            .expect("in memory");
    }
    file.flush().expect("in memory");
    file.into_inner().into_inner()
}

#[laravel::test]
fn every_format_of_the_matrix_is_treated_as_agreed() {
    let zip_type = "application/zip";
    for (name, expected) in [
        // Shown and searched.
        ("unsigned.pdf", full("application/pdf")),
        ("signed.pdf", full("application/pdf")),
        ("formats/letter.docx", full(DOCX)),
        ("formats/letter.doc", full("application/msword")),
        ("formats/sheet.xlsx", full(XLSX)),
        ("formats/sheet.xls", full("application/vnd.ms-excel")),
        ("formats/slide.pptx", full(PPTX)),
        ("formats/slide.ppt", full("application/vnd.ms-powerpoint")),
        ("formats/letter.rtf", full("application/rtf")),
        ("formats/list.csv", full("text/csv")),
        ("formats/note.txt", full("text/plain")),
        ("formats/photo.jpg", full("image/jpeg")),
        ("formats/photo.png", full("image/png")),
        ("formats/photo.webp", full("image/webp")),
        ("formats/photo.heic", full("image/heif")),
        ("formats/two-pages.tiff", full("image/tiff")),
        ("formats/email.eml", full("message/rfc822")),
        ("formats/drawing.svg", full("image/svg+xml")),
        (
            "formats/diagram.vsdx",
            full("application/vnd.ms-visio.drawing"),
        ),
        (
            "formats/diagram.drawio",
            full("application/vnd.jgraph.mxfile"),
        ),
        // Only kept.
        ("formats/archive.zip", kept(zip_type, Kept::Kind)),
        ("formats/plan.dxf", kept("image/vnd.dxf", Kept::Kind)),
        ("formats/sound.mp3", kept("audio/mpeg", Kept::Kind)),
        ("formats/clip.mp4", kept("video/mp4", Kept::Kind)),
    ] {
        assert_eq!(judged(name, &read(name)), expected, "{name}");
    }

    // Kinds no program here writes.
    let sevenzip = b"7z\xBC\xAF\x27\x1C\0\x04 and the rest";
    let seven = "application/x-7z-compressed";
    assert_eq!(judged("a.7z", sevenzip), kept(seven, Kept::Kind));
    let rar = b"Rar!\x1A\x07\x01\0 and the rest";
    let rar_type = "application/vnd.rar";
    assert_eq!(judged("a.rar", rar), kept(rar_type, Kept::Kind));
    let dwg = b"AC1032\0\0\0\0\x03 and the rest";
    assert_eq!(judged("a.dwg", dwg), kept("image/vnd.dwg", Kept::Kind));
    let dxf = b"AutoCAD Binary DXF\r\n\x1A\0 and the rest";
    assert_eq!(judged("a.dxf", dxf), kept("image/vnd.dxf", Kept::Kind));
    let visio = ole(&["VisioDocument"]);
    assert_eq!(judged("a.vsd", &visio), full("application/vnd.visio"));
    let outlook = ole(&["__properties_version1.0"]);
    let outlook_type = "application/vnd.ms-outlook";
    assert_eq!(judged("a.msg", &outlook), kept(outlook_type, Kept::Kind));
}

#[laravel::test]
fn a_file_with_macros_is_only_kept_whatever_it_is_called() {
    let word = "application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml";
    let enabled = "application/vnd.ms-word.document.macroEnabled.main+xml";
    let docm = "application/vnd.ms-word.document.macroenabled.12";

    let plain = zip(&[("[Content_Types].xml", types(word, ""))]);
    assert_eq!(judged("a.docm", &plain), full(DOCX), "it has none");
    let said = zip(&[("[Content_Types].xml", types(enabled, ""))]);
    assert_eq!(judged("a.docx", &said), kept(docm, Kept::Macros));
    let there = zip(&[
        ("[Content_Types].xml", types(word, "")),
        ("word/vbaProject.bin", "macros".to_owned()),
    ]);
    assert_eq!(judged("a.docx", &there), kept(docm, Kept::Macros));
    // Under another name, so that only the list of parts tells.
    let part = r#"<Override PartName="/word/notes.bin" ContentType="application/vnd.ms-office.vbaProject"/>"#;
    let renamed = zip(&[
        ("[Content_Types].xml", types(word, part)),
        ("word/notes.bin", "macros".to_owned()),
    ]);
    assert_eq!(judged("a.docx", &renamed), kept(docm, Kept::Macros));

    for (main, media_type) in [
        (
            "application/vnd.ms-excel.sheet.macroEnabled.main+xml",
            "application/vnd.ms-excel.sheet.macroenabled.12",
        ),
        (
            "application/vnd.ms-powerpoint.presentation.macroEnabled.main+xml",
            "application/vnd.ms-powerpoint.presentation.macroenabled.12",
        ),
        (
            "application/vnd.ms-visio.drawing.macroEnabled.main+xml",
            "application/vnd.ms-visio.drawing.macroenabled.12",
        ),
    ] {
        let file = zip(&[("[Content_Types].xml", types(main, ""))]);
        assert_eq!(judged("a", &file), kept(media_type, Kept::Macros));
    }

    let older = ole(&["WordDocument", "Macros"]);
    let word_97 = "application/msword";
    assert_eq!(judged("a.doc", &older), kept(word_97, Kept::Macros));
    let older = ole(&["Workbook", "_VBA_PROJECT_CUR"]);
    let excel_97 = "application/vnd.ms-excel";
    assert_eq!(judged("a.xls", &older), kept(excel_97, Kept::Macros));
}

#[laravel::test]
fn an_office_file_with_a_password_is_only_kept() {
    let locked = ole(&["EncryptedPackage", "EncryptionInfo"]);
    assert_eq!(
        judged("a.docx", &locked),
        kept("application/x-ole-storage", Kept::Password)
    );
}

#[laravel::test]
fn programs_scripts_and_web_pages_are_refused() {
    const PROGRAM: &str = "Programs and scripts aren't accepted.";
    const WEB_PAGE: &str = "Web pages aren't accepted. Save it as a PDF and send that.";
    let refused = |name: &str, content: &[u8], reason: &str| {
        assert_eq!(judged(name, content), Err(reason.to_owned()), "{name}");
    };

    refused("invoice.pdf", b"MZ\x90\0\x03\0\0\0\x04\0", PROGRAM);
    let linux = [&b"\x7FELF\x02\x01\x01"[..], &[0; 60]].concat();
    refused("invoice.pdf", &linux, PROGRAM);
    refused("a.txt", b"#!/bin/sh\necho hello\n", PROGRAM);
    refused("a.txt", b"%!PS-Adobe-3.0\n", PROGRAM);
    // The name alone, because a computer runs what a file's name ends with.
    for name in [
        "a.bat",
        "a.PS1",
        "a.pdf.exe",
        "a.js",
        "a.exe. ",
        "a.hta",
        "a.lnk",
    ] {
        refused(name, b"Plain notes", PROGRAM);
    }
    refused("a.html", b"Plain notes", PROGRAM);
    let java = zip(&[("META-INF/MANIFEST.MF", "Main-Class: A")]);
    refused("a.zip", &java, PROGRAM);
    let android = zip(&[("AndroidManifest.xml", "")]);
    refused("a.zip", &android, PROGRAM);

    for page in [
        "<!DOCTYPE html><html></html>",
        "\u{feff}\n <HTML><body>",
        "<!-- a note --><html>",
        "<?xml version=\"1.0\"?><html xmlns=\"http://www.w3.org/1999/xhtml\">",
        "<script>alert(1)</script>",
        "<iframe src=\"a\">",
    ] {
        refused("a.txt", page.as_bytes(), WEB_PAGE);
    }
    // A page in two-byte letters is one too.
    let wide: Vec<u8> = "\u{feff}<html>"
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    refused("a.txt", &wide, WEB_PAGE);
}

#[laravel::test]
fn a_damaged_or_unknown_file_is_refused_with_its_reason() {
    let refused = |name: &str, content: &[u8], reason: &str| {
        assert_eq!(judged(name, content), Err(reason.to_owned()), "{name}");
    };
    let damaged = "The file is damaged and can't be opened.";

    refused("a.pdf", b"", "The file is empty.");
    assert_eq!(
        judge(&mut Cursor::new(b"%PDF-1.7"), "a.pdf", 9).expect("read"),
        Err("The file is 8 bytes, but 9 were expected.".to_owned())
    );
    let docx = read("formats/letter.docx");
    refused("half.docx", &docx[..docx.len() / 2], damaged);
    let doc = read("formats/letter.doc");
    refused("half.doc", &doc[..600], damaged);
    // The list of contents of a zip points outside the file.
    let mut wrong = zip(&[("a.txt", "Hello")]);
    let at = wrong.len() - 6;
    wrong[at..at + 4].copy_from_slice(&u32::MAX.wrapping_sub(1).to_le_bytes());
    refused("wrong.zip", &wrong, damaged);

    refused(
        "a.bin",
        &[0, 1, 2, 3, 200, 201],
        "This file's type wasn't recognised.",
    );
    refused(
        "a.xml",
        b"<?xml version=\"1.0\"?><bir/>",
        "XML files aren't accepted.",
    );
    refused(
        "a.gif",
        b"GIF89a\x01\0\x01\0\0\0",
        "Files of this kind aren't accepted.",
    );
    // What the guide to scanning says of a Bitmap (W3.9).
    refused(
        "scan.bmp",
        b"BM\x46\0\0\0\0\0\0\0\x36\0\0\0\x28\0\0\0\x01\0\0\0\x01\0\0\0\x01\0\x18\0\0\0\0\0",
        "Files of this kind aren't accepted.",
    );
    refused(
        "a.ole",
        &ole(&["Something"]),
        "Files of this kind aren't accepted.",
    );
    let odt = zip(&[("mimetype", "application/vnd.oasis.opendocument.text")]);
    refused(
        "a.odt",
        &odt,
        "Files of this kind aren't accepted. Save it as a PDF or an Office file and send that.",
    );
}

#[laravel::test]
fn a_text_is_told_apart_by_what_it_says() {
    let plain = || full("text/plain");
    // A list that starts as a picture of Windows does, and one as a ZIP does.
    assert_eq!(judged("a.txt", b"BM Traders\nPK Foods\n"), plain());
    assert_eq!(judged("a.csv", b"BM Traders,1\n"), full("text/csv"));
    assert_eq!(judged("a.txt", b"<see the attached lease>"), plain());
    // Saved by Excel in Windows-1252, and by Notepad in UTF-16.
    assert_eq!(judged("a.csv", b"Name\nPe\xF1aflor\n"), full("text/csv"));
    let wide: Vec<u8> = "\u{feff}Peñaflor"
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    assert_eq!(judged("a.txt", &wide), plain());

    // The start of a longer file ends inside a letter (Q4).
    let long = "契約書".repeat(2_000);
    assert_eq!(judged("a.txt", long.as_bytes()), plain());
    assert!(judged("a.txt", &long.as_bytes()[..8]).is_err());

    // A memo has the lines of an email; only a mail program writes the rest.
    let memo = b"From: Ana\nTo: Ben\nSubject: Lease\n\nPlease sign.\n";
    assert_eq!(judged("memo.txt", memo), plain());
    assert_eq!(judged("memo.eml", memo), full("message/rfc822"));
    let sent = b"MIME-Version: 1.0\r\nSubject: Lease\r\n folded\r\n\r\nPlease sign.";
    assert_eq!(judged("memo.txt", sent), full("message/rfc822"));

    // An SVG may name its document type, and put its elements under a prefix.
    let svg = || full("image/svg+xml");
    let typed = b"<?xml version=\"1.0\"?><!-- made by hand --><!DOCTYPE svg PUBLIC \"-//W3C//DTD SVG 1.1//EN\" \"a.dtd\" [<!ENTITY a \"b\">]><svg/>";
    assert_eq!(judged("a.svg", typed), svg());
    assert_eq!(judged("a.txt", b"<svg:svg xmlns:svg=\"a\"/>"), svg());
}

/// The same zip with its counts in a record of its own, as one of more than
/// 65,535 files or 4 GB has them.
fn large_zip(files: &[(&str, &str)]) -> Vec<u8> {
    let mut zip = zip(files);
    let end = zip.split_off(zip.len() - 22);
    let at = u64::try_from(zip.len()).expect("small").to_le_bytes();
    let count = u64::try_from(files.len()).expect("few").to_le_bytes();
    let [length, start] = [&end[12..16], &end[16..20]].map(|four| [four, &[0; 4]].concat());
    zip.extend([b"PK\x06\x06", &[0; 28][..], &count, &length, &start].concat());
    zip.extend([b"PK\x06\x07\0\0\0\0", &at[..], &[1, 0, 0, 0]].concat());
    zip.extend([b"PK\x05\x06\0\0\0\0", &[0xFF; 12][..], &[0; 2]].concat());
    zip
}

#[laravel::test]
fn a_zip_of_any_shape_is_read_to_its_end() {
    let archive = || kept("application/zip", Kept::Kind);
    let damaged = || Err("The file is damaged and can't be opened.".to_owned());
    let files = [("a.txt", "Hello"), ("AndroidManifest.xml", "")];

    // What makes it a program is found in the last of its files.
    let program = || Err("Programs and scripts aren't accepted.".to_owned());
    assert_eq!(judged("a.zip", &large_zip(&files)), program());
    assert_eq!(judged("a.zip", &large_zip(&files[..1])), archive());
    // After the end comes a comment, and an empty archive has only the end.
    let mut commented = zip(&files[..1]);
    commented.extend(b"kept by Ana");
    assert_eq!(judged("a.zip", &commented), archive());
    assert_eq!(judged("a.zip", &zip(&[("", ""); 0])), archive());

    // Found before the longest comment, too.
    let mut commented = large_zip(&files);
    let length = commented.len();
    commented[length - 2..].copy_from_slice(&[0xFF, 0xFF]);
    commented.extend([b' '; 65_535]);
    assert_eq!(judged("a.zip", &commented), program());

    // One count that does not fit is enough to look there, and with none it
    // is not looked at: other readers would not either.
    let good = large_zip(&files);
    let end = good.len() - 22;
    let plain = zip(&files);
    let own = &plain[plain.len() - 22..];
    for (counts, starts) in [(true, false), (false, true), (false, false)] {
        let mut some = good.clone();
        if !counts {
            some[end + 8..end + 12].copy_from_slice(&own[8..12]);
        }
        if !starts {
            some[end + 16..end + 20].copy_from_slice(&own[16..20]);
        }
        assert_eq!(judged("a.zip", &some), program());
        some[end - 20 - 56] = b'X';
        let unread = if counts || starts {
            damaged()
        } else {
            program()
        };
        assert_eq!(judged("a.zip", &some), unread, "{counts} {starts}");
    }

    // The record it names is not one, or is cut short.
    let record = good.len() - 22 - 20 - 56;
    let mut other = good.clone();
    other[record] = b'X';
    assert_eq!(judged("a.zip", &other), damaged());
    let mut past = good.clone();
    let named = good.len() - 22 - 12;
    past[named..named + 4].copy_from_slice(&u32::to_le_bytes(4_000));
    assert_eq!(judged("a.zip", &past), damaged());
    let mut alone = good;
    alone[record + 56] = b'X';
    assert_eq!(judged("a.zip", &alone), damaged());
    let mut short = large_zip(&files);
    let [end, named] = [22, 34].map(|before| short.len() - before);
    let at = u32::try_from(end + 22).expect("small");
    short[named..named + 4].copy_from_slice(&at.to_le_bytes());
    short.extend(b"PK\x06\x06 and no more");
    assert_eq!(judged("a.zip", &short), damaged());
    // Its list is not one, or would start where the file ends.
    let mut listed = zip(&files);
    let list = listed
        .windows(4)
        .position(|four| four == b"PK\x01\x02")
        .expect("its list of contents");
    listed[list] = b'X';
    assert_eq!(judged("a.zip", &listed), damaged());
    let mut short = zip(&files);
    let end = short.len();
    let at = u32::try_from(end).expect("small");
    short[end - 6..end - 2].copy_from_slice(&at.to_le_bytes());
    short.extend(b"PK\x01\x02 and no more");
    assert_eq!(judged("a.zip", &short), damaged());
    // Notes and a comment after a file's name are passed over.
    let mut noted = zip(&files);
    noted[list + 30] = 2;
    noted[list + 32] = 3;
    let after = list + 46 + "a.txt".len();
    noted.splice(after..after, *b"12345");
    assert_eq!(judged("a.zip", &noted), program());
    let mut outside = zip(&[("", ""); 0]);
    outside[16] = 22;
    assert_eq!(judged("a.zip", &outside), damaged());
    // The start of a file, and nothing after it.
    assert_eq!(judged("a.zip", &zip(&files)[..40]), damaged());
    let mut cut = zip(&files);
    let length = cut.len();
    cut.truncate(length - 5);
    assert_eq!(judged("a.zip", &cut), damaged());
}

#[laravel::test]
fn an_office_file_whose_list_cannot_be_read_is_damaged() {
    let damaged = || Err("The file is damaged and can't be opened.".to_owned());
    let word = "application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml";
    let good = zip(&[("[Content_Types].xml", types(word, ""))]);
    assert_eq!(judged("a.docx", &good), full(DOCX));
    let list = good
        .windows(4)
        .position(|four| four == b"PK\x01\x02")
        .expect("its list of contents");

    // Packed in a way no Office file is, or not as it says.
    for method in [12, 8] {
        let mut packed = good.clone();
        packed[list + 10] = method;
        assert_eq!(judged("a.docx", &packed), damaged(), "{method}");
    }
    let mut elsewhere = good.clone();
    elsewhere[list + 42] = 1;
    assert_eq!(judged("a.docx", &elsewhere), damaged());
    let mut short = good.clone();
    let end = u32::try_from(good.len()).expect("small");
    short[list + 42..list + 46].copy_from_slice(&end.to_le_bytes());
    short.extend(b"PK\x03\x04 and no more");
    assert_eq!(judged("a.docx", &short), damaged());
    // Its name is followed by times or other notes that some programs add.
    let mut noted = good.clone();
    let start = noted.len() - 6;
    let moved = u32::try_from(list + 26).expect("small");
    noted[start..start + 4].copy_from_slice(&moved.to_le_bytes());
    noted[28] = 26;
    let name = 30 + "[Content_Types].xml".len();
    noted.splice(name..name, *b"notes longer than the name");
    assert_eq!(judged("a.docx", &noted), full(DOCX));
    let mut past = good;
    past[list + 45] = 0x70;
    assert_eq!(judged("a.docx", &past), damaged());

    // One of another program that is packed the same way.
    let other = zip(&[(
        "[Content_Types].xml",
        types("application/x-other.main+xml", ""),
    )]);
    let refused = "Files of this kind aren't accepted.";
    assert_eq!(judged("a.docx", &other), Err(refused.to_owned()));
}

#[laravel::test]
fn an_old_office_file_too_large_to_look_into_is_refused() -> laravel::Result<()> {
    let mut file = tempfile::tempfile()?;
    file.write_all(&ole(&["WordDocument"]))?;
    let most = 256 * 1024 * 1024;
    file.set_len(most)?;
    let judged = judge(&mut file, "a.doc", i64::try_from(most)?)?;
    assert_eq!(judged, full("application/msword"));

    file.set_len(most + 1)?;
    let judged = judge(&mut file, "a.doc", i64::try_from(most + 1)?)?;
    let reason = "This file is too large for its old format. Save it in a newer one, or as a PDF.";
    assert_eq!(judged, Err(reason.to_owned()));
    Ok(())
}

#[laravel::test]
fn a_text_is_told_apart_to_its_last_rule() {
    let text = |name: &str, content: &str| judged(name, content.as_bytes());
    let drawing = || kept("image/vnd.dxf", Kept::Kind);
    assert_eq!(
        text("a.dxf", "999\nMade by hand\n0\nSECTION\n2\n"),
        drawing()
    );
    assert_eq!(text("a.txt", "0\nSECTIONS\n"), full("text/plain"));
    assert_eq!(text("a.txt", "999\n"), full("text/plain"));

    // An angle bracket that never closes, or opens no name.
    for start in ["<!-- a note", "<?xml", "<!DOCTYPE svg", "<", "< 5 years"] {
        assert_eq!(text("a.txt", start), full("text/plain"), "{start}");
    }
    // A part of a page is one.
    let page = Err("Web pages aren't accepted. Save it as a PDF and send that.".to_owned());
    assert_eq!(text("a.txt", "<div>Hello</div>"), page);
    // Letters of an old kind among plain ones; mostly others is no text.
    let old = |plain: usize, other: usize| {
        judged("a.txt", &[vec![b'a'; plain], vec![0xF1; other]].concat())
    };
    assert_eq!(old(70, 30), full("text/plain"));
    assert!(old(69, 31).is_err());
    // An element that is no page and no picture.
    assert_eq!(
        text("a.txt", "<ana@example.com> wrote:"),
        full("text/plain")
    );
    assert_eq!(
        text("a.txt", "<mxGraphModel/>"),
        full("application/vnd.jgraph.mxfile")
    );

    // Two-byte letters the other way round, cut in the middle of one, and
    // broken in the middle of the text.
    let wide = |text: &str| -> Vec<u8> {
        format!("\u{feff}{text}")
            .encode_utf16()
            .flat_map(u16::to_be_bytes)
            .collect()
    };
    let cut = wide("Peñaflor 🖊");
    assert_eq!(judged("a.txt", &cut), full("text/plain"));
    assert_eq!(judged("a.txt", &cut[..cut.len() - 2]), full("text/plain"));
    let mut broken = wide("🖊🖊 Santos");
    broken.drain(2..4);
    assert!(judged("a.txt", &broken).is_err());

    // Lines that no mail program writes.
    for memo in [
        "From Ana\nMIME-Version: 1.0\n\n",
        "MIME-Version: 1.0\n: x\nTo: Ben\n",
        "MIME-Version: 1.0\nTo Ben: x\n",
    ] {
        assert_eq!(text("a.eml", memo), full("text/plain"), "{memo}");
    }
    assert_eq!(
        text("a.eml", "MIME-Version: 1.0\n\nTo: Ben"),
        full("text/plain")
    );
}

/// What Search reads of a note or a list, however it was saved (W4.1).
#[test]
fn the_words_of_a_note_are_read_as_they_were_saved() {
    for (content, expected) in [
        ("Peñaflor, ₱5".as_bytes(), "Peñaflor, ₱5"),
        (b"Pe\xf1aflor", "Peñaflor"),
        (b"\xff\xfeP\0e\0\xf1\0a\0", "Peña"),
        // What is no text is marked, and the rest is still there.
        (b"rent \0 due", "rent \0 due"),
    ] {
        assert_eq!(words(content), expected);
    }
}
