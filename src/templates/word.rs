//! The places in a Word file, such as `{{contact.name}}`, and a copy of the
//! file with them filled (W14.10, D-217). A Word file is a ZIP of XML parts.
//! They are read with bounds, in memory-safe code, and everything that is no
//! place goes over as it came. Word often keeps one place in several pieces
//! of a paragraph, each with its own look: the value takes the look of the
//! first.

use std::collections::BTreeMap;
use std::io::{Cursor, Read};
use std::ops::Range;

use flate2::read::DeflateDecoder;
use laravel::time::Timestamp;

use crate::formats::{ZipEntry, zip_list};
use crate::zip::Zip;

/// The largest file we fill: 30 MB. It is held in memory.
pub const LARGEST: i64 = 31_457_280;
/// The most it may unpack to: 200 MB.
const MOST_UNPACKED: u64 = 209_715_200;
/// The most letters between the brackets of a place.
const LONGEST: usize = 100;
/// The parts of a Word file that hold what people read.
const WORDS: [&str; 5] = ["document", "header", "footer", "footnotes", "endnotes"];

const DAMAGED: &str = "The template can't be opened. Send it again as a new Version.";
pub const TOO_LARGE: &str = "The template is too large to fill.";
const SIGNED: &str = "The template is digitally signed, and filling it would break the signature.";
const NOTHING: &str = "The template has no place that can be filled.";

/// The names of the places in `text`, as they are looked up: without spaces,
/// in small letters.
#[must_use]
pub fn places(text: &str) -> Vec<String> {
    found(text).into_iter().map(|(_, name)| name).collect()
}

/// Where each place is in `text`, brackets and all, and its name.
fn found(text: &str) -> Vec<(Range<usize>, String)> {
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(end) = text[from..].find("}}").map(|at| from + at) {
        // The nearest brackets before it: an open pair without an end is text.
        if let Some(start) = text[from..end].rfind("{{").map(|at| from + at) {
            let inside = &text[start + 2..end];
            let name: String = inside.split_whitespace().collect();
            if !name.is_empty() && !name.contains(['{', '}']) && inside.chars().count() <= LONGEST {
                found.push((start..end + 2, name.to_lowercase()));
            }
        }
        from = end + 2;
    }
    found
}

/// The Word file `file` with each place that `values` names filled, or why
/// that cannot be done. A place it does not name stays as it is written.
///
/// # Errors
///
/// Returns an error of ours, never one of the file's.
pub fn fill(
    file: &[u8],
    values: &BTreeMap<String, String>,
    made_at: Timestamp,
) -> laravel::Result<Result<Vec<u8>, &'static str>> {
    let Some(entries) = zip_list(&mut Cursor::new(file), file.len() as u64)? else {
        return Ok(Err(DAMAGED));
    };
    let mut zip = Zip::new(made_at)?;
    let mut filled = Vec::with_capacity(file.len());
    let (mut left, mut any) = (MOST_UNPACKED, false);
    for entry in entries {
        if entry.name.starts_with("_xmlsignatures/") {
            return Ok(Err(SIGNED));
        }
        // A folder holds nothing.
        if entry.name.ends_with('/') {
            continue;
        }
        let content = match unpacked(file, &entry, left) {
            Ok(content) => content,
            Err(why) => return Ok(Err(why)),
        };
        left -= content.len() as u64;
        let changed = holds_words(&entry.name)
            .then(|| std::str::from_utf8(&content).ok())
            .flatten()
            .and_then(|xml| fill_part(xml, values));
        any |= changed.is_some();
        zip.start(&entry.name, entry.packed_by != 0)?;
        zip.write(changed.as_deref().map_or(&content[..], str::as_bytes))?;
        zip.end()?;
        filled.append(&mut zip.take());
    }
    zip.finish()?;
    filled.append(&mut zip.take());
    Ok(if any { Ok(filled) } else { Err(NOTHING) })
}

