//! What the reader's container hands back of a page (W14.5, D-218): anything
//! at all may stand anywhere on it, and in a code.
#![no_main]

use app::findings::codes::reference;
use app::findings::lines::{MOST, Place, find};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let text = String::from_utf8_lossy(data);
    if let Some((number, _)) = reference(&[("square".to_owned(), text.clone().into_owned())]) {
        assert!((1..=100).contains(&number.chars().count()), "{number:?}");
    }
    // One word a line: where it stands, then what it says.
    let mut pages: Vec<Vec<Place>> = vec![Vec::new()];
    for line in text.lines() {
        if line == "--" {
            pages.push(Vec::new());
            continue;
        }
        let mut parts = line.splitn(6, ' ');
        let mut number = || {
            parts
                .next()
                .and_then(|part| part.parse().ok())
                .unwrap_or(0.0)
        };
        let [x, y, way, long, high] = [number(), number(), number(), number(), number()];
        let words = parts.next().unwrap_or(line).to_owned();
        pages
            .last_mut()
            .expect("one")
            .push((words, x, y, way, long, high));
    }
    if let Some(lines) = find(&pages, false) {
        assert!(!lines.rows.is_empty() && lines.rows.len() <= MOST);
        assert!(lines.amounts < lines.columns.len());
        assert!(
            lines
                .rows
                .iter()
                .all(|row| row.len() == lines.columns.len())
        );
        assert!(lines.off.iter().all(|line| *line < lines.rows.len()));
        assert!((1..=pages.len()).contains(&(lines.page as usize)));
    }
});
