//! A PDF/A file made of page pictures with their words, unseen, on top of
//! them (W9.5, D-213): any program finds, marks and copies the words, and the
//! file holds all it needs to look the same in many years.
//!
//! It is written from start to end, page by page, so a long scan never is in
//! memory whole. It follows ISO 19005-2, level U: every letter says which one
//! it is. The words need no font of anybody's: they are never drawn, so each
//! letter is an empty drawing in a font of the file's own (a "Type 3" font).
//! `tests/pdfa.rs` has veraPDF check what comes out.

use std::collections::HashMap;
use std::fmt::Write;

use flate2::Compression;
use flate2::write::ZlibEncoder;
use laravel::time::Timestamp;

/// Some words of a page and where they stand, measured in ten-thousandths of
/// the page's width from its upper left corner.
#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    pub text: String,
    /// Where they begin, at the foot of the letters.
    pub x: f64,
    pub y: f64,
    /// Which way they run, in degrees: 0 to the right, 90 down.
    pub angle: f64,
    pub length: f64,
    pub height: f64,
}

/// What [`Piece`] measures in.
pub const WIDE: f64 = 10_000.0;

/// How wide and high a page may be, in points: a PDF knows no larger one.
const SMALLEST: f64 = 3.0;
const LARGEST: f64 = 14_400.0;
/// The paper of a page that says nothing of its size, in points.
const A4: (f64, f64) = (595.28, 841.89);

// The objects every file has, by their numbers.
const CATALOG: usize = 1;
const PAGES: usize = 2;
const ABOUT: usize = 3;
const FONTS: usize = 4;
const COLOURS: usize = 5;
const GREYS: usize = 6;
const NOTHING: usize = 7;

/// The file so far. Take what is written with [`PdfA::take`], in order.
pub struct PdfA {
    out: Vec<u8>,
    at: u64,
    /// Where each object begins; the first is number 1.
    objects: Vec<u64>,
    pages: Vec<usize>,
    /// The letters used, 256 to a font, in the order they came.
    letters: Vec<char>,
    codes: HashMap<char, usize>,
}

impl PdfA {
    /// Begin a file about `title`, made at `at`.
    #[must_use]
    pub fn new(title: &str, at: Timestamp) -> Self {
        let mut file = Self {
            out: Vec::new(),
            at: 0,
            objects: vec![0; NOTHING],
            pages: Vec::new(),
            letters: Vec::new(),
            codes: HashMap::new(),
        };
        // The second line says that it is no text.
        file.put(b"%PDF-1.7\n%\xE2\xE3\xCF\xD3\n");
        file.object(
            CATALOG,
            &format!("<< /Type /Catalog /Pages {PAGES} 0 R /Metadata {ABOUT} 0 R >>"),
        );
        let about = about(title, at);
        file.stream(ABOUT, "/Type /Metadata /Subtype /XML", about.as_bytes());
        // Colours that mean the same on every screen (those of sRGB), without
        // a profile to go with them.
        file.object(
            COLOURS,
            "[/CalRGB << /WhitePoint [0.9505 1 1.089] /Gamma [2.2 2.2 2.2] \
             /Matrix [0.4124 0.2126 0.0193 0.3576 0.7152 0.1192 0.1805 0.0722 0.9505] >>]",
        );
        file.object(
            GREYS,
            "[/CalGray << /WhitePoint [0.9505 1 1.089] /Gamma 2.2 >>]",
        );
        file.stream(NOTHING, "", b"500 0 d0");
        file
    }

