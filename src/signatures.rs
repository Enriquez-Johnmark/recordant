//! Digital signatures in PDFs (W2.11, D-159): whether a file holds one. A
//! signed PDF is never rewritten, because any change breaks its signature
//! (D-031); its text goes in a sidecar, never in an OCR layer (D-049).
//!
//! The worker asks while it reads the file at its arrival, and the answer is
//! kept with the Original file. So is whether what was signed is still as it
//! was ([`state`], W14.9, D-227); never that a signature is valid, which would
//! say who signed and that their certificate is good.
//!
//! Every signature names the bytes it covers in a `/ByteRange` (ISO 32000-1,
//! 12.8.1), counted from the start of the file, so its dictionary cannot sit
//! inside a compressed stream, and names are not encrypted in an encrypted
//! PDF. Looking for that name in the file's bytes therefore finds every
//! signature without parsing the file, however broken it is. An empty
//! signature field has no `/ByteRange` and is not a signature. The name
//! somewhere else, such as in an attached file, counts as one: in doubt a
//! PDF is signed, and nothing rewrites it.

use std::io::SeekFrom;
use std::path::Path;

use tokio::io::{AsyncReadExt, AsyncSeekExt};

use crate::tools::{self, Ending, Task, Tools};

/// How a signed PDF is against what was signed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// As it was when it was last signed.
    Intact,
    /// What was signed is as it was, and something was added after the last
    /// signature.
    AddedTo,
    /// Changed after it was signed.
    Changed,
    /// Nobody could tell: it is broken, or signed in a way we do not know.
    Unclear,
}

impl State {
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Intact => "intact",
            Self::AddedTo => "added_to",
            Self::Changed => "changed",
            Self::Unclear => "unclear",
        }
    }
}

/// How the signed PDF at `file` is against what was signed. `into` is an
/// empty folder for what the tool hands back.
///
/// # Errors
///
/// When the tool could not be started: the file waits.
pub async fn state(tools: &Tools, file: &Path, into: &Path) -> laravel::Result<State> {
    let Ending::Made(_) = tools::run(tools, Task::Signatures, file, into).await? else {
        return Ok(State::Unclear);
    };
    let said = tokio::fs::read(into.join("1")).await?;
    let mut file = tokio::fs::File::open(file).await?;
    let size = file.metadata().await?.len();
    let mut newest = 0;
    let mut changed = false;
    let Some(signatures) = listed(&String::from_utf8_lossy(&said)) else {
        return Ok(State::Unclear);
    };
    for signature in signatures {
        match signature.verdict {
            Verdict::Holds => {}
            Verdict::Broken => changed = true,
            Verdict::Unknown => return Ok(State::Unclear),
        }
        let (from, to) = signature.left_out;
        // What a signature leaves out is itself and nothing else, or more
        // could be written there without breaking it.
        if signature.end > size || !is_a_signature(&mut file, from, to).await? {
            return Ok(State::Unclear);
        }
        newest = newest.max(signature.end);
    }
    Ok(match (changed, newest == size) {
        (true, _) => State::Changed,
        (false, true) => State::Intact,
        (false, false) => State::AddedTo,
    })
}

/// The largest place for a signature that is read: far more than one takes
/// with all its certificates and time-stamps.
const LARGEST: u64 = 4 << 20;

/// Whether from `from` to `to` there is one string of hex digits and nothing
/// else, which is how a signature is written.
async fn is_a_signature(file: &mut tokio::fs::File, from: u64, to: u64) -> laravel::Result<bool> {
    if to.saturating_sub(from) > LARGEST {
        return Ok(false);
    }
    file.seek(SeekFrom::Start(from)).await?;
    let mut there = Vec::new();
    file.take(to.saturating_sub(from))
        .read_to_end(&mut there)
        .await?;
    Ok(matches!(
        there.as_slice(),
        [b'<', digits @ .., b'>'] if digits.iter().all(|c| c.is_ascii_hexdigit() || c.is_ascii_whitespace())
    ))
}

