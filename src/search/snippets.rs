//! Where on a page the words are (W4.6, D-204): a line or two of it around
//! them, in parts, so that the browser marks the words and never runs what a
//! page says. A word is recognised by the rules of the database's
//! `words_of` and `search_for` (`database/sql/0060_search.sql`).

use std::ops::Range;

use serde::Serialize;
use unicode_normalization::UnicodeNormalization;

use super::{Term, Text};
use crate::versions::State;

/// How much of the page is shown, in letters.
const LONG: usize = 220;

/// How much of that comes before the first word found.
const BEFORE: usize = 50;

/// The most digits groups of a number are put together from.
const GROUPS: usize = 17;

/// A piece of the page, and whether it is one of the words.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Part {
    pub text: String,
    pub found: bool,
}

/// What a page says around the words, and which page of which Version.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Snippet {
    pub version: i32,
    pub state: State,
    pub page: i32,
    pub parts: Vec<Part>,
    /// The page says more before it, or after it.
    pub more_before: bool,
    pub more_after: bool,
}

/// A word of the page: as search compares it, and where it is.
struct Word {
    plain: String,
    at: Range<usize>,
}

/// What is shown of a page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Around {
    pub parts: Vec<Part>,
    pub more_before: bool,
    pub more_after: bool,
}

/// What stands around `terms` in `body`: its beginning when none of them is
/// in it.
#[must_use]
pub fn around(body: &str, terms: &[Term]) -> Around {
    let found = places(body, terms);
    let shown = window(body, &found);
    let mut parts: Vec<Part> = Vec::new();
    let mut at = shown.start;
    for (_, place) in &found {
        if place.start < at || place.end > shown.end {
            continue;
        }
        push(&mut parts, &body[at..place.start], false);
        push(&mut parts, &body[place.clone()], true);
        at = place.end;
    }
    push(&mut parts, &body[at..shown.end], false);
    Around {
        parts,
        more_before: !body[..shown.start].trim().is_empty(),
        more_after: !body[shown.end..].trim().is_empty(),
    }
}

pub(super) fn cut(text: &Text, version: i32, state: State, terms: &[Term]) -> Snippet {
    let Around {
        parts,
        more_before,
        more_after,
    } = around(&text.body, terms);
    Snippet {
        version,
        state,
        page: text.page,
        parts,
        more_before,
        more_after,
    }
}

/// Add a piece, its line ends and wide gaps as one space.
fn push(parts: &mut Vec<Part>, text: &str, found: bool) {
    let mut tidy = String::with_capacity(text.len());
    for c in text.chars() {
        if !c.is_whitespace() {
            tidy.push(c);
        } else if !tidy.ends_with(' ') {
            tidy.push(' ');
        }
    }
    if !tidy.is_empty() {
        parts.push(Part { text: tidy, found });
    }
}

/// Which term is where, from the start of the page.
fn places(body: &str, terms: &[Term]) -> Vec<(usize, Range<usize>)> {
    let words = words(body);
    // Each term, and each word that will do for it (W9.4).
    let terms: Vec<(usize, Vec<String>, bool)> = terms
        .iter()
        .enumerate()
        .flat_map(|(n, term)| term.any().map(move |(text, exact)| (n, text, exact)))
        .map(|(n, text, exact)| {
            let parts = self::words(text);
            (n, parts.into_iter().map(|word| word.plain).collect(), exact)
        })
        .collect();
    let mut found = Vec::new();
    let mut at = 0;
    while at < words.len() {
        let longest = terms
            .iter()
            .filter_map(|(n, term, exact)| Some((taken(term, *exact, &words[at..])?, *n)))
            .max_by_key(|(taken, n)| (*taken, usize::MAX - n));
        if let Some((taken, n)) = longest {
            found.push((n, words[at].at.start..words[at + taken - 1].at.end));
            at += taken;
        } else {
            at += 1;
        }
    }
    found
}

/// How many of `words`, from the first, are what `term` looks for.
fn taken(term: &[String], exact: bool, words: &[Word]) -> Option<usize> {
    if term.is_empty() {
        return None;
    }
    let in_order = term.len() <= words.len()
        && term.iter().zip(words).all(|(term, word)| {
            word.plain == *term
                || (!exact && {
                    let (begins, start) = beginning(term);
                    begins && word.plain.starts_with(start)
                })
        });
    if in_order {
        return Some(term.len());
    }
    if exact {
        return None;
    }
    if let ([term], [word, ..]) = (term, words)
        && is_number(term)
        && is_number(&word.plain)
        && term.trim_start_matches('0') == word.plain.trim_start_matches('0')
    {
        return Some(1);
    }
    // A number in groups, on either side.
    let whole = term.concat();
    if whole.bytes().filter(u8::is_ascii_digit).count() < 4 {
        return None;
    }
    let mut joined = String::new();
    for (n, word) in words.iter().take(GROUPS).enumerate() {
        joined.push_str(&word.plain);
        if joined.starts_with(&whole) {
            return Some(n + 1);
        }
        if !whole.starts_with(&joined) {
            return None;
        }
    }
    None
}

