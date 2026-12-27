//! The Word file a Document is made from (W14.10, D-217): whatever is in
//! it is filled or refused, and what is filled in never becomes markup.
#![no_main]

use std::collections::BTreeMap;
use std::io::Cursor;

use app::templates::{fill, places};
use app::zip::Zip;
use laravel::time::Timestamp;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let values = BTreeMap::from([("a".to_owned(), "<w:x>&\n".to_owned())]);
    // As a whole file, which is mostly refused.
    let whole = fill(data, &values, Timestamp::UNIX_EPOCH).expect("no error of ours");
    if let Ok(filled) = &whole {
        assert!(is_whole(filled));
    }
    // And as the words in one, whose tags anyone can write.
    let Ok(words) = std::str::from_utf8(data) else {
        return;
    };
    for place in places(words) {
        assert!(!place.contains(['{', '}']), "{place:?}");
    }
    let mut zip = Zip::new(Timestamp::UNIX_EPOCH).expect("a zip");
    zip.start("word/document.xml", false).expect("a file");
    zip.write(data).expect("its content");
    zip.end().expect("its end");
    zip.finish().expect("the list");
    let file = zip.take();
    if let Ok(filled) = fill(&file, &values, Timestamp::UNIX_EPOCH).expect("no error of ours") {
        assert!(is_whole(&filled));
        let count = |file: &[u8]| file.windows(5).filter(|part| part == b"<w:x>").count();
        assert!(count(&filled) <= count(&file), "markup filled in");
    }
});

fn is_whole(file: &[u8]) -> bool {
    app::formats::zip_list(&mut Cursor::new(file), file.len() as u64)
        .expect("no error of ours")
        .is_some()
}
