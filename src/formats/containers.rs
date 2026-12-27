//! Files that hold others: the zip that a Word file of today is, and the
//! older kind (OLE) of Word 97, Outlook and password-protected files. Only
//! their lists of contents are read, piece by piece, however many there are.

use std::io::{self, BufReader, Read, Seek, SeekFrom};

use flate2::read::DeflateDecoder;

use super::{DAMAGED, PROGRAM};

/// What such a file turned out to be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Office {
    /// One we open, and what it is called when it holds macros.
    Open {
        media_type: &'static str,
        macros: Option<&'static str>,
    },
    Password,
    Kept(&'static str),
}

const DOCX: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.document";
const XLSX: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";
const PPTX: &str = "application/vnd.openxmlformats-officedocument.presentationml.presentation";
const VSDX: &str = "application/vnd.ms-visio.drawing";
const DOCM: &str = "application/vnd.ms-word.document.macroenabled.12";
const XLSM: &str = "application/vnd.ms-excel.sheet.macroenabled.12";
const PPTM: &str = "application/vnd.ms-powerpoint.presentation.macroenabled.12";
const VSDM: &str = "application/vnd.ms-visio.drawing.macroenabled.12";

/// The most we read of the list that says what an Office file holds: 1 MB.
const MOST_OF_A_LIST: u64 = 1_048_576;
/// The most entries of a zip we look through. An Office file has some
/// hundreds.
const MOST_ENTRIES: u64 = 200_000;
/// Files of the older kind larger than this are refused: their list has to
/// be held in memory. 256 MB.
const MOST_OF_AN_OLE: u64 = 268_435_456;
/// The longest end a zip can have: its last record, of 22 bytes, the longest
/// comment after it, and the 20 bytes before it of a very large zip.
const LONGEST_END: u64 = 65_577;

fn number(bytes: &[u8]) -> u64 {
    bytes
        .iter()
        .rev()
        .fold(0, |sum, byte| sum * 256 + u64::from(*byte))
}

/// A file on disk or in memory.
trait Source: Read + Seek {}
impl<T: Read + Seek> Source for T {}

/// Where the zip's list of contents starts, and how many entries it has.
fn directory(file: &mut dyn Source, size: u64) -> io::Result<Option<(u64, u64)>> {
    // The record at the end of the file, after which only a comment comes.
    let tail = size.min(LONGEST_END);
    file.seek(SeekFrom::Start(size - tail))?;
    let mut end = Vec::new();
    (&mut *file).take(tail).read_to_end(&mut end)?;
    let Some(at) = end.windows(4).rposition(|four| four == b"PK\x05\x06") else {
        return Ok(None);
    };
    let Some(record) = end.get(at..at + 22) else {
        return Ok(None);
    };
    let (entries, start) = (number(&record[10..12]), number(&record[16..20]));
    if entries != 0xFFFF && start != 0xFFFF_FFFF {
        return Ok(Some((start, entries)));
    }
    // A zip of more than 4 GB or 65,535 entries says so in a record of its
    // own, which the one just before this names.
    let locator = at.checked_sub(20).map(|before| &end[before..at]);
    let Some(locator) = locator.filter(|locator| locator.starts_with(b"PK\x06\x07")) else {
        return Ok(Some((start, entries)));
    };
    file.seek(SeekFrom::Start(number(&locator[8..16])))?;
    let mut record = Vec::new();
    (&mut *file).take(56).read_to_end(&mut record)?;
    if record.len() < 56 || !record.starts_with(b"PK\x06\x06") {
        return Ok(None);
    }
    Ok(Some((number(&record[48..56]), number(&record[32..40]))))
}

/// What the entries of a zip say it is.
#[derive(Default)]
struct Seen {
    /// Where the list of an Office file's parts starts, and how it is packed.
    types: Option<(u64, u64, u64)>,
    macros: bool,
    program: bool,
    /// An OpenDocument file, an e-book and the like name themselves first.
    names_itself: bool,
}

impl Seen {
    fn entry(&mut self, name: &[u8], header: &[u8]) {
        let name = String::from_utf8_lossy(name).to_ascii_lowercase();
        match name.as_str() {
            "[content_types].xml" => {
                self.types = Some((
                    number(&header[42..46]),
                    number(&header[20..24]),
                    number(&header[10..12]),
                ));
            }
            "meta-inf/manifest.mf" | "androidmanifest.xml" => self.program = true,
            "mimetype" => self.names_itself = true,
            _ => self.macros |= name.ends_with("vbaproject.bin"),
        }
    }
}

/// The start of an entry's content, unpacked.
fn content(
    file: &mut dyn Source,
    (at, packed, method): (u64, u64, u64),
) -> io::Result<Option<String>> {
    file.seek(SeekFrom::Start(at))?;
    let mut header = Vec::new();
    (&mut *file).take(30).read_to_end(&mut header)?;
    if header.len() < 30 || !header.starts_with(b"PK\x03\x04") {
        return Ok(None);
    }
    let skip = number(&header[26..28]) + number(&header[28..30]);
    file.seek(SeekFrom::Current(i64::try_from(skip).unwrap_or(0)))?;
    let mut text = Vec::new();
    let packed = (&mut *file).take(packed);
    let read = match method {
        0 => packed.take(MOST_OF_A_LIST).read_to_end(&mut text),
        8 => DeflateDecoder::new(packed)
            .take(MOST_OF_A_LIST)
            .read_to_end(&mut text),
        _ => return Ok(None),
    };
    Ok(read
        .is_ok()
        .then(|| String::from_utf8_lossy(&text).to_ascii_lowercase()))
}

