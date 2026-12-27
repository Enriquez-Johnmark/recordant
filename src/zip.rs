//! A ZIP file, written from its start to its end without going back (W9.6,
//! D-212): a company's export goes into storage as it is made, and never on
//! a disk of ours. It may be of any size and hold any number of files
//! ("ZIP64"), each smaller than 4 GB: we keep none over 1 GB (D-045).
//!
//! The words are those of the format's own description, APPNOTE 6.3.10.
//! Names are UTF-8, times are Manila's, and only the owner may read what is
//! unpacked.

use std::io::Write;

use flate2::write::DeflateEncoder;
use flate2::{Compression, Crc};
use laravel::time::Timestamp;

/// Names are UTF-8, and the size of a file follows it.
const FLAGS: u16 = (1 << 11) | (1 << 3);
const DEFLATED: u16 = 8;
/// What a program must know to read it: 2.0, or 4.5 for ZIP64.
const PLAIN: u16 = 20;
const LARGE: u16 = 45;
/// Made on Unix, so that what may be done with a file is said as there.
const MADE_BY: u16 = (3 << 8) | LARGE;
/// A plain file that its owner reads and writes.
const OWNER_ONLY: u32 = 0o100_600 << 16;
/// Stands for "see the ZIP64 part".
const SEE_LARGE: u32 = u32::MAX;

struct Entry {
    name: String,
    at: u64,
    crc: u32,
    packed: u32,
    size: u32,
}

struct Open {
    name: String,
    at: u64,
    crc: Crc,
    size: u64,
    packed: u64,
    packer: DeflateEncoder<Vec<u8>>,
}

/// The file so far. Take what is written with [`Zip::take`], in order.
pub struct Zip {
    out: Vec<u8>,
    /// Where the next byte comes in the whole file.
    at: u64,
    /// The day and the time of every entry, as the format counts them.
    day: u16,
    time: u16,
    entries: Vec<Entry>,
    open: Option<Open>,
}

impl Zip {
    /// # Errors
    ///
    /// Returns an error for a moment Manila has no time for.
    pub fn new(made_at: Timestamp) -> laravel::Result<Self> {
        let at = made_at
            .in_tz("Asia/Manila")
            .map_err(|e| laravel::Error::msg(e.to_string()))?;
        let part = |value: i8| u16::try_from(value).unwrap_or(0);
        let years = u16::try_from(at.year() - 1980).unwrap_or(0).min(127);
        Ok(Self {
            out: Vec::new(),
            at: 0,
            day: (years << 9) | (part(at.month()) << 5) | part(at.day()),
            time: (part(at.hour()) << 11) | (part(at.minute()) << 5) | (part(at.second()) / 2),
            entries: Vec::new(),
            open: None,
        })
    }

    /// Begin a file called `name`. `pack` makes it smaller; most of what
    /// people keep, such as PDFs and photos, is packed already.
    ///
    /// # Errors
    ///
    /// Returns an error while another file is open, or for a name that is
    /// too long.
    pub fn start(&mut self, name: &str, pack: bool) -> laravel::Result<()> {
        if self.open.is_some() {
            return Err(laravel::Error::msg("a file of the ZIP is still open"));
        }
        let long = u16::try_from(name.len())
            .map_err(|_| laravel::Error::msg("a name in the ZIP is too long"))?;
        let at = self.at;
        let mut head = Vec::with_capacity(30 + name.len());
        long4(&mut head, 0x0403_4b50);
        for field in [PLAIN, FLAGS, DEFLATED, self.time, self.day] {
            long2(&mut head, field);
        }
        // What is in it is not known yet: that comes after it.
        head.extend_from_slice(&[0; 12]);
        long2(&mut head, long);
        long2(&mut head, 0);
        head.extend_from_slice(name.as_bytes());
        self.put(&head);
        let how = if pack {
            Compression::fast()
        } else {
            Compression::none()
        };
        self.open = Some(Open {
            name: name.to_owned(),
            at,
            crc: Crc::new(),
            size: 0,
            packed: 0,
            packer: DeflateEncoder::new(Vec::new(), how),
        });
        Ok(())
    }

    /// Add to the open file.
    ///
    /// # Errors
    ///
    /// Returns an error when none is open.
    pub fn write(&mut self, bytes: &[u8]) -> laravel::Result<()> {
        let open = self.open.as_mut().ok_or_else(none_open)?;
        open.crc.update(bytes);
        open.size += bytes.len() as u64;
        open.packer.write_all(bytes)?;
        let packed = std::mem::take(open.packer.get_mut());
        open.packed += packed.len() as u64;
        self.put(&packed);
        Ok(())
    }

