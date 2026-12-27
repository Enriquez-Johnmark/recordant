//! Digital signatures in PDFs (W2.11, D-159): whether a file holds one. A
//! signed PDF is never rewritten, because any change breaks its signature
//! (D-031); its text goes in a sidecar, never in an OCR layer (D-049).
//!
//! The worker asks while it reads the file at its arrival, and the answer is
//! kept with the Original file. It says that a signature is there, never
//! that it is valid: checking one is W14.9's.
//!
//! Every signature names the bytes it covers in a `/ByteRange` (ISO 32000-1,
//! 12.8.1), counted from the start of the file, so its dictionary cannot sit
//! inside a compressed stream, and names are not encrypted in an encrypted
//! PDF. Looking for that name in the file's bytes therefore finds every
//! signature without parsing the file, however broken it is. An empty
//! signature field has no `/ByteRange` and is not a signature. The name
//! somewhere else, such as in an attached file, counts as one: in doubt a
//! PDF is signed, and nothing rewrites it.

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
