//! What someone typed, as the words to look for (W4.4, W4.5, D-204). What a
//! word finds is up to the database's `search_for`, which cuts text up the
//! same way when it is kept and when it is looked for.

use laravel::str::Ulid;

use super::{MOST_WORDS, meanings};
use crate::document_types::DocumentType;

/// One thing every result must have.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Term {
    pub text: String,
    /// It was between quotes: these words, in this order.
    pub exact: bool,
    /// What it says in the other language, Filipino or English (W9.4,
    /// D-211): one of these does as well.
    pub also: &'static [&'static str],
}

impl Term {
    fn typed(text: String) -> Self {
        Self {
            also: meanings::of(&bare(&text).to_lowercase()),
            text,
            exact: false,
        }
    }

    /// Each text that will do for it, and whether only as it stands: "upa"
    /// for "rent" must not find "upang", which is on every page.
    pub(super) fn any(&self) -> impl Iterator<Item = (&str, bool)> {
        std::iter::once((self.text.as_str(), self.exact))
            .chain(self.also.iter().map(|word| (*word, word.len() <= 3)))
    }
}

/// Words so common that they tell nothing, in English and Filipino. They are
/// looked for only when nothing else was typed, or between quotes.
const EVERYDAY: [&str; 32] = [
    "a", "an", "and", "ang", "are", "as", "at", "ay", "by", "for", "from", "in", "is", "it", "kay",
    "mga", "na", "ng", "ni", "o", "of", "on", "or", "para", "sa", "si", "that", "the", "this",
    "to", "was", "with",
];

fn is_everyday(word: &str) -> bool {
    EVERYDAY.contains(&word.to_lowercase().as_str())
}

/// The words of `text`: those between quotes together, a number written in
/// groups of three as one, and no everyday words unless they are all there
/// is.
#[must_use]
pub fn terms(text: &str) -> Vec<Term> {
    terms_of(text, MOST_WORDS)
}

/// The same, up to `most` of them.
pub(crate) fn terms_of(text: &str, most: usize) -> Vec<Term> {
    let mut all = Vec::new();
    // Every second piece was between quotes; phones type curly ones.
    for (piece, part) in text.split(['"', '“', '”']).enumerate() {
        if piece % 2 == 1 {
            all.push(Term {
                text: part.trim().to_owned(),
                exact: true,
                also: &[],
            });
        } else {
            all.extend(in_groups(part).into_iter().map(Term::typed));
        }
    }
    all.retain(|term| term.text.chars().any(char::is_alphanumeric));
    let tells = |term: &Term| term.exact || !is_everyday(&term.text);
    if all.iter().any(tells) {
        all.retain(tells);
    }
    let mut once: Vec<Term> = Vec::new();
    for term in all {
        if !once.contains(&term) {
            once.push(term);
        }
    }
    once.truncate(most);
    once
}

/// The words of `text`, with a TIN typed as `123 456 789 000` in one piece.
fn in_groups(text: &str) -> Vec<String> {
    let digits = |word: &str, long: &[usize]| {
        long.contains(&word.len()) && word.bytes().all(|byte| byte.is_ascii_digit())
    };
    let words: Vec<&str> = text.split_whitespace().collect();
    let mut found = Vec::new();
    let mut at = 0;
    while at < words.len() {
        let three = words[at..]
            .iter()
            .take(4)
            .take_while(|word| digits(word, &[3]))
            .count();
        let mut together = if three >= 3 { three } else { 1 };
        if three == 3 && words.get(at + 3).is_some_and(|word| digits(word, &[5])) {
            together = 4;
        }
        found.push(words[at..at + together].join(" "));
        at += together;
    }
    found
}

/// Another name of a Document type, found in what was typed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Alias {
    pub id: Ulid,
    pub type_name: String,
    /// As it was typed.
    pub text: String,
}