    /// End the open file.
    ///
    /// # Errors
    ///
    /// Returns an error when none is open, or it is 4 GB or more.
    pub fn end(&mut self) -> laravel::Result<()> {
        let open = self.open.take().ok_or_else(none_open)?;
        let rest = open.packer.finish()?;
        self.put(&rest);
        let small = |size: u64| {
            u32::try_from(size)
                .ok()
                .filter(|size| *size != SEE_LARGE)
                .ok_or_else(|| laravel::Error::msg("a file is too large for the ZIP"))
        };
        let entry = Entry {
            crc: open.crc.sum(),
            packed: small(open.packed + rest.len() as u64)?,
            size: small(open.size)?,
            name: open.name,
            at: open.at,
        };
        let mut after = Vec::with_capacity(16);
        for field in [0x0807_4b50, entry.crc, entry.packed, entry.size] {
            long4(&mut after, field);
        }
        self.put(&after);
        self.entries.push(entry);
        Ok(())
    }

    /// Write the list of what is in it, which comes last.
    ///
    /// # Errors
    ///
    /// Returns an error while a file is open.
    pub fn finish(&mut self) -> laravel::Result<()> {
        if self.open.is_some() {
            return Err(laravel::Error::msg("a file of the ZIP is still open"));
        }
        let list_at = self.at;
        let entries = std::mem::take(&mut self.entries);
        for entry in &entries {
            let line = self.line(entry);
            self.put(&line);
        }
        let (many, long) = (entries.len() as u64, self.at - list_at);
        let mut end = Vec::new();
        if many >= u64::from(u16::MAX) || self.at >= u64::from(SEE_LARGE) {
            let at = self.at;
            long4(&mut end, 0x0606_4b50);
            // How long the rest of this part is.
            long8(&mut end, 44);
            long2(&mut end, MADE_BY);
            long2(&mut end, LARGE);
            end.extend_from_slice(&[0; 8]);
            for field in [many, many, long, list_at] {
                long8(&mut end, field);
            }
            long4(&mut end, 0x0706_4b50);
            long4(&mut end, 0);
            long8(&mut end, at);
            long4(&mut end, 1);
        }
        long4(&mut end, 0x0605_4b50);
        end.extend_from_slice(&[0; 4]);
        let few = u16::try_from(many).unwrap_or(u16::MAX);
        long2(&mut end, few);
        long2(&mut end, few);
        long4(&mut end, u32::try_from(long).unwrap_or(SEE_LARGE));
        long4(&mut end, u32::try_from(list_at).unwrap_or(SEE_LARGE));
        long2(&mut end, 0);
        self.put(&end);
        Ok(())
    }

    /// An entry in that list.
    fn line(&self, entry: &Entry) -> Vec<u8> {
        let near = u32::try_from(entry.at).ok().filter(|at| *at != SEE_LARGE);
        let mut line = Vec::with_capacity(58 + entry.name.len());
        long4(&mut line, 0x0201_4b50);
        let needs = if near.is_some() { PLAIN } else { LARGE };
        for field in [MADE_BY, needs, FLAGS, DEFLATED, self.time, self.day] {
            long2(&mut line, field);
        }
        for field in [entry.crc, entry.packed, entry.size] {
            long4(&mut line, field);
        }
        // `start` has looked at how long it is.
        long2(&mut line, u16::try_from(entry.name.len()).unwrap_or(0));
        long2(&mut line, if near.is_some() { 0 } else { 12 });
        line.extend_from_slice(&[0; 6]);
        long4(&mut line, OWNER_ONLY);
        long4(&mut line, near.unwrap_or(SEE_LARGE));
        line.extend_from_slice(entry.name.as_bytes());
        if near.is_none() {
            long2(&mut line, 1);
            long2(&mut line, 8);
            long8(&mut line, entry.at);
        }
        line
    }

    /// How much is written and not taken yet.
    #[must_use]
    pub const fn waiting(&self) -> usize {
        self.out.len()
    }

    /// What was written since the last time.
    #[must_use]
    pub fn take(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.out)
    }

    /// Go on as if this much had been written, for the tests, which can't
    /// write 4 GB each time.
    #[doc(hidden)]
    pub const fn skip(&mut self, bytes: u64) {
        self.at += bytes;
    }

    fn put(&mut self, bytes: &[u8]) {
        self.out.extend_from_slice(bytes);
        self.at += bytes.len() as u64;
    }
}

fn none_open() -> laravel::Error {
    laravel::Error::msg("no file of the ZIP is open")
}

fn long2(out: &mut Vec<u8>, value: u16) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn long4(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn long8(out: &mut Vec<u8>, value: u64) {
    out.extend_from_slice(&value.to_le_bytes());
}
