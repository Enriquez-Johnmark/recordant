//! What an arriving file is judged to be, and whether a PDF is signed
//! (D-159): any bytes get an answer, and the same one however the file is
//! cut into pieces.
#![no_main]

use app::jobs::check_file;
use app::signatures::Finder;
use libfuzzer_sys::fuzz_target;

/// What the worker reads of a file before it judges it.
const HEAD: usize = 8192;

fuzz_target!(|file: &[u8]| {
    let head = &file[..file.len().min(HEAD)];
    let size = i64::try_from(file.len()).expect("a small file");
    let judged = check_file(head, size, size);
    assert!(check_file(head, size, size + 1).is_err(), "a short file");
    if std::str::from_utf8(file).is_ok() && !file.is_empty() {
        // Text is never "not recognised", wherever its start is cut: so also
        // when it goes on past that.
        let text = file.repeat(HEAD / file.len() + 2);
        let size = i64::try_from(text.len()).expect("a small file");
        let unknown = Err("This file's type wasn't recognised.".to_owned());
        assert_ne!(judged, unknown);
        assert_ne!(check_file(&text[..HEAD], size, size), unknown);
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
