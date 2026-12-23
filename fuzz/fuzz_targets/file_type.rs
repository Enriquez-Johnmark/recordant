//! What an arriving file is judged to be, and whether a PDF is signed
//! (D-159): any bytes get an answer, and the same one however the file is
//! cut into pieces.
#![no_main]

use std::io::Cursor;

use app::formats::{Format, judge};
use app::signatures::Finder;
use libfuzzer_sys::fuzz_target;

/// What the worker reads of a file before it judges it.
const HEAD: usize = 8192;

fn judged(file: &[u8]) -> Result<Format, String> {
    let size = i64::try_from(file.len()).expect("a small file");
    judge(&mut Cursor::new(file), "a.txt", size).expect("read from memory")
}

fuzz_target!(|file: &[u8]| {
    let answer = judged(file);
    let size = i64::try_from(file.len()).expect("a small file");
    let short = judge(&mut Cursor::new(file), "a.txt", size + 1).expect("read from memory");
    assert!(short.is_err(), "a short file");
    let written = |c: char| !c.is_control() || c == '\n';
    if std::str::from_utf8(file).is_ok_and(|text| !text.is_empty() && text.chars().all(written)) {
        // Text is never "not recognised", wherever its start is cut: so also
        // when it goes on past that.
        let unknown = Err("This file's type wasn't recognised.".to_owned());
        assert_ne!(answer, unknown);
        assert_ne!(judged(&file.repeat(HEAD / file.len() + 2)), unknown);
    }

    let mut whole = Finder::default();
    whole.read(file);
    let mut piecewise = Finder::default();
    for byte in file.chunks(1) {
        piecewise.read(byte);
    }
    assert_eq!(whole.found(), piecewise.found());
    if file.windows(10).any(|name| name == b"/ByteRange") {
        assert!(whole.found(), "a signature was missed");
    }
});
