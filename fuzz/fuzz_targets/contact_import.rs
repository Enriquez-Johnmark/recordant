//! The CSV file of an import (D-163): any bytes are read or refused, and
//! what is read of them is tidy enough to be kept.
#![no_main]

use app::contact_import::{MOST_ROWS, read};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|file: &[u8]| {
    let Ok(read) = read(file) else {
        return;
    };
    assert!(read.rows > 0 && read.rows <= MOST_ROWS);
    assert!(read.found.len() <= read.rows);
    // A row is a Contact or has something wrong, never lost in silence.
    let named: std::collections::HashSet<usize> = read
        .found
        .iter()
        .map(|found| found.row)
        .chain(read.problems.iter().map(|problem| problem.row))
        .collect();
    assert_eq!(named.len(), read.rows);
    for found in &read.found {
        let name = &found.card.name;
        assert!(!name.is_empty() && name.trim() == name, "{name:?}");
        assert!(!name.contains(['\0', '\n', '\r']), "{name:?}");
    }
});