    /// Add a page: its picture, a JPEG, and its words. It is `wide` points
    /// wide, or as large as fits on A4.
    ///
    /// # Errors
    ///
    /// Returns an error for a picture that is no JPEG we can put in.
    pub fn page(&mut self, jpeg: &[u8], wide: Option<f64>, words: &[Piece]) -> laravel::Result<()> {
        let picture =
            Picture::of(jpeg).ok_or_else(|| laravel::Error::msg("a page's picture is no JPEG"))?;
        let tall = f64::from(picture.high) / f64::from(picture.wide);
        let (short, long) = A4;
        let (across, down) = if tall > 1.0 {
            (short, long)
        } else {
            (long, short)
        };
        let wide = wide.unwrap_or_else(|| across.min(down / tall));
        let wide = wide
            .min(LARGEST / tall.max(1.0))
            .max(SMALLEST / tall.min(1.0));
        let high = wide * tall;
        let shown = self.number();
        let colours = if picture.grey { GREYS } else { COLOURS };
        self.stream(
            shown,
            &format!(
                "/Type /XObject /Subtype /Image /Width {} /Height {} /BitsPerComponent 8 \
                 /ColorSpace {colours} 0 R /Filter /DCTDecode",
                picture.wide, picture.high
            ),
            jpeg,
        );
        let content = self.number();
        let drawn = format!(
            "q {wide:.3} 0 0 {high:.3} 0 0 cm /P Do Q\n{}",
            self.words(words, wide, high)
        );
        self.stream(
            content,
            "/Filter /FlateDecode",
            &squeezed(drawn.as_bytes())?,
        );
        let page = self.number();
        self.object(
            page,
            &format!(
                "<< /Type /Page /Parent {PAGES} 0 R /MediaBox [0 0 {wide:.3} {high:.3}] \
                 /Contents {content} 0 R /Resources << /XObject << /P {shown} 0 R >> /Font {FONTS} 0 R >> >>"
            ),
        );
        self.pages.push(page);
        Ok(())
    }

    /// The words of a page `wide` and `high` points large.
    fn words(&mut self, words: &[Piece], wide: f64, high: f64) -> String {
        let point = wide / WIDE;
        let mut said = "BT 3 Tr\n".to_owned();
        for piece in words {
            let letters: Vec<usize> = piece.text.chars().filter_map(|c| self.code(c)).collect();
            let known = [piece.x, piece.y, piece.angle, piece.length, piece.height];
            if letters.is_empty() || known.iter().any(|value| !value.is_finite()) {
                continue;
            }
            let size = (piece.height * point).clamp(1.0, LARGEST);
            // Each letter is half as wide as it is high; they are stretched
            // to end where the words do.
            #[expect(clippy::cast_precision_loss, reason = "no page has so many letters")]
            let own = letters.len() as f64 * size / 2.0;
            let stretched = (piece.length * point / own * 100.0).clamp(1.0, 10_000.0);
            let (sin, cos) = (-piece.angle).to_radians().sin_cos();
            let (x, y) = (piece.x * point, high - piece.y * point);
            let _ = writeln!(
                said,
                "{stretched:.2} Tz {cos:.5} {sin:.5} {:.5} {cos:.5} {:.2} {:.2} Tm",
                -sin,
                x.clamp(-LARGEST, LARGEST),
                y.clamp(-LARGEST, LARGEST)
            );
            for of_one_font in letters.chunk_by(|a, b| a / 256 == b / 256) {
                let _ = write!(said, "/F{} {size:.2} Tf <", of_one_font[0] / 256);
                for letter in of_one_font {
                    let _ = write!(said, "{:02X}", letter % 256);
                }
                said.push_str("> Tj\n");
            }
        }
        said.push_str("ET");
        said
    }

    /// The place of a letter in our fonts; none for what is no letter.
    fn code(&mut self, letter: char) -> Option<usize> {
        if letter.is_control() || matches!(letter, '\u{feff}' | '\u{fffe}' | '\u{ffff}') {
            return None;
        }
        Some(*self.codes.entry(letter).or_insert_with(|| {
            self.letters.push(letter);
            self.letters.len() - 1
        }))
    }

