//! Holding what AI said against the page it says it from (W14.2, D-262). It
//! gives the words as the page has them, and the value it takes from them:
//! only words that stand on that page, and a value they say, are kept. So an
//! answer can be about the wrong thing, which a person sees, and never about
//! something that is on no page.

use laravel::time::civil::Date;

use super::Page;
use crate::details::{self, Amount};
use crate::{document_types, facts, tin};

/// The longest words that are taken from a page, in characters.
const LONGEST: usize = 255;

/// `words` as one line, when they stand on the page of `pages` with that
/// number. How the words are spread over lines makes no difference.
pub(crate) fn words(pages: &[Page], page: i32, words: &str) -> Option<String> {
    let body = &pages.iter().find(|one| one.page == page)?.body;
    let words = line(words);
    let fits = !words.is_empty() && words.chars().count() <= LONGEST;
    let stands = || {
        let body = line(body);
        body.match_indices(&words).any(|(at, found)| {
            let before: String = body[..at].chars().rev().take(2).collect();
            let after: String = body[at + found.len()..].chars().take(2).collect();
            let ends: String = words.chars().rev().take(1).collect();
            !goes_on(&words, &before) && !goes_on(&ends, &after)
        })
    };
    (fits && stands()).then_some(words)
}

/// Whether the first character of `words` and `beside`, what stands next to
/// it read away from it, are of one word or number: "12" goes on in
/// "12,345.50", and "SI" in "SI-0045".
fn goes_on(words: &str, beside: &str) -> bool {
    let Some(own) = words.chars().next().filter(|c| c.is_alphanumeric()) else {
        return false;
    };
    let mut beside = beside.chars();
    match (beside.next(), beside.next()) {
        (Some('-' | '/'), Some(next)) => next.is_alphanumeric(),
        (Some(',' | '.'), Some(next)) => own.is_ascii_digit() && next.is_ascii_digit(),
        (Some(next), _) => next.is_alphanumeric(),
        (None, _) => false,
    }
}

fn line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The months in the languages of our records, by their first letters.
const MONTHS: [&[&str]; 12] = [
    &["jan", "ene"],
    &["feb", "peb"],
    &["mar"],
    &["apr", "abr"],
    &["may"],
    &["jun", "hun"],
    &["jul", "hul"],
    &["aug", "ago"],
    &["sep", "set"],
    &["oct", "okt"],
    &["nov", "nob"],
    &["dec", "dis"],
];

/// The whole names, so that "Marketing" is no March.
const NAMES: [&str; 25] = [
    "january",
    "february",
    "march",
    "april",
    "may",
    "june",
    "july",
    "august",
    "september",
    "october",
    "november",
    "december",
    "enero",
    "pebrero",
    "marso",
    "abril",
    "mayo",
    "hunyo",
    "hulyo",
    "agosto",
    "setyembre",
    "oktubre",
    "nobyembre",
    "disyembre",
    "sept",
];

/// The month `word` names, from 1.
fn month(word: &str) -> Option<i8> {
    let word = word.to_lowercase();
    let named = word.len() == 3 || NAMES.contains(&word.as_str());
    let place = MONTHS
        .iter()
        .position(|starts| starts.iter().any(|start| word.starts_with(start)))?;
    i8::try_from(place + 1).ok().filter(|_| named)
}

/// `day`, written as `2026-03-05`, when `words` say it: its year, its month
/// by name or number, and its day. Which of two numbers is the month is not
/// known from a page, so a person looks.
pub(crate) fn day(words: &str, day: &str) -> Option<Date> {
    let date = day
        .parse::<Date>()
        .ok()
        .filter(|date| date.to_string() == day)?;
    if !details::YEARS.contains(&date.year()) {
        return None;
    }
    let mut numbers = Vec::new();
    let mut months = Vec::new();
    for part in parts(words) {
        let digits = part.trim_end_matches(|c: char| c.is_ascii_alphabetic());
        if let Ok(number) = digits.parse::<i16>() {
            // "5th", and "26" for 2026.
            numbers.push((number, digits.len()));
        } else {
            months.extend(month(part));
        }
    }
    let mut takes = |fits: &dyn Fn(i16, usize) -> bool| {
        let place = numbers
            .iter()
            .position(|(number, long)| fits(*number, *long));
        place.map(|place| numbers.remove(place)).is_some()
    };
    let year = date.year();
    let said = takes(&|number, long| long == 4 && number == year)
        || takes(&|number, long| long == 2 && year >= 2000 && number == year - 2000);
    let by_name = !months.is_empty();
    let month = if by_name {
        months.contains(&date.month())
    } else {
        takes(&|number, long| long <= 2 && number == i16::from(date.month()))
    };
    let day = takes(&|number, long| long <= 2 && number == i16::from(date.day()));
    (said && month && day).then_some(date)
}