/// What the tool says of one signature.
#[derive(Debug, PartialEq, Eq)]
struct Signature {
    verdict: Verdict,
    /// From where to where the file is not covered: the signature's own place.
    left_out: (u64, u64),
    /// Where what it covers ends.
    end: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Verdict {
    Holds,
    Broken,
    Unknown,
}

/// The signatures in what `pdfsig` said, an empty place to sign left out.
/// `None` when it says none, or anything we do not expect: names that people
/// chose are in there too, and one may look like a line of the tool's own.
fn listed(said: &str) -> Option<Vec<Signature>> {
    let mut signatures = Vec::new();
    let mut parts = said.split("\nSignature #");
    parts.next()?;
    for (n, part) in parts.enumerate() {
        let part = part.strip_prefix(&format!("{}:\n", n + 1))?;
        let only = |what: &str| {
            let mut found = part.lines().filter_map(|line| line.strip_prefix(what));
            found.next().filter(|_| found.next().is_none())
        };
        if part.lines().last() == Some("  The signature form field is not signed.") {
            continue;
        }
        let verdict = match only("  - Signature Validation: ")? {
            "Signature is Valid." => Verdict::Holds,
            "Digest Mismatch." | "Signature is Invalid." => Verdict::Broken,
            _ => Verdict::Unknown,
        };
        let covered = only("  - Signed Ranges: [0 - ")?;
        let (from, rest) = covered.split_once("], [")?;
        let (to, end) = rest.strip_suffix(']')?.split_once(" - ")?;
        signatures.push(Signature {
            verdict,
            left_out: (from.parse().ok()?, to.parse().ok()?),
            end: end.parse().ok()?,
        });
    }
    (!signatures.is_empty()).then_some(signatures)
}

/// What marks a signature, as a PDF name.
const NAME: &[u8] = b"/ByteRange";

/// Looks for a name, that of a signature, in a PDF read piece by piece, however it is cut.
#[derive(Debug)]
pub struct Finder {
    name: &'static [u8],
    found: bool,
    /// How much of the name the bytes just read have matched.
    matched: usize,
    escape: Escape,
}

/// A name may write any of its characters as `#` and two hex digits
/// (ISO 32000-1, 7.3.5): `/Byte#52ange` is the same name.
#[derive(Clone, Copy, Debug, Default)]
enum Escape {
    #[default]
    None,
    /// After the `#`.
    Started,
    /// After the first digit.
    Half(u8),
}

impl Default for Finder {
    /// Looks for a digital signature.
    fn default() -> Self {
        Self::of(NAME)
    }
}

impl Finder {
    const fn of(name: &'static [u8]) -> Self {
        Self {
            name,
            found: false,
            matched: 0,
            escape: Escape::None,
        }
    }

    /// Looks for encryption instead: a PDF that may open only with a
    /// password (W3.3, D-048). Its trailer names it, which no PDF may
    /// compress or encrypt (ISO 32000-1, 7.5.8.2 and 7.6.1), and so it is
    /// found like a signature.
    #[must_use]
    pub const fn encryption() -> Self {
        Self::of(b"/Encrypt")
    }

    /// Read the next piece of the file.
    pub fn read(&mut self, piece: &[u8]) {
        for &byte in piece {
            if self.found {
                return;
            }
            self.next(byte);
        }
    }

    /// Whether the PDF read so far holds what is looked for.
    #[must_use]
    pub const fn found(&self) -> bool {
        self.found
    }