/// Go through a zip's list of contents: each name, with what the list says
/// of it. False when it is no list.
fn each_entry(
    file: &mut dyn Source,
    size: u64,
    entry: &mut dyn FnMut(&[u8], &[u8]),
) -> io::Result<bool> {
    let Some((start, entries)) = directory(file, size)?.filter(|(start, _)| *start < size) else {
        return Ok(false);
    };
    file.seek(SeekFrom::Start(start))?;
    let mut list = BufReader::new(&mut *file);
    for _ in 0..entries.min(MOST_ENTRIES) {
        let mut header = Vec::new();
        list.by_ref().take(46).read_to_end(&mut header)?;
        if header.len() < 46 || !header.starts_with(b"PK\x01\x02") {
            return Ok(false);
        }
        let mut name = Vec::new();
        list.by_ref()
            .take(number(&header[28..30]))
            .read_to_end(&mut name)?;
        let rest = number(&header[30..32]) + number(&header[32..34]);
        list.seek_relative(i64::try_from(rest).unwrap_or(0))?;
        entry(&name, &header);
    }
    Ok(true)
}

/// One file in a zip.
pub struct Entry {
    pub name: String,
    /// Where it starts, how long it is there, and how it is packed.
    pub at: u64,
    pub packed: u64,
    pub packed_by: u64,
}

/// What is in a zip, in order; none when it is damaged.
pub fn list(file: &mut (impl Read + Seek), size: u64) -> io::Result<Option<Vec<Entry>>> {
    let mut entries = Vec::new();
    let whole = each_entry(file, size, &mut |name, header| {
        entries.push(Entry {
            name: String::from_utf8_lossy(name).into_owned(),
            at: number(&header[42..46]),
            packed: number(&header[20..24]),
            packed_by: number(&header[10..12]),
        });
    })?;
    Ok(whole.then_some(entries))
}

/// What a zip is: an Office file of today, or an archive.
pub fn zip(file: &mut (impl Read + Seek), size: u64) -> io::Result<Result<Office, &'static str>> {
    let mut seen = Seen::default();
    if !each_entry(file, size, &mut |name, header| seen.entry(name, header))? {
        return Ok(Err(DAMAGED));
    }
    if seen.program {
        return Ok(Err(PROGRAM));
    }
    let Some(types) = seen.types else {
        return Ok(if seen.names_itself {
            Err(
                "Files of this kind aren't accepted. Save it as a PDF or an Office file and send that.",
            )
        } else {
            Ok(Office::Kept("application/zip"))
        });
    };
    let Some(types) = content(file, types)? else {
        return Ok(Err(DAMAGED));
    };
    Ok(open_xml(&types, seen.macros).ok_or("Files of this kind aren't accepted."))
}

/// What the list of its parts says an Office file of today is. The part with
/// the macros can have any name, so the list is asked too.
fn open_xml(types: &str, macros: bool) -> Option<Office> {
    let macros = macros
        || ["macroenabled", "vbaproject", "macrosheet"]
            .iter()
            .any(|mark| types.contains(mark));
    let main = [
        ("wordprocessingml.", "ms-word.", DOCX, DOCM),
        ("spreadsheetml.", "ms-excel.", XLSX, XLSM),
        ("presentationml.", "ms-powerpoint.", PPTX, PPTM),
        ("ms-visio.", "ms-visio.", VSDX, VSDM),
    ];
    main.into_iter()
        .find(|(plain, with_macros, ..)| {
            // The part with the content itself: `...document.main+xml`.
            types.split("contenttype=").any(|part| {
                let kind = part
                    .get(1..)
                    .and_then(|kind| kind.split(['"', '\'']).next())
                    .unwrap_or_default();
                kind.contains(".main") && (kind.contains(plain) || kind.contains(with_macros))
            })
        })
        .map(|(_, _, media_type, with_macros)| Office::Open {
            media_type,
            macros: macros.then_some(with_macros),
        })
}

/// What a file of the older kind is: Word, Excel and PowerPoint 97, Visio,
/// Outlook, or a file of today locked with a password.
pub fn ole(file: &mut (impl Read + Seek), size: u64) -> io::Result<Result<Office, &'static str>> {
    if size > MOST_OF_AN_OLE {
        return Ok(Err(
            "This file is too large for its old format. Save it in a newer one, or as a PDF.",
        ));
    }
    file.seek(SeekFrom::Start(0))?;
    let Ok(ole) = cfb::CompoundFile::open(file) else {
        return Ok(Err(DAMAGED));
    };
    let names: Vec<String> = ole
        .read_root_storage()
        .map(|entry| entry.name().to_lowercase())
        .collect();
    let has = |wanted: &str| names.iter().any(|name| name == wanted);
    if has("encryptedpackage") {
        return Ok(Ok(Office::Password));
    }
    let open = |media_type: &'static str| {
        // The macros of a PowerPoint 97 file are inside its one stream and
        // cannot be told apart here; no tool of ours ever runs one.
        let macros = has("macros") || has("_vba_project_cur");
        Ok(Office::Open {
            media_type,
            macros: macros.then_some(media_type),
        })
    };
    Ok(if has("worddocument") {
        open("application/msword")
    } else if has("workbook") || has("book") {
        open("application/vnd.ms-excel")
    } else if has("powerpoint document") {
        open("application/vnd.ms-powerpoint")
    } else if has("visiodocument") {
        open("application/vnd.visio")
    } else if has("__properties_version1.0") {
        Ok(Office::Kept("application/vnd.ms-outlook"))
    } else {
        Err("Files of this kind aren't accepted.")
    })
}
