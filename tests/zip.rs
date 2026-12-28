//! The ZIP file of a company's export (W9.6, D-212), read by a program that is
//! not ours: names, times and sizes, very many files and more than 4 GB.

use std::fs::File;
use std::io::{Seek, SeekFrom, Write};
use std::path::Path;
use std::process::Command;

use app::zip::Zip;

/// What another program, which is not ours, finds in the file.
fn seen(path: &Path) -> String {
    let script = "import sys, zipfile
file = zipfile.ZipFile(sys.argv[1])
assert file.testzip() is None
for one in file.infolist()[-3:]:
    print(one.filename, one.file_size, one.date_time, oct(one.external_attr >> 16), file.read(one)[:20])
print(len(file.infolist()))";
    let said = Command::new("python3")
        .args(["-I", "-c", script])
        .arg(path)
        .output()
        .expect("python3");
    assert!(
        said.status.success(),
        "{}",
        String::from_utf8_lossy(&said.stderr)
    );
    String::from_utf8(said.stdout).expect("text")
}

fn begun() -> Zip {
    // 23:59:58 in Manila, the day before in London.
    Zip::new("2026-12-27T15:59:58Z".parse().expect("a moment")).expect("a ZIP")
}

#[test]
fn another_program_reads_it() {
    let place = tempfile::tempdir().expect("a folder");
    let path = place.path().join("a.zip");
    let mut file = File::create(&path).expect("a file");
    let mut zip = begun();
    zip.start("lists/people.csv", true).expect("start");
    for _ in 0..1000 {
        zip.write(b"Pe\xc3\xb1a,").expect("write");
    }
    zip.end().expect("end");
    assert!(zip.waiting() < 1000, "it is packed");
    file.write_all(&zip.take()).expect("the disk");
    assert_eq!(zip.waiting(), 0);
    zip.start("files/1/v1 - Señor.pdf", false).expect("start");
    zip.write(b"%PDF-").expect("write");
    file.write_all(&zip.take()).expect("the disk");
    zip.write(b"1.7").expect("write");
    zip.end().expect("end");
    zip.start("empty", false).expect("start");
    zip.end().expect("end");
    zip.finish().expect("finish");
    file.write_all(&zip.take()).expect("the disk");
    assert_eq!(
        seen(&path),
        "lists/people.csv 6000 (2026, 12, 27, 23, 59, 58) 0o100600 b'Pe\\xc3\\xb1a,Pe\\xc3\\xb1a,Pe\\xc3\\xb1a,Pe'\n\
         files/1/v1 - Señor.pdf 8 (2026, 12, 27, 23, 59, 58) 0o100600 b'%PDF-1.7'\n\
         empty 0 (2026, 12, 27, 23, 59, 58) 0o100600 b''\n3\n"
    );
}

/// So that a program from before ZIP64 opens it, and knows the names are
/// UTF-8.
#[test]
fn a_small_one_asks_for_nothing_new() {
    let mut zip = begun();
    zip.start("a", false).expect("start");
    assert_eq!(zip.waiting(), 31, "the start of the file is there to take");
    zip.end().expect("end");
    zip.finish().expect("finish");
    let zip = zip.take();
    let at = |part: &[u8]| zip.windows(part.len()).position(|bytes| bytes == part);
    let line = &zip[at(b"PK\x01\x02").expect("its list")..];
    // Made on Unix, by one that knows 4.5; 2.0 reads it.
    assert_eq!(line[4..8], [45, 3, 20, 0]);
    // Names are UTF-8, and sizes follow the file.
    assert_eq!(line[8..10], [0b1000, 0b1000]);
    assert_eq!(line[30..32], [0, 0], "nothing about ZIP64");
    assert_eq!(at(b"PK\x06\x06"), None);
}

#[test]
fn it_may_hold_very_many_files() {
    let place = tempfile::tempdir().expect("a folder");
    let path = place.path().join("a.zip");
    let mut zip = begun();
    for n in 0..66_000 {
        zip.start(&format!("{n}"), false).expect("start");
        zip.end().expect("end");
    }
    zip.finish().expect("finish");
    let bytes = zip.take();
    // The record for more than 65,535 files, which some programs go by.
    let record = bytes.windows(4).rposition(|four| four == b"PK\x06\x06");
    let record = &bytes[record.expect("the record")..];
    assert_eq!(record[24..32], 66_000_u64.to_le_bytes());
    std::fs::write(&path, bytes).expect("the disk");
    let seen = seen(&path);
    assert!(seen.contains("65999 0 ("), "{seen}");
    assert!(seen.ends_with("\n66000\n"), "{seen}");
}

#[test]
fn it_may_be_larger_than_four_gigabytes() {
    let place = tempfile::tempdir().expect("a folder");
    let path = place.path().join("a.zip");
    let mut file = File::create(&path).expect("a file");
    let mut zip = begun();
    zip.start("first", false).expect("start");
    zip.end().expect("end");
    file.write_all(&zip.take()).expect("the disk");
    // A hole where 5 GB of other files would be.
    zip.skip(5 << 30);
    file.seek(SeekFrom::Current(5 << 30)).expect("a hole");
    zip.start("last", false).expect("start");
    zip.write(b"the end").expect("write");
    zip.end().expect("end");
    zip.finish().expect("finish");
    file.write_all(&zip.take()).expect("the disk");
    let seen = seen(&path);
    assert!(seen.starts_with("first 0 ("), "{seen}");
    assert!(seen.contains("last 7 ("), "{seen}");
    assert!(seen.ends_with("b'the end'\n2\n"), "{seen}");
}

#[test]
fn files_come_one_after_the_other() {
    let mut zip = begun();
    assert!(zip.write(b"x").is_err());
    assert!(zip.end().is_err());
    zip.start("a", true).expect("start");
    assert!(zip.start("b", true).is_err());
    assert!(zip.finish().is_err());
    zip.end().expect("end");
    assert!(zip.start(&"x".repeat(70_000), true).is_err());
}