/// Whether a word finds what begins with it, and with what: "receipts"
/// finds "receipt".
fn beginning(term: &str) -> (bool, &str) {
    let long = term.chars().count();
    let letters = term.chars().all(char::is_alphabetic);
    let start = match term.strip_suffix('s') {
        Some(one) if letters && long >= 5 && !one.ends_with(['s', 'u', 'i']) => one,
        _ => term,
    };
    ((letters && long >= 3) || long >= 6, start)
}

fn is_number(word: &str) -> bool {
    word.len() >= 3 && word.bytes().all(|byte| byte.is_ascii_digit())
}

/// The words of a text: small letters, without accents, an amount without
/// its commas.
fn words(text: &str) -> Vec<Word> {
    let mut all: Vec<Word> = Vec::new();
    let mut open = false;
    for (at, c) in text.char_indices() {
        let end = at + c.len_utf8();
        let plain: String = c
            .nfkd()
            .filter(|c| !is_accent(*c))
            .flat_map(char::to_lowercase)
            .filter(|c| c.is_alphanumeric())
            .collect();
        if !plain.is_empty() {
            if !open {
                all.push(Word {
                    plain: String::new(),
                    at: at..end,
                });
                open = true;
            }
            if let Some(word) = all.last_mut() {
                word.plain.push_str(&plain);
                word.at.end = end;
            }
        } else if is_accent(c) {
            if open && let Some(word) = all.last_mut() {
                word.at.end = end;
            }
        } else {
            open = open && c == ',' && between_thousands(&text[..at], &text[end..]);
        }
    }
    all
}

const fn is_accent(c: char) -> bool {
    matches!(c, '\u{0300}'..='\u{036f}')
}

/// Whether a comma stands in a number: digits before it, and three after.
fn between_thousands(before: &str, after: &str) -> bool {
    before.ends_with(|c: char| c.is_ascii_digit())
        && after
            .chars()
            .take_while(char::is_ascii_digit)
            .take(4)
            .count()
            == 3
}

/// The part of the page to show: where the most of the words are together.
fn window(body: &str, found: &[(usize, Range<usize>)]) -> Range<usize> {
    let best = found
        .iter()
        .enumerate()
        .map(|(n, (_, place))| {
            let mut terms: Vec<usize> = found[n..]
                .iter()
                .take_while(|(_, one)| one.end - place.start <= LONG - BEFORE)
                .map(|(term, _)| *term)
                .collect();
            terms.sort_unstable();
            terms.dedup();
            (terms.len(), usize::MAX - n, place)
        })
        .max_by_key(|(terms, first, _)| (*terms, *first))
        .map_or(0..0, |(_, _, place)| place.clone());
    let start = body[..best.start]
        .char_indices()
        .rev()
        .nth(BEFORE - 1)
        .map_or(0, |(at, _)| at);
    // From the start of a word, unless there is none before it.
    let start = if start == 0 {
        0
    } else {
        // The space may be a longer one, as many PDFs have.
        body[start..best.start]
            .char_indices()
            .find(|(_, c)| c.is_whitespace())
            .map_or(best.start, |(gap, c)| start + gap + c.len_utf8())
    };
    let end = body[start..]
        .char_indices()
        .nth(LONG)
        .map_or(body.len(), |(at, _)| start + at);
    let end = if end == body.len() {
        end
    } else {
        body[start..end]
            .rfind(char::is_whitespace)
            .map_or(end, |gap| start + gap)
    };
    start..end.max(best.end)
}

#[cfg(test)]
mod tests {
    use laravel::str;

    use super::*;

    fn marked(body: &str, typed: &str) -> String {
        let text = Text {
            version_id: str::ulid(),
            page: 1,
            body: body.to_owned(),
        };
        let snippet = cut(&text, 1, State::Official, &super::super::terms(typed));
        let mut all: String = snippet
            .parts
            .iter()
            .map(|part| {
                if part.found {
                    format!("[{}]", part.text)
                } else {
                    part.text.clone()
                }
            })
            .collect();
        if snippet.more_before {
            all.insert(0, '…');
        }
        if snippet.more_after {
            all.push('…');
        }
        all
    }

