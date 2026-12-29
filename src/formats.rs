//! What a file really is, and what we do with it (W3.4, D-044, D-186,
//! D-190). The content decides, never the name or what the browser said: the
//! name can only make a file refused, because a downloaded file keeps it and
//! a computer runs what it ends with.
//!
//! Everything is read here with bounds, in memory-safe code and without
//! unpacking anything. What takes a real parser runs in a container
//! (`src/tools.rs`).

use std::io::{Read, Seek, SeekFrom};

mod containers;
mod text;

use containers::Office;
pub use containers::{DOCX, Entry as ZipEntry, PPTX, XLSX, list as zip_list};

/// What we do with a file we accept.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Treatment {
    /// Shown as pictures and, where it holds words, found by them.
    Full,
    /// Kept and given back as it came: no preview and no search.
    KeptOnly(Kept),
}

/// Why a file is only kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kept {
    /// We don't open files of this kind.
    Kind,
    /// It holds macros: small programs that run when it is opened.
    Macros,
    /// It opens with a password alone. (A PDF with one is held: W3.3, D-048.)
    Password,
}

/// A file we accept.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Format {
    pub media_type: &'static str,
    pub treatment: Treatment,
}

const fn full(media_type: &'static str) -> Format {
    Format {
        media_type,
        treatment: Treatment::Full,
    }
}

const fn kept(media_type: &'static str, why: Kept) -> Format {
    Format {
        media_type,
        treatment: Treatment::KeptOnly(why),
    }
}

const PROGRAM: &str = "Programs and scripts aren't accepted.";
const WEB_PAGE: &str = "Web pages aren't accepted. Save it as a PDF and send that.";
const DAMAGED: &str = "The file is damaged and can't be opened.";
const UNKNOWN: &str = "This file's type wasn't recognised.";

/// Endings that a computer runs, or opens as a page that can run something,
/// when the file is opened after a download.
const RUNS: &[&str] = &[
    "apk", "app", "appimage", "bat", "chm", "cmd", "com", "command", "cpl", "deb", "dll", "dmg",
    "exe", "hta", "htm", "html", "inf", "iso", "jar", "js", "jse", "lnk", "mht", "mhtml", "msc",
    "msi", "msp", "pif", "pkg", "ps1", "psm1", "py", "pyw", "reg", "rpm", "scf", "scr", "sh",
    "shtml", "svgz", "url", "vb", "vbe", "vbs", "ws", "wsc", "wsf", "wsh", "xht", "xhtml",
];

/// How much of the start says what most files are.
const HEAD: usize = 8192;

/// What the file named `name` is, or why it is refused.
///
/// `declared` is the size its sender gave.
///
/// # Errors
///
/// Returns the reason to show the uploader. A file that cannot be read is
/// the outer error.
pub fn judge(
    file: &mut (impl Read + Seek),
    name: &str,
    declared: i64,
) -> std::io::Result<Result<Format, String>> {
    let size = file.seek(SeekFrom::End(0))?;
    if i64::try_from(size) != Ok(declared) {
        return Ok(Err(format!(
            "The file is {size} bytes, but {declared} were expected."
        )));
    }
    if size == 0 {
        return Ok(Err("The file is empty.".to_owned()));
    }
    let ending = ending(name);
    if RUNS.contains(&ending.as_str()) {
        return Ok(Err(PROGRAM.to_owned()));
    }

    file.seek(SeekFrom::Start(0))?;
    let mut head = Vec::with_capacity(HEAD);
    file.by_ref().take(HEAD as u64).read_to_end(&mut head)?;
    let goes_on = size > head.len() as u64;

    // Two kinds hold others: what is in them says which one it is.
    if head.starts_with(b"PK\x03\x04") || head.starts_with(b"PK\x05\x06") {
        return Ok(containers::zip(file, size)?.map_or_else(refused, |found| Ok(office(found))));
    }
    if head.starts_with(&[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1]) {
        return Ok(containers::ole(file, size)?.map_or_else(refused, |found| Ok(office(found))));
    }
    Ok(simple(&head, goes_on, &ending).map_err(ToOwned::to_owned))
}

fn refused(reason: &'static str) -> Result<Format, String> {
    Err(reason.to_owned())
}

/// The words of a note or a list. Whatever cannot be read in it is marked.
#[must_use]
pub fn words(content: &[u8]) -> String {
    text::read(content, false).unwrap_or_else(|| String::from_utf8_lossy(content).into_owned())
}

/// `start` of a file as text; `None` when it is none. `goes_on`: the file has
/// more than this.
#[must_use]
pub fn as_text(start: &[u8], goes_on: bool) -> Option<String> {
    text::read(start, goes_on)
}

/// The part of a name after its last dot, in small letters. Windows leaves
/// out dots and spaces at the end of a name, so `a.exe. ` runs too.
fn ending(name: &str) -> String {
    name.trim_end_matches(|c: char| c == '.' || c.is_whitespace())
        .rsplit_once('.')
        .map_or_else(String::new, |(_, ending)| ending.to_lowercase())
}

/// A file its first bytes tell apart.
fn simple(head: &[u8], goes_on: bool, ending: &str) -> Result<Format, &'static str> {
    if head.starts_with(b"%PDF-") {
        return Ok(full("application/pdf"));
    }
    if head.starts_with(b"{\\rtf") {
        return Ok(full("application/rtf"));
    }
    if head.starts_with(b"AutoCAD Binary DXF") {
        return Ok(kept("image/vnd.dxf", Kept::Kind));
    }
    // `AC1032` and the like, then a zero: an AutoCAD drawing.
    if let [b'A', b'C', b'1', a, b, c, 0, ..] = head
        && [a, b, c].into_iter().all(u8::is_ascii_digit)
    {
        return Ok(kept("image/vnd.dwg", Kept::Kind));
    }
    // Before the list of other kinds, some of which are known by two
    // letters: a list that begins with "BM" is no picture.
    if let Some(text) = text::read(head, goes_on) {
        return text::judge(&text, ending);
    }
    let Some(kind) = infer::get(head) else {
        return Err(UNKNOWN);
    };
    match kind.mime_type() {
        photo @ ("image/jpeg" | "image/png" | "image/tiff" | "image/webp" | "image/heif") => {
            Ok(full(photo))
        }
        archive @ ("application/x-7z-compressed" | "application/vnd.rar") => {
            Ok(kept(archive, Kept::Kind))
        }
        _ if matches!(
            kind.matcher_type(),
            infer::MatcherType::Audio | infer::MatcherType::Video
        ) =>
        {
            Ok(kept(kind.mime_type(), Kept::Kind))
        }
        _ if kind.matcher_type() == infer::MatcherType::App => Err(PROGRAM),
        _ => Err("Files of this kind aren't accepted."),
    }
}

const fn office(found: Office) -> Format {
    match found {
        Office::Open {
            media_type,
            macros: None,
        } => full(media_type),
        Office::Open {
            macros: Some(media_type),
            ..
        } => kept(media_type, Kept::Macros),
        Office::Password => kept("application/x-ole-storage", Kept::Password),
        Office::Kept(media_type) => kept(media_type, Kept::Kind),
    }
}
