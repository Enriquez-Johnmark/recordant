//! What someone types to search, and what is marked of a page (D-204): a
//! page may say anything, in any script, with letters that become others
//! once they are read as search reads them.
#![no_main]

use app::search::{MOST_WORDS, around, terms};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|sent: (&str, &str)| {
    let (typed, page) = sent;
    let looked_for = terms(typed);
    assert!(looked_for.len() <= MOST_WORDS);
    for term in &looked_for {
        assert!(term.text.chars().any(char::is_alphanumeric), "{term:?}");
        assert!(typed.contains(term.text.as_str()) || term.text.contains(' '), "{term:?}");
    }
    let shown = around(page, &looked_for);
    let tidy = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
    let said: String = shown.parts.iter().map(|part| part.text.as_str()).collect();
    assert!(tidy(page).contains(&tidy(&said)), "{said:?}");
    assert!(!looked_for.is_empty() || shown.parts.iter().all(|part| !part.found));
});