/// The Document type `text` names by another of its names (D-023), such as
/// "OR" or "2307", with what is left to look for. The longest name wins. One
/// that is also an everyday word counts only in capitals, alone, or with a
/// number beside it: "lease or rent" is no receipt.
pub(super) fn type_named(text: &str, types: &[DocumentType]) -> Option<(Alias, String)> {
    if text.contains(['"', '“', '”']) {
        return None;
    }
    let words: Vec<&str> = text.split_whitespace().collect();
    let has_digit = |word: Option<&&str>| {
        word.is_some_and(|word| word.bytes().any(|byte| byte.is_ascii_digit()))
    };
    let mut best: Option<(usize, usize, &DocumentType)> = None;
    for one in types {
        for alias in &one.aliases {
            let parts: Vec<String> = alias.split_whitespace().map(str::to_lowercase).collect();
            let long = parts.len();
            if long == 0 || long > words.len() || best.is_some_and(|(_, best, _)| best >= long) {
                continue;
            }
            let at = (0..=words.len() - long).find(|at| {
                let here = &words[*at..*at + long];
                let same = here
                    .iter()
                    .zip(&parts)
                    .all(|(word, part)| bare(word).to_lowercase() == *part);
                let meant = !is_everyday(alias)
                    || words.len() == 1
                    || here
                        .iter()
                        .all(|word| bare(word) == bare(word).to_uppercase())
                    || has_digit(words.get(at + long))
                    || (*at > 0 && has_digit(words.get(at - 1)));
                same && meant
            });
            if let Some(at) = at {
                best = Some((at, long, one));
            }
        }
    }
    let (at, long, one) = best?;
    let left = [&words[..at], &words[at + long..]].concat().join(" ");
    Some((
        Alias {
            id: one.id,
            type_name: one.name.clone(),
            text: words[at..at + long].join(" "),
        },
        left,
    ))
}

/// A word without the dots, colons and the like around it.
pub(super) fn bare(word: &str) -> &str {
    word.trim_matches(|c: char| !c.is_alphanumeric())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of_type(name: &str, aliases: &[&str]) -> DocumentType {
        DocumentType {
            id: laravel::str::ulid(),
            name: name.to_owned(),
            aliases: aliases.iter().map(|alias| (*alias).to_owned()).collect(),
            default_file_as: "official".to_owned(),
            default_sensitivity: None,
            issue_statuses: Vec::new(),
            usually_on_paper: false,
            usually_expires: false,
            remind_days: Vec::new(),
            preset_key: None,
            retired: false,
            needs_approval: false,
            fields: Vec::new(),
        }
    }

    #[test]
    fn a_tin_in_groups_is_one_word() {
        let cases: [(&str, &[&str]); 9] = [
            ("123 456 789", &["123 456 789"]),
            ("123 456 789 000", &["123 456 789 000"]),
            // A branch of five digits, as newer papers have it.
            ("123 456 789 00012", &["123 456 789 00012"]),
            (
                "tin 123 456 789 00012 rent",
                &["tin", "123 456 789 00012", "rent"],
            ),
            ("123 456 789 0001", &["123 456 789", "0001"]),
            ("123 456 789 000 00012", &["123 456 789 000", "00012"]),
            // Too few, or no digits, are words of their own.
            ("123 456 00012", &["123", "456", "00012"]),
            ("unit abc for 00012", &["unit", "abc", "for", "00012"]),
            ("", &[]),
        ];
        for (typed, words) in cases {
            assert_eq!(in_groups(typed), words, "{typed}");
        }
    }

    #[test]
    fn a_type_is_found_by_another_of_its_names() {
        let types = [
            of_type("Official receipt", &["OR"]),
            of_type("Certificate of tax withheld", &["2307", "BIR 2307"]),
        ];
        let named = |typed: &str| {
            type_named(typed, &types).map(|(alias, left)| (alias.type_name, alias.text, left))
        };
        let receipt = |text: &str, left: &str| {
            Some((
                "Official receipt".to_owned(),
                text.to_owned(),
                left.to_owned(),
            ))
        };
        let withheld = |text: &str, left: &str| {
            Some((
                "Certificate of tax withheld".to_owned(),
                text.to_owned(),
                left.to_owned(),
            ))
        };
        // An everyday word counts alone, in capitals, or beside a number.
        assert_eq!(named("or"), receipt("or", ""));
        assert_eq!(named("lease OR rent"), receipt("OR", "lease rent"));
        assert_eq!(named("or 551 meralco"), receipt("or", "551 meralco"));
        assert_eq!(named("meralco 551 or"), receipt("or", "meralco 551"));
        assert_eq!(named("551 or"), receipt("or", "551"));
        for typed in [
            "lease or rent",
            "or rent",
            "lease or",
            "551 lease or rent 7",
            "or rent 7",
        ] {
            assert_eq!(named(typed), None, "{typed}");
        }
        // The longest name wins, wherever it stands, and dots do not matter.
        assert_eq!(named("bir 2307 abc"), withheld("bir 2307", "abc"));
        assert_eq!(named("abc march 2307."), withheld("2307.", "abc march"));
        assert_eq!(named("OR for bir 2307"), withheld("bir 2307", "OR for"));
        // Nothing that is longer than what was typed, and nothing in quotes.
        assert_eq!(named(""), None);
        assert_eq!(named("bir"), None);
        assert_eq!(named("\"2307\""), None);
    }
}
