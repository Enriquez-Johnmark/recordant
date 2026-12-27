//! The reference number in a QR code or barcode (W14.5, D-218). What a code
//! holds is anyone's text: only what is plainly the number of a Document is
//! proposed, and everything else is left alone.

use std::collections::BTreeSet;

/// The most letters a reference has (`src/details.rs`).
const LONGEST: usize = 100;

/// What a code calls the number of a Document, without spaces and signs.
const NAMES: [&str; 37] = [
    "invoice",
    "invoiceno",
    "invoicenumber",
    "invoicenum",
    "inv",
    "invno",
    "invnum",
    "salesinvoiceno",
    "serviceinvoiceno",
    "sino",
    "sinumber",
    "receipt",
    "receiptno",
    "receiptnumber",
    "receiptnum",
    "officialreceiptno",
    "orno",
    "ornumber",
    "crno",
    "arno",
    "billno",
    "billnumber",
    "billingno",
    "billinginvoiceno",
    "soano",
    "drno",
    "pono",
    "docno",
    "docnumber",
    "documentno",
    "documentnumber",
    "ref",
    "refno",
    "refnumber",
    "reference",
    "referenceno",
    "referencenumber",
];

/// The kind of a code, as `containers/reader/read.py` says it.
pub const SQUARE: &str = "square";

/// The number the codes of one page hold, and whether a square code (a QR
/// code or one like it) says it. A square one comes before bars, which are
/// more often a parcel's or a form's. None when two of a kind disagree.
#[must_use]
pub fn reference(codes: &[(String, String)]) -> Option<(String, bool)> {
    [true, false].into_iter().find_map(|square| {
        let said: BTreeSet<String> = codes
            .iter()
            .filter(|(kind, _)| (kind == SQUARE) == square)
            .filter_map(|(_, text)| number(text))
            .collect();
        // Two that disagree are not decided by the other kind either way.
        let mut said = said.into_iter();
        let first = said.next()?;
        Some(said.next().is_none().then_some((first, square)))
    })?
}

/// The number of a Document that a code with this `text` holds.
fn number(text: &str) -> Option<String> {
    let text = text.trim();
    // A payment code (QR Ph, EMVCo) begins so: it says where money goes.
    if text.starts_with("000201") {
        return None;
    }
    if let Ok(serde_json::Value::Object(said)) = serde_json::from_str(text) {
        return said.iter().find_map(|(name, value)| {
            let value = match value {
                serde_json::Value::String(value) => value.clone(),
                serde_json::Value::Number(value) => value.to_string(),
                _ => return None,
            };
            named(name).then(|| plain(&value)).flatten()
        });
    }
    if let Some((_, rest)) = text.split_once("://") {
        let (_, asked) = rest.split_once('?')?;
        let asked = asked.split('#').next().unwrap_or_default();
        return pairs(asked, &['&', ';'])
            .find(|(name, _)| named(name))
            .and_then(|(_, value)| plain(&unescaped(value)?));
    }
    pairs(text, &['\n', '\r', ';', '|', ',', '\t'])
        .find(|(name, _)| named(name))
        .and_then(|(_, value)| plain(value))
        .or_else(|| plain(text))
}

fn named(name: &str) -> bool {
    let name: String = name
        .chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect();
    NAMES.contains(&name.as_str())
}

/// `name: value` or `name=value`, for each part between `ends`.
fn pairs<'a>(text: &'a str, ends: &'a [char]) -> impl Iterator<Item = (&'a str, &'a str)> {
    text.split(ends)
        .filter_map(|part| part.split_once([':', '=']))
}

/// `text` if it can be a number of a Document by itself: letters, digits and
/// what stands between them, with a digit at least.
fn plain(text: &str) -> Option<String> {
    let text = text.trim();
    let fits = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '/' | '_' | '#' | ' ');
    let digits = text.chars().filter(char::is_ascii_digit).count();
    let words = text.split(' ').count();
    (text.len() <= LONGEST && text.len() >= 3 && digits > 0 && words <= 4 && text.chars().all(fits))
        .then(|| text.to_owned())
}

/// A value of an address, as it was before it was put in one.
fn unescaped(value: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(value.len());
    let mut rest = value.bytes();
    while let Some(byte) = rest.next() {
        bytes.push(match byte {
            b'+' => b' ',
            b'%' => {
                let digit = |byte: Option<u8>| char::from(byte?).to_digit(16);
                let (high, low) = (digit(rest.next())?, digit(rest.next())?);
                u8::try_from(high * 16 + low).ok()?
            }
            byte => byte,
        });
    }
    String::from_utf8(bytes).ok()
}