/// What is in `entry`, of which at most `left` is read.
fn unpacked(file: &[u8], entry: &ZipEntry, left: u64) -> Result<Vec<u8>, &'static str> {
    let part = |from: usize, long: usize| {
        let end = from.checked_add(long)?;
        file.get(from..end)
    };
    let at = usize::try_from(entry.at).map_err(|_| DAMAGED)?;
    let header = part(at, 30)
        .filter(|header| header.starts_with(b"PK\x03\x04"))
        .ok_or(DAMAGED)?;
    let two = |at: usize| usize::from(u16::from_le_bytes([header[at], header[at + 1]]));
    let long = usize::try_from(entry.packed).map_err(|_| DAMAGED)?;
    let packed = part(at + 30 + two(26) + two(28), long).ok_or(DAMAGED)?;
    let mut content = Vec::new();
    let read = match entry.packed_by {
        0 => packed.take(left + 1).read_to_end(&mut content),
        8 => DeflateDecoder::new(packed)
            .take(left + 1)
            .read_to_end(&mut content),
        _ => return Err(DAMAGED),
    };
    if read.is_err() {
        return Err(DAMAGED);
    }
    if content.len() as u64 > left {
        return Err(TOO_LARGE);
    }
    Ok(content)
}

fn holds_words(name: &str) -> bool {
    name.strip_prefix("word/")
        .and_then(|name| name.strip_suffix(".xml"))
        .is_some_and(|name| {
            let name = name.trim_end_matches(|c: char| c.is_ascii_digit());
            WORDS.contains(&name)
        })
}

/// A piece of text in a part: where its opening tag is, and its letters.
struct Piece {
    tag: Range<usize>,
    text: Range<usize>,
}

/// Opens a piece of text whose spaces at the start and the end are kept.
const OPEN: &str = "<w:t xml:space=\"preserve\">";

/// `xml` with its places filled; none when it has none that `values` names.
fn fill_part(xml: &str, values: &BTreeMap<String, String>) -> Option<String> {
    let mut out = String::with_capacity(xml.len());
    let mut written = 0;
    for pieces in paragraphs(xml) {
        let whole: String = pieces
            .iter()
            .map(|piece| &xml[piece.text.clone()])
            .collect();
        let edits: Vec<(Range<usize>, &String)> = found(&whole)
            .into_iter()
            .filter_map(|(at, name)| Some((at, values.get(&name)?)))
            .collect();
        if edits.is_empty() {
            continue;
        }
        let mut start = 0;
        for piece in &pieces {
            let here = start..start + piece.text.len();
            start = here.end;
            let touched = edits
                .iter()
                .any(|(at, _)| at.start < here.end && at.end > here.start);
            if !touched {
                continue;
            }
            out.push_str(&xml[written..piece.tag.start]);
            out.push_str(OPEN);
            let mut at = here.start;
            for (place, value) in &edits {
                if place.end <= here.start || place.start >= here.end {
                    continue;
                }
                if place.start >= here.start {
                    out.push_str(&whole[at..place.start]);
                    escape(value, &mut out);
                }
                at = place.end.min(here.end);
            }
            out.push_str(&whole[at..here.end]);
            written = piece.text.end;
        }
    }
    if written == 0 {
        return None;
    }
    out.push_str(&xml[written..]);
    Some(out)
}

/// The pieces of text of each paragraph, in order. A tab or a new line ends
/// one here too: no place goes over it.
fn paragraphs(xml: &str) -> Vec<Vec<Piece>> {
    let mut all = Vec::new();
    let mut now: Vec<Piece> = Vec::new();
    let mut from = 0;
    while let Some(open) = xml[from..].find('<').map(|at| from + at) {
        let Some(close) = xml[open..].find('>').map(|at| open + at + 1) else {
            break;
        };
        from = close;
        let tag = &xml[open + 1..close - 1];
        let name = tag
            .split(|c: char| c.is_whitespace())
            .next()
            .unwrap_or_default();
        match name.trim_end_matches('/') {
            "w:t" if !tag.ends_with('/') => {
                let Some(end) = xml[close..].find('<').map(|at| close + at) else {
                    break;
                };
                now.push(Piece {
                    tag: open..close,
                    text: close..end,
                });
                from = end;
            }
            "w:p" | "/w:p" | "w:tab" | "w:br" | "w:cr" => all.push(std::mem::take(&mut now)),
            _ => {}
        }
    }
    all.push(now);
    all
}