    #[test]
    fn the_words_are_marked_as_they_stand() {
        for (body, typed, expected) in [
            (
                "Barangay Tambo, PARAÑAQUE\nCity",
                "paranaque",
                "Barangay Tambo, [PARAÑAQUE] City",
            ),
            (
                "Two receipts, one Receipt",
                "receipts",
                "Two [receipts], one [Receipt]",
            ),
            (
                "Total: 1,080,000.50 only",
                "1080000",
                "Total: [1,080,000].50 only",
            ),
            (
                "TIN 123-456-789-000.",
                "123456789000",
                "TIN [123-456-789-000].",
            ),
            ("TIN 123456789000.", "123-456-789", "TIN [123456789000]."),
            (
                "TIN 1 2 3 4 5 6 7 8 9 0 0 0",
                "123456789",
                "TIN [1 2 3 4 5 6 7 8 9] 0 0 0",
            ),
            ("No. 0012345", "12345", "No. [0012345]"),
            ("SI-2026-00123", "si202600123", "[SI-2026-00123]"),
            (
                "A Deed of Sale, a deed for a sale",
                "\"deed of sale\"",
                "A [Deed of Sale], a deed for a sale",
            ),
            ("nothing here", "elsewhere", "nothing here"),
            ("cafe\u{301} and café", "cafe", "[cafe\u{301}] and [café]"),
            ("", "empty", ""),
        ] {
            assert_eq!(marked(body, typed), expected, "{typed}");
        }
    }

    #[test]
    fn it_shows_where_most_of_the_words_are_together() {
        let far = "word ".repeat(100);
        let body = format!("Meralco {far}the March bill of Meralco {far}");
        let shown = marked(&body, "meralco march");
        assert!(shown.starts_with("…word"), "{shown}");
        assert!(
            shown.contains("the [March] bill of [Meralco] word"),
            "{shown}"
        );
        assert!(shown.ends_with("word…"), "{shown}");
        assert!(shown.chars().count() < LONG + 10, "{shown}");
    }

    #[test]
    fn a_word_finds_what_begins_with_it() {
        for (typed, begins, start) in [
            ("receipts", true, "receipt"),
            ("bills", true, "bill"),
            // Too short for an "s" to be taken off, or none of a plural.
            ("gas", true, "gas"),
            ("lots", true, "lots"),
            ("class", true, "class"),
            ("status", true, "status"),
            ("basis", true, "basis"),
            // Neither a word nor long enough to be a number of something.
            ("sa", false, "sa"),
            ("si123", false, "si123"),
            ("si2026", true, "si2026"),
            ("si2026s", true, "si2026s"),
        ] {
            assert_eq!(beginning(typed), (begins, start), "{typed}");
        }
    }

    #[test]
    fn a_number_is_one_word_with_its_commas() {
        for (body, expected) in [
            ("1,080,000.50", &["1080000", "50"][..]),
            ("12,5", &["12", "5"]),
            ("1,0800", &["1", "0800"]),
            ("1;080", &["1", "080"]),
            ("1 ,080", &["1", "080"]),
            ("a,080", &["a", "080"]),
            ("1,abc", &["1", "abc"]),
        ] {
            let plain: Vec<String> = words(body).into_iter().map(|word| word.plain).collect();
            assert_eq!(plain, expected, "{body}");
        }
        for (body, typed, expected) in [
            ("1 234", "1234", "[1 234]"),
            // Of three digits any page has a few in a row.
            ("1 2 3", "123", "1 2 3"),
            // Zeros in front count for nothing, but only of a number.
            ("0123", "123", "[0123]"),
            ("012", "12", "012"),
            ("00ab", "0ab", "00ab"),
        ] {
            assert_eq!(marked(body, typed), expected, "{typed}");
        }
    }

    #[test]
    fn what_is_shown_has_room_for_all_of_the_words() {
        // Too far from the first to be shown with it.
        for far in [90, 100] {
            let body = format!("March {}Meralco of March", "x ".repeat(far));
            let shown = marked(&body, "meralco march");
            assert!(shown.ends_with("[Meralco] of [March]"), "{shown}");
        }
        // About fifty letters stand before the first.
        let shown = marked(&format!("{}Meralco", "x ".repeat(100)), "meralco");
        assert_eq!(shown, format!("…{}[Meralco]", "x ".repeat(24)));
    }

    /// Many PDFs have spaces that do not break, which are longer in UTF-8.
    #[test]
    fn a_longer_space_before_what_is_shown_is_one_too() {
        for space in ["\u{a0}", "\u{85}", "\u{3000}"] {
            let body = format!("{}{space}{} Meralco", "x".repeat(60), "y".repeat(30));
            let shown = marked(&body, "meralco");
            assert_eq!(shown, format!("…{} [Meralco]", "y".repeat(30)), "{space:?}");
        }
    }

    #[test]
    fn any_page_can_be_cut() {
        for body in [
            "ñ".repeat(1000),
            format!("{} x {}", "a".repeat(500), "b".repeat(500)),
            "１２３，４５６ ﷺ x ½".to_owned(),
            "x".to_owned(),
        ] {
            assert!(!marked(&body, "x 123456 ñ").is_empty());
        }
    }
}
