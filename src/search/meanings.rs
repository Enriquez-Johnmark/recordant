//! The same thing in Filipino and in English (W9.4, D-211): "resibo" finds
//! what says "receipt", and the other way round. The list is the product's,
//! the same for every company, and changes with a release.
//!
//! A word finds the other language's words, never another word of its own:
//! whoever types "lease" does not mean everything about "rent". Between
//! quotes a word is only itself.

/// Filipino on the left, with the forms of it that do not begin alike, and
/// English on the right. A word is on one side of one line.
const MEANINGS: [(&[&str], &[&str]); 36] = [
    (&["resibo"], &["receipt"]),
    (&["kasunduan", "kontrata"], &["contract", "agreement"]),
    (
        &["bayad", "binayaran", "nagbayad", "pagbabayad", "pambayad"],
        &["payment", "paid"],
    ),
    (
        &["upa", "renta", "pagpapaupa", "paupahan"],
        &["rent", "lease"],
    ),
    (&["sahod", "sweldo", "suweldo"], &["salary", "wage"]),
    (&["buwis"], &["tax", "taxes"]),
    (&["titulo"], &["title"]),
    (&["lupa"], &["land"]),
    (&["bahay"], &["house"]),
    (&["benta", "bentahan", "pagbebenta"], &["sale"]),
    (&["bili", "binili", "pagbili", "pagbibili"], &["purchase"]),
    (&["utang", "pautang", "pagkakautang"], &["loan", "debt"]),
    (&["liham", "sulat"], &["letter"]),
    (&["kasulatan"], &["deed"]),
    (&["pahintulot", "permiso"], &["permit", "permission"]),
    (&["lisensya", "lisensiya"], &["license", "licence"]),
    (&["kumpanya", "kompanya"], &["company"]),
    (
        &["empleyado", "kawani", "manggagawa"],
        &["employee", "worker"],
    ),
    (&["pirma", "lagda", "nilagdaan"], &["signature", "signed"]),
    (&["sertipiko", "katibayan"], &["certificate", "proof"]),
    (&["kuryente", "koryente"], &["electricity", "electric"]),
    (&["tubig"], &["water"]),
    (&["seguro"], &["insurance"]),
    (&["abogado"], &["lawyer", "attorney"]),
    (&["hukuman", "korte"], &["court"]),
    (&["reklamo"], &["complaint"]),
    (&["sasakyan"], &["vehicle"]),
    (&["gusali"], &["building"]),
    (&["bangko"], &["bank"]),
    (&["ari", "pagmamay"], &["property", "ownership"]),
    (&["mana", "pamana"], &["inheritance", "estate"]),
    (&["kapanganakan"], &["birth"]),
    (&["kasal"], &["marriage"]),
    (&["kapangyarihan"], &["power"]),
    (&["pulong"], &["meeting"]),
    (&["ulat"], &["report"]),
];

/// The other language's words for `word`, in small letters; none for a word
/// that is not on the list.
pub(super) fn of(word: &str) -> &'static [&'static str] {
    // "receipts" and "contracts" are on it as "receipt" and "contract".
    let one = word.strip_suffix('s').unwrap_or(word);
    MEANINGS
        .iter()
        .find_map(|(filipino, english)| {
            let on = |side: &[&str]| side.contains(&word) || side.contains(&one);
            if on(filipino) {
                Some(*english)
            } else {
                on(english).then_some(*filipino)
            }
        })
        .unwrap_or_default()
}

/// Every word on the list.
pub(super) fn all() -> Vec<&'static str> {
    MEANINGS
        .iter()
        .flat_map(|(filipino, english)| filipino.iter().chain(*english).copied())
        .collect()
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn a_word_finds_the_other_languages_words() {
        assert_eq!(of("resibo"), ["receipt"]);
        assert_eq!(of("receipts"), ["resibo"]);
        assert_eq!(of("kontrata"), ["contract", "agreement"]);
        assert_eq!(of("agreement"), ["kasunduan", "kontrata"]);
        assert_eq!(of("taxes"), ["buwis"]);
        assert!(of("lease").iter().all(|word| *word != "rent"));
        for word in ["", "s", "meralco", "resi", "receiptx"] {
            assert!(of(word).is_empty(), "{word}");
        }
    }

    #[test]
    fn every_word_is_there_once_in_small_letters() {
        let mut seen = HashSet::new();
        for word in all() {
            assert!(seen.insert(word), "{word} is there twice");
            assert!(word.bytes().all(|byte| byte.is_ascii_lowercase()), "{word}");
        }
        assert!(seen.len() > 90);
    }
}