/// The words and numbers of `text`, letters and digits together.
fn parts(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|part| !part.is_empty())
}

/// How the pages may write a currency that is not the peso.
const SIGNS: [(&str, &[&str]); 8] = [
    ("USD", &["$", "dollar"]),
    ("EUR", &["€", "euro"]),
    ("JPY", &["¥", "yen"]),
    ("SGD", &["s$", "singapore dollar"]),
    ("HKD", &["hk$", "hong kong dollar"]),
    ("CNY", &["¥", "rmb", "yuan"]),
    ("AUD", &["a$", "australian dollar"]),
    ("GBP", &["£", "pound"]),
];

/// The amount `number` in `currency`, when `words` say that number and
/// `body`, the page, that currency. A page of ours that names none is in
/// pesos.
pub(crate) fn amount(words: &str, body: &str, number: &str, currency: &str) -> Option<Amount> {
    let wanted = details::amount(number, currency).ok()?;
    let said = words
        .split(|c: char| !c.is_ascii_digit() && !matches!(c, ',' | '.'))
        .map(|part| part.trim_matches([',', '.']))
        .filter_map(|part| document_types::decimal(part, 2))
        .filter_map(|part| details::amount(&part, currency).ok())
        .any(|one| one == wanted);
    let body = body.to_lowercase();
    let signs = SIGNS.iter().find(|(code, _)| *code == currency);
    let named = currency == "PHP"
        || body.contains(&currency.to_lowercase())
        || signs.is_some_and(|(_, signs)| signs.iter().any(|sign| body.contains(sign)));
    (said && named).then_some(wanted)
}

/// The number `number`, with at most six places, when `words` say it.
pub(crate) fn number(words: &str, number: &str) -> Option<String> {
    let read = |typed: &str| document_types::decimal(typed, 6).map(|read| facts::plain(&read));
    let wanted = read(number)?;
    words
        .split(|c: char| !c.is_ascii_digit() && !matches!(c, ',' | '.'))
        .map(|part| part.trim_matches([',', '.']))
        .filter_map(read)
        .any(|one| one == wanted)
        .then_some(wanted)
}