    /// Write what comes last: the fonts, the list of pages and where every
    /// object is.
    ///
    /// # Errors
    ///
    /// Returns an error for a file without a page.
    pub fn finish(&mut self) -> laravel::Result<()> {
        if self.pages.is_empty() {
            return Err(laravel::Error::msg("a PDF needs a page"));
        }
        let mut fonts = String::new();
        let letters = std::mem::take(&mut self.letters);
        for (number, letters) in letters.chunks(256).enumerate() {
            let names = self.number();
            self.stream(
                names,
                "/Filter /FlateDecode",
                &squeezed(cmap(letters).as_bytes())?,
            );
            let font = self.number();
            let last = letters.len() - 1;
            let widths = "500 ".repeat(letters.len());
            let each = |write: &str| {
                (0..letters.len()).fold(String::new(), |mut all, code| {
                    let _ = write!(all, "/l{code} {write}");
                    all
                })
            };
            self.object(
                font,
                &format!(
                    "<< /Type /Font /Subtype /Type3 /FontBBox [0 -200 500 800] /FontMatrix [0.001 0 0 0.001 0 0] \
                     /FirstChar 0 /LastChar {last} /Widths [{widths}] /Resources << >> \
                     /Encoding << /Type /Encoding /Differences [0 {}] >> /CharProcs << {} >> /ToUnicode {names} 0 R >>",
                    each(""),
                    each(&format!("{NOTHING} 0 R ")),
                ),
            );
            let _ = write!(fonts, "/F{number} {font} 0 R ");
        }
        self.object(FONTS, &format!("<< {fonts}>>"));
        let pages = self.pages.iter().fold(String::new(), |mut all, page| {
            let _ = write!(all, "{page} 0 R ");
            all
        });
        let count = self.pages.len();
        self.object(
            PAGES,
            &format!("<< /Type /Pages /Count {count} /Kids [{pages}] >>"),
        );

        let list_at = self.at;
        let size = self.objects.len() + 1;
        let mut end = format!("xref\n0 {size}\n0000000000 65535 f \n");
        for at in &self.objects {
            let _ = writeln!(end, "{at:010} 00000 n ");
        }
        // What tells it from another file: its length and its parts' places.
        let id = {
            use sha2::{Digest, Sha256};
            hex::encode(&Sha256::digest(end.as_bytes())[..16])
        };
        let _ = write!(
            end,
            "trailer\n<< /Size {size} /Root {CATALOG} 0 R /ID [<{id}> <{id}>] >>\nstartxref\n{list_at}\n%%EOF\n"
        );
        self.put(end.as_bytes());
        Ok(())
    }

    /// What was written since the last time.
    #[must_use]
    pub fn take(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.out)
    }

    fn number(&mut self) -> usize {
        self.objects.push(0);
        self.objects.len()
    }

    fn object(&mut self, number: usize, content: &str) {
        self.objects[number - 1] = self.at;
        self.put(format!("{number} 0 obj\n{content}\nendobj\n").as_bytes());
    }

    fn stream(&mut self, number: usize, about: &str, content: &[u8]) {
        self.objects[number - 1] = self.at;
        let long = content.len();
        self.put(format!("{number} 0 obj\n<< /Length {long} {about} >>\nstream\n").as_bytes());
        self.put(content);
        self.put(b"\nendstream\nendobj\n");
    }

    fn put(&mut self, bytes: &[u8]) {
        self.out.extend_from_slice(bytes);
        self.at += bytes.len() as u64;
    }
}

fn squeezed(content: &[u8]) -> laravel::Result<Vec<u8>> {
    use std::io::Write;
    let mut squeezer = ZlibEncoder::new(Vec::new(), Compression::default());
    squeezer.write_all(content)?;
    Ok(squeezer.finish()?)
}