/// Write `value` as text of a Word file: a new line is Word's own, and what
/// XML has no room for is left out.
fn escape(value: &str, out: &mut String) {
    for letter in value.trim().chars() {
        match letter {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\n' => {
                out.push_str("</w:t><w:br/>");
                out.push_str(OPEN);
            }
            '\u{fffe}' | '\u{ffff}' => {}
            _ if letter.is_control() => {}
            _ => out.push(letter),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write as _;

    use flate2::Compression;
    use flate2::write::DeflateEncoder;

    use std::collections::BTreeMap;

    use super::{TOO_LARGE, ZipEntry, escape, fill_part, holds_words, unpacked};

    /// A ZIP file of one entry, "a", with what Word puts after the name.
    fn file(packed_by: u64, packed: &[u8]) -> (Vec<u8>, ZipEntry) {
        let mut file = b"before".to_vec();
        let at = file.len() as u64;
        file.extend_from_slice(b"PK\x03\x04");
        file.extend_from_slice(&[0; 22]);
        file.extend_from_slice(&1_u16.to_le_bytes());
        file.extend_from_slice(&3_u16.to_le_bytes());
        file.extend_from_slice(b"a+++");
        file.extend_from_slice(packed);
        file.extend_from_slice(b"after");
        let entry = ZipEntry {
            name: "a".to_owned(),
            packed_by,
            packed: packed.len() as u64,
            at,
        };
        (file, entry)
    }

    #[test]
    fn an_entry_is_read_whole_or_not_at_all() {
        let mut deflated = DeflateEncoder::new(Vec::new(), Compression::default());
        deflated.write_all(b"words").expect("in memory");
        let deflated = deflated.finish().expect("in memory");
        for (packed_by, packed) in [(0, &b"words"[..]), (8, &deflated)] {
            let (file, entry) = file(packed_by, packed);
            assert_eq!(unpacked(&file, &entry, 5), Ok(b"words".to_vec()));
            assert_eq!(unpacked(&file, &entry, 4), Err(TOO_LARGE));
        }
    }

    #[test]
    fn only_the_parts_people_write_in_are_filled() {
        for name in ["word/document.xml", "word/header2.xml"] {
            assert!(holds_words(name), "{name}");
        }
        for name in [
            "word/settings.xml",
            "docProps/document.xml",
            "word/document",
        ] {
            assert!(!holds_words(name), "{name}");
        }
    }

    /// What holds no letter of a place stays to the letter, tags and all.
    #[test]
    fn only_the_pieces_a_place_is_in_change() {
        let values = BTreeMap::from([
            ("a".to_owned(), "Ana".to_owned()),
            ("b".to_owned(), "Ben".to_owned()),
        ]);
        let new = "<w:t xml:space=\"preserve\">";
        for (xml, filled) in [
            (
                "<w:t>Dear </w:t><w:t>{{a}}</w:t><w:t>, hello</w:t>",
                format!("<w:t>Dear </w:t>{new}Ana</w:t><w:t>, hello</w:t>"),
            ),
            (
                "<w:t>{{a}} and </w:t><w:t>{{b}}</w:t>",
                format!("{new}Ana and </w:t>{new}Ben</w:t>"),
            ),
            // An empty piece in the middle of a place has no end to write to.
            (
                "<w:t>{{a</w:t><w:t/><w:t>}}</w:t>",
                format!("{new}Ana</w:t><w:t/>{new}</w:t>"),
            ),
        ] {
            assert_eq!(fill_part(xml, &values), Some(filled), "{xml}");
        }
    }

    #[test]
    fn what_xml_has_no_room_for_is_left_out() {
        let mut out = String::new();
        escape("a\u{fffe}b\u{ffff}c\u{1}d & <e>", &mut out);
        assert_eq!(out, "abcd &amp; &lt;e&gt;");
    }
}