    fn next(&mut self, byte: u8) {
        // A slash always starts a new name.
        if byte == b'/' {
            self.matched = 1;
            self.escape = Escape::None;
            return;
        }
        if self.matched == 0 {
            return;
        }
        let digit = char::from(byte)
            .to_digit(16)
            .and_then(|digit| u8::try_from(digit).ok());
        let character = match (self.escape, digit) {
            (Escape::None, _) if byte == b'#' => {
                self.escape = Escape::Started;
                return;
            }
            (Escape::Started, Some(digit)) => {
                self.escape = Escape::Half(digit);
                return;
            }
            (Escape::Half(first), Some(second)) => first * 16 + second,
            (Escape::None, _) => byte,
            // Not two hex digits, so not this name.
            (Escape::Started | Escape::Half(_), None) => 0,
        };
        self.escape = Escape::None;
        if self.name.get(self.matched) == Some(&character) {
            self.matched += 1;
            self.found = self.matched == self.name.len();
        } else {
            self.matched = 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn signature(n: usize, verdict: &str, ranges: &str) -> String {
        format!(
            "\nSignature #{n}:\n  - Signature Field Name: Lessor\n  - Signed Ranges: {ranges}\n  - Total document signed\n  - Signature Validation: {verdict}"
        )
    }

    #[test]
    fn what_the_tool_says_is_read_or_not_at_all() {
        const RANGES: &str = "[0 - 10], [20 - 30]";
        let of = |verdict| {
            Some(vec![Signature {
                verdict,
                left_out: (10, 20),
                end: 30,
            }])
        };
        for (verdict, read) in [
            ("Signature is Valid.", Verdict::Holds),
            ("Digest Mismatch.", Verdict::Broken),
            ("Signature is Invalid.", Verdict::Broken),
            ("Unknown Validation Failure.", Verdict::Unknown),
            ("Signature is Valid. ", Verdict::Unknown),
        ] {
            let said = format!("Info{}\n", signature(1, verdict, RANGES));
            assert_eq!(listed(&said), of(read), "{verdict}");
        }
        let one = signature(1, "Signature is Valid.", RANGES);
        let empty = "\nSignature #2:\n  - Signature Field Name: Lessee\n  The signature form field is not signed.";
        assert_eq!(listed(&format!("Info{one}{empty}")), of(Verdict::Holds));
        for odd in [
            String::new(),
            "Info".to_owned(),
            format!("Info{}", empty.replace('2', "1")),
            // A second verdict, a second place and a second first one: a name
            // that pretends.
            format!("Info{one}\n  - Signature Validation: Digest Mismatch."),
            format!("Info{one}\n  - Signed Ranges: [0 - 1], [2 - 3]"),
            format!("Info{one}{one}"),
            format!("Info{}", one.replace("[0 -", "[1 -")),
            format!("Info{}", one.replace("20", "x")),
            format!("Info{}", one.replace("], [20 - 30]", "]")),
        ] {
            assert_eq!(listed(&odd), None, "{odd}");
        }
    }

    /// Only one string of hex digits is a signature's place, up to the
    /// largest we read.
    #[laravel::test]
    async fn a_place_with_anything_else_in_it_is_no_signature() {
        let largest = usize::try_from(LARGEST).expect("a size");
        let full = |digits: usize| format!("<{}>", "0".repeat(digits)).into_bytes();
        for (what, there, expected) in [
            ("digits", b"<30Ae 09\n>".to_vec(), true),
            ("the largest", full(largest - 2), true),
            ("one more", full(largest - 1), false),
            ("a second string", b"<30><00>".to_vec(), false),
            ("no end", b"<3000".to_vec(), false),
            ("no start", b"3000>".to_vec(), false),
            ("nothing", Vec::new(), false),
        ] {
            let folder = tempfile::tempdir().expect("a folder");
            let path = folder.path().join("file");
            std::fs::write(&path, [b"before".as_slice(), &there, b"after"].concat())
                .expect("written");
            let mut file = tokio::fs::File::open(&path).await.expect("the file");
            let end = 6 + u64::try_from(there.len()).expect("a size");
            let is = is_a_signature(&mut file, 6, end).await.expect("read");
            assert_eq!(is, expected, "{what}");
        }
    }
}
