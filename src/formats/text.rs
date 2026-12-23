//! Files made of letters: notes and lists, and the kinds written in letters
//! (email, SVG, draw.io, DXF). A web page or a script is one too, and is
//! refused.

use super::{Format, Kept, PROGRAM, WEB_PAGE, full, kept};

/// The start of the file as text, or `None` when it is no text: UTF-8,
/// UTF-16 as Excel and Notepad save it, or the older one-byte letters of
/// Windows ("Peñaflor" saved by Excel).
pub fn read(head: &[u8], goes_on: bool) -> Option<String> {
    let text = if head.starts_with(&[0xFF, 0xFE]) {
        utf16(head, u16::from_le_bytes)?
    } else if head.starts_with(&[0xFE, 0xFF]) {
        utf16(head, u16::from_be_bytes)?
    } else {
        match std::str::from_utf8(head) {
            Ok(text) => text.trim_start_matches('\u{feff}').to_owned(),
            // Its last letter may be cut in the middle where the file goes on.
            Err(error) if error.error_len().is_none() && goes_on => {
                String::from_utf8_lossy(&head[..error.valid_up_to()]).into_owned()
            }
            Err(_) => one_byte(head)?,
        }
    };
    let written = |c: char| !c.is_control() || matches!(c, '\t' | '\n' | '\r' | '\u{c}' | '\u{1a}');
    text.chars().all(written).then_some(text)
}

fn utf16(head: &[u8], unit: fn([u8; 2]) -> u16) -> Option<String> {
    let units = head[2..].as_chunks::<2>().0.iter().map(|two| unit(*two));
    let mut text = String::new();
    let mut letters = char::decode_utf16(units).peekable();
    while let Some(letter) = letters.next() {
        match letter {
            Ok(letter) => text.push(letter),
            // The last one, cut in the middle.
            Err(_) if letters.peek().is_none() => {}
            Err(_) => return None,
        }
    }
    Some(text)
}

/// Windows-1252, where most of the file is plain letters: any bytes can be
/// read as it.
fn one_byte(head: &[u8]) -> Option<String> {
    let (text, _, _) = encoding_rs::WINDOWS_1252.decode(head);
    let plain = head.iter().filter(|byte| byte.is_ascii()).count();
    (plain * 10 >= head.len() * 7).then(|| text.into_owned())
}

/// What a text is.
pub fn judge(text: &str, ending: &str) -> Result<Format, &'static str> {
    let start = text.trim_start();
    if start.starts_with("#!") || start.starts_with("%!PS") {
        return Err(PROGRAM);
    }
    if start.starts_with('<') {
        return match first_element(start).as_deref() {
            Some("svg") => Ok(full("image/svg+xml")),
            Some("mxfile" | "mxgraphmodel") => Ok(full("application/vnd.jgraph.mxfile")),
            Some("html" | "head" | "body" | "script" | "iframe" | "!doctype") => Err(WEB_PAGE),
            // A note may begin with an angle bracket.
            None => Ok(full("text/plain")),
            Some(_) if infer::text::is_html(start.as_bytes()) => Err(WEB_PAGE),
            Some(_) if start.starts_with("<?xml") => Err("XML files aren't accepted."),
            Some(_) => Ok(full("text/plain")),
        };
    }
    if is_drawing(start) {
        return Ok(kept("image/vnd.dxf", Kept::Kind));
    }
    if is_email(start, ending) {
        return Ok(full("message/rfc822"));
    }
    Ok(full(if ending == "csv" {
        "text/csv"
    } else {
        "text/plain"
    }))
}

/// The name of the first element, in small letters and without its prefix,
/// after the XML declaration, comments and an SVG's document type. For the
/// document type of anything else, `!doctype`.
fn first_element(text: &str) -> Option<String> {
    let mut rest = text;
    loop {
        rest = rest.trim_start().strip_prefix('<')?;
        let (skipped, end) = if let Some(comment) = rest.strip_prefix("!--") {
            (comment, "-->")
        } else if let Some(declaration) = rest.strip_prefix('?') {
            (declaration, "?>")
        } else if rest
            .get(..8)
            .is_some_and(|name| name.eq_ignore_ascii_case("!doctype"))
        {
            let kind = rest[8..].trim_start();
            if !kind
                .get(..3)
                .is_some_and(|kind| kind.eq_ignore_ascii_case("svg"))
            {
                return Some("!doctype".to_owned());
            }
            // Its own declarations, which hold angle brackets, are in square ones.
            let bracket = rest
                .find('[')
                .filter(|at| rest.find('>').is_none_or(|end| *at < end));
            (rest, if bracket.is_some() { "]>" } else { ">" })
        } else {
            let name: String = rest
                .chars()
                .take_while(|c| c.is_alphanumeric() || matches!(c, ':' | '_' | '-' | '.'))
                .collect();
            let name = name.rsplit(':').next().unwrap_or_default().to_lowercase();
            return (!name.is_empty()).then_some(name);
        };
        rest = &skipped[skipped.find(end)? + end.len()..];
    }
}

/// A DXF drawing starts with a section, after comments if it has any: pairs
/// of lines, a number and what it stands for.
fn is_drawing(text: &str) -> bool {
    let mut lines = text.lines().map(str::trim);
    while let (Some(code), Some(value)) = (lines.next(), lines.next()) {
        match (code, value) {
            ("999", _) => {}
            ("0", "SECTION") => return true,
            _ => return false,
        }
    }
    false
}

/// An email as saved by a mail program: lines such as `From: ...` before the
/// first empty one, with one only a mail program writes. A memo has the
/// first kind too, so without that the name must say so.
fn is_email(text: &str, ending: &str) -> bool {
    let mut names = Vec::new();
    for line in text.lines().take_while(|line| !line.is_empty()) {
        if line.starts_with([' ', '\t']) && !names.is_empty() {
            continue;
        }
        let Some((name, _)) = line.split_once(':') else {
            return false;
        };
        if name.is_empty() || !name.bytes().all(|b| b.is_ascii_graphic()) {
            return false;
        }
        names.push(name.to_ascii_lowercase());
    }
    let has = |wanted: &[&str]| names.iter().any(|name| wanted.contains(&name.as_str()));
    has(&["from", "to", "subject", "date"])
        && (ending == "eml" || has(&["received", "message-id", "mime-version", "return-path"]))
}
