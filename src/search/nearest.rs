//! What someone may have meant to type (W9.4, D-211), when what they typed
//! is found nowhere: the word nearest to it among those of the Documents they
//! can open. One that is only in something closed is never offered, which
//! would say that it is there (D-056).

use super::meanings;
use super::words::bare;

/// Shorter words are too near to too many others.
const SHORTEST: usize = 4;

/// How many letters may be wrong in a word this long.
const fn wrong(long: usize) -> usize {
    if long < 6 { 1 } else { 2 }
}

/// The lengths of the words that may be meant by those of `text`, from the
/// shortest to the longest; none when it has no word to guess at.
pub(super) fn lengths(text: &str) -> Option<(i32, i32)> {
    let long = || guessed(text).map(|word| word.chars().count());
    let shortest = long().map(|n| n - wrong(n)).min()?;
    let longest = long().map(|n| n + wrong(n)).max()?;
    Some((i32::try_from(shortest).ok()?, i32::try_from(longest).ok()?))
}

/// The words of `text` that can be guessed at: of letters alone, for a wrong
/// number is another number.
fn guessed(text: &str) -> impl Iterator<Item = String> {
    text.split_whitespace()
        .map(|word| bare(word).to_lowercase())
        .filter(|word| word.chars().count() >= SHORTEST && word.chars().all(char::is_alphabetic))
}

/// Each word of `text` that begins none of `known`, words the person can
/// read, with the nearest of them; nothing for one that is near to none.
pub(super) fn meant(text: &str, known: &[String]) -> Vec<(String, String)> {
    let mut words: Vec<&str> = meanings::all();
    words.extend(known.iter().map(String::as_str));
    guessed(text)
        .filter_map(|typed| {
            let better = nearest(&typed, &words)?.to_owned();
            Some((typed, better))
        })
        .collect()
}

/// `text` with those words in the place of the ones typed.
pub(super) fn with(text: &str, better: &[(String, String)]) -> String {
    let words: Vec<String> = text
        .split_whitespace()
        .map(|word| {
            let typed = bare(word);
            let small = typed.to_lowercase();
            better
                .iter()
                .find(|(wrong, _)| *wrong == small)
                .map_or_else(
                    || word.to_owned(),
                    |(_, right)| word.replacen(typed, right, 1),
                )
        })
        .collect();
    words.join(" ")
}

/// The word of `known` with the fewest letters wrong, one that begins alike
/// before another; none when `typed` begins one of them, or all are too far.
fn nearest<'a>(typed: &str, known: &[&'a str]) -> Option<&'a str> {
    if known.iter().any(|word| word.starts_with(typed)) {
        return None;
    }
    let letters: Vec<char> = typed.chars().collect();
    let most = wrong(letters.len());
    known
        .iter()
        .filter_map(|word| {
            let other: Vec<char> = word.chars().collect();
            if other.len() < SHORTEST || other.len().abs_diff(letters.len()) > most {
                return None;
            }
            let far = apart(&letters, &other);
            (far <= most).then_some((far, other[0] != letters[0], *word))
        })
        .min()
        .map(|(_, _, word)| word)
}

/// How many letters are missing, too many, wrong or in each other's place.
fn apart(one: &[char], other: &[char]) -> usize {
    let mut before: Vec<usize> = Vec::new();
    let mut last: Vec<usize> = (0..=other.len()).collect();
    for (i, a) in one.iter().enumerate() {
        let mut now = vec![i + 1];
        for (j, b) in other.iter().enumerate() {
            let mut least = (last[j] + usize::from(a != b))
                .min(last[j + 1] + 1)
                .min(now[j] + 1);
            if i > 0 && j > 0 && *a == other[j - 1] && one[i - 1] == *b {
                least = least.min(before[j - 1] + 1);
            }
            now.push(least);
        }
        before = std::mem::replace(&mut last, now);
    }
    last[other.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn far(one: &str, other: &str) -> usize {
        let letters = |word: &str| word.chars().collect::<Vec<_>>();
        apart(&letters(one), &letters(other))
    }

    #[test]
    fn letters_wrong_are_counted() {
        for (one, other, wrong) in [
            ("lease", "lease", 0),
            ("laese", "lease", 1),
            ("leas", "lease", 1),
            ("leasse", "lease", 1),
            ("peñas", "penas", 1),
            ("reciept", "receipt", 1),
            ("recipet", "receipt", 2),
            ("resiept", "receipt", 2),
            ("", "lease", 5),
            ("lease", "", 5),
            ("abcd", "dcba", 3),
        ] {
            assert_eq!(far(one, other), wrong, "{one} {other}");
            assert_eq!(far(other, one), wrong, "{other} {one}");
        }
    }

    #[test]
    fn a_mistake_becomes_the_nearest_word() {
        let known: Vec<String> = ["meralco", "marcelo", "makati", "lease", "least"]
            .map(str::to_owned)
            .into();
        for (typed, says) in [
            ("meralko", Some("meralco")),
            ("Merlaco, makati", Some("meralco, makati")),
            ("recepit of  meralco", Some("receipt of meralco")),
            // It begins one of them, so it is no mistake.
            ("mera", None),
            ("lea", None),
            ("leas", None),
            // Two letters are too many for a short word.
            ("laeze", None),
            ("leasd", Some("lease")),
            // A number is another number.
            ("12345", None),
            ("me2alco", None),
            ("zzzzzz", None),
            ("", None),
        ] {
            let better = meant(typed, &known);
            let meant = (!better.is_empty()).then(|| with(typed, &better));
            assert_eq!(meant.as_deref(), says, "{typed}");
        }
        // Of two as near, the one that begins alike.
        assert_eq!(nearest("tabla", &["cabla", "table"]), Some("table"));
    }

    #[test]
    fn how_long_the_words_are_says_how_near_they_must_be() {
        // A word of three letters is never meant, one of four may be.
        assert_eq!(nearest("leaz", &["lea"]), None);
        assert_eq!(nearest("renta", &["rent"]), Some("rent"));
        // Two letters may be wrong from six on.
        assert_eq!(nearest("pirmo", &["permi"]), None);
        assert_eq!(nearest("pirmot", &["permit"]), Some("permit"));
    }

    #[test]
    fn only_words_about_as_long_are_asked_for() {
        assert_eq!(lengths("meralko"), Some((5, 9)));
        assert_eq!(lengths("lease of meralko"), Some((4, 9)));
        assert_eq!(lengths("OR 12345 of"), None);
        assert_eq!(lengths(""), None);
    }
}