/// The digits of the TIN that `words` are, or end with.
pub(crate) fn tax_number(words: &str) -> Option<String> {
    let from = words.find(|c: char| c.is_ascii_digit())?;
    words.get(from..).and_then(tin::digits)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(body: &str) -> [Page; 1] {
        [Page {
            page: 3,
            body: body.to_owned(),
        }]
    }

    #[test]
    fn words_stand_on_the_page_they_are_said_from() {
        let pages = page("Invoice No.\n SI-0045 of  Santos\tSupply, Inc.");
        for (said, kept) in [
            ("SI-0045", Some("SI-0045")),
            ("Santos Supply, Inc.", Some("Santos Supply, Inc.")),
            (" Santos\n Supply ", Some("Santos Supply")),
            ("SI-004", None),
            ("SI", None),
            ("0045", None),
            ("I-0045", None),
            ("santos supply", None),
            ("Reyes", None),
            ("", None),
            ("  ", None),
        ] {
            assert_eq!(words(&pages, 3, said).as_deref(), kept, "{said}");
        }
        assert_eq!(words(&pages, 1, "SI-0045"), None, "another page");
        // A number that begins within another one and stands there alone too.
        assert!(words(&page("10045 and 45"), 3, "45").is_some());
        // Part of an amount is another amount.
        let amount = page("No.77 Php 12,345.50, paid. 5.");
        for (said, stands) in [
            ("Php 12", false),
            ("Php 12,345", false),
            ("345.50", false),
            ("50", false),
            ("Php 12,345.50", true),
            ("77", true),
            ("5", true),
        ] {
            assert_eq!(words(&amount, 3, said).is_some(), stands, "{said}");
        }
        let long = "a".repeat(256);
        assert_eq!(words(&page(&long), 3, &long), None);
        assert!(words(&page(&long[1..]), 3, &long[1..]).is_some());
    }

    #[test]
    fn a_day_is_one_the_words_say() {
        for (words, said) in [
            ("March 5, 2026", "2026-03-05"),
            ("this 5th day of March, 2026", "2026-03-05"),
            ("05-MAR-26", "2026-03-05"),
            ("03/05/2026", "2026-03-05"),
            ("03/05/2026", "2026-05-03"),
            ("5/3/26", "2026-03-05"),
            ("2026-03-05", "2026-03-05"),
            ("ika-5 ng Marso 2026", "2026-03-05"),
            ("Sept. 9, 1999", "1999-09-09"),
            ("Disyembre 12, 2025", "2025-12-12"),
            ("Mayo 5, 2005", "2005-05-05"),
            ("05/05/2005", "2005-05-05"),
        ] {
            assert!(day(words, said).is_some(), "{words}, {said}");
        }
        for (words, said) in [
            ("March 5, 2026", "2026-03-06"),
            ("March 5, 2026", "2026-05-03"),
            ("March 5, 2026", "2025-03-05"),
            ("March 5", "2026-03-05"),
            ("March 2026", "2026-03-20"),
            ("March 2026", "2026-03-01"),
            ("Marketing 5, 2026", "2026-03-05"),
            ("05/2005", "2005-05-05"),
            ("March 5, 99", "1999-03-05"),
            ("March 5, 2026", "March 5, 2026"),
            ("March 5, 2026", "2026-3-5"),
            ("February 30, 2026", "2026-02-30"),
            ("March 5, 0206", "0206-03-05"),
            ("125 March 2026", "2026-03-12"),
            ("", "2026-03-05"),
        ] {
            assert!(day(words, said).is_none(), "{words}, {said}");
        }
    }

    #[test]
    fn an_amount_is_a_number_the_words_say() {
        let says = |words: &str, number: &str, currency: &str| {
            amount(words, words, number, currency).map(|amount| amount.amount)
        };
        for (words, number, currency, kept) in [
            ("Php 12,345.50", "12345.50", "PHP", "12345.50"),
            ("₱12,345.5", "12,345.50", "PHP", "12345.50"),
            ("Total: P1,000.", "1000", "PHP", "1000.00"),
            ("US$ 20.00", "20", "USD", "20.00"),
            ("20.00 usd", "20", "USD", "20.00"),
            ("HK$ 20", "20", "HKD", "20.00"),
        ] {
            assert_eq!(
                says(words, number, currency).as_deref(),
                Some(kept),
                "{words}"
            );
        }
        for (words, number, currency) in [
            ("Php 12,345.50", "2345.50", "PHP"),
            ("Php 12,345.50", "12345", "PHP"),
            ("twenty pesos", "20", "PHP"),
            ("Php 20", "20", "USD"),
            ("Php 20", "20", "XYZ"),
            ("Php 20", "", "PHP"),
        ] {
            assert_eq!(says(words, number, currency), None, "{words}, {number}");
        }
        // The page says the currency, which is often not beside the number.
        assert!(amount("20.00", "In euro. 20.00", "20", "EUR").is_some());
    }

    #[test]
    fn a_tax_number_is_one_with_or_without_its_name() {
        for words in [
            "123-456-789-000",
            "TIN: 123-456-789-000",
            "VAT Reg. TIN 123 456 789 00000",
        ] {
            assert_eq!(
                tax_number(words).as_deref(),
                Some("12345678900000"),
                "{words}"
            );
        }
        for words in ["TIN", "TIN 123-456", "123-456-789-000 and more"] {
            assert_eq!(tax_number(words), None, "{words}");
        }
    }
}