/// Which letter each code of a font is.
fn cmap(letters: &[char]) -> String {
    let mut said = "/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n\
         /CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n\
         /CMapName /Letters def\n/CMapType 2 def\n1 begincodespacerange\n<00> <FF>\nendcodespacerange\n"
        .to_owned();
    // No more than 100 at a time.
    for (hundred, letters) in letters.chunks(100).enumerate() {
        let _ = writeln!(said, "{} beginbfchar", letters.len());
        for (code, letter) in letters.iter().enumerate() {
            let _ = write!(said, "<{:02X}> <", hundred * 100 + code);
            for unit in letter.encode_utf16(&mut [0; 2]) {
                let _ = write!(said, "{unit:04X}");
            }
            said.push_str(">\n");
        }
        said.push_str("endbfchar\n");
    }
    said.push_str("endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend");
    said
}

/// What the file says about itself.
fn about(title: &str, at: Timestamp) -> String {
    let title = title.chars().filter(|c| !c.is_control());
    let title = title.fold(String::new(), |mut all, letter| {
        match letter {
            '&' => all.push_str("&amp;"),
            '<' => all.push_str("&lt;"),
            '>' => all.push_str("&gt;"),
            '\u{fffe}' | '\u{ffff}' => {}
            letter => all.push(letter),
        }
        all
    });
    let at = at.strftime("%Y-%m-%dT%H:%M:%SZ");
    format!(
        "<?xpacket begin=\"\u{feff}\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?>\n\
         <x:xmpmeta xmlns:x=\"adobe:ns:meta/\">\n\
         <rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\n\
         <rdf:Description rdf:about=\"\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\" \
         xmlns:xmp=\"http://ns.adobe.com/xap/1.0/\" xmlns:pdf=\"http://ns.adobe.com/pdf/1.3/\" \
         xmlns:pdfaid=\"http://www.aiim.org/pdfa/ns/id/\">\n\
         <pdfaid:part>2</pdfaid:part>\n<pdfaid:conformance>U</pdfaid:conformance>\n\
         <dc:format>application/pdf</dc:format>\n\
         <dc:title><rdf:Alt><rdf:li xml:lang=\"x-default\">{title}</rdf:li></rdf:Alt></dc:title>\n\
         <xmp:CreateDate>{at}</xmp:CreateDate>\n<pdf:Producer>Recordant</pdf:Producer>\n\
         </rdf:Description>\n</rdf:RDF>\n</x:xmpmeta>\n<?xpacket end=\"r\"?>"
    )
}

/// What a JPEG says of itself, without opening it.
struct Picture {
    wide: u16,
    high: u16,
    grey: bool,
}

impl Picture {
    fn of(jpeg: &[u8]) -> Option<Self> {
        let mut rest = jpeg.strip_prefix(b"\xFF\xD8")?;
        loop {
            let (&[mark, kind], after) = rest.split_first_chunk::<2>()?;
            if mark != 0xFF {
                return None;
            }
            let (long, part) = after.split_first_chunk::<2>()?;
            let long = usize::from(u16::from_be_bytes(*long)).checked_sub(2)?;
            let part_of_it = part.get(..long)?;
            // The three ways people's programs write one.
            if matches!(kind, 0xC0..=0xC2) {
                let &[8, high1, high2, wide1, wide2, parts, ..] = part_of_it else {
                    return None;
                };
                let grey = match parts {
                    1 => true,
                    3 => false,
                    _ => return None,
                };
                let wide = u16::from_be_bytes([wide1, wide2]);
                let high = u16::from_be_bytes([high1, high2]);
                return (wide > 0 && high > 0).then_some(Self { wide, high, grey });
            }
            // The picture itself begins, and nothing said how large it is.
            if kind == 0xDA {
                return None;
            }
            rest = &part[long..];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A word is written as one, and not letter by letter.
    #[test]
    fn letters_of_one_font_go_together() {
        let mut pdf = PdfA::new("x", Timestamp::UNIX_EPOCH);
        let word = Piece {
            text: "Resibo".to_owned(),
            x: 0.0,
            y: 0.0,
            angle: 0.0,
            length: 10.0,
            height: 1.0,
        };
        let said = pdf.words(&[word], 100.0, 100.0);
        assert_eq!(said.matches(" Tf <").count(), 1, "{said}");
    }
}
