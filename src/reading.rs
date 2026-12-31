//! Reading the text of every file, page by page, for search (W4.1, D-201).
//!
//! A page's own words are used where it has some. A page with hardly any is
//! read as a picture, by PaddleOCR in a container that can reach nothing
//! (`containers/reader/`), so no file leaves our servers. The text is kept in
//! `page_texts`, beside the Version and never in its file: the Original file
//! stays as it came, a signed PDF too (D-159).
//!
//! It runs on the worker (`src/jobs/read_version.rs`), a few pages at a time,
//! each kept before the next are read, so a stop in between loses little.
//! What is kept here says what a file says: whoever shows it, or finds
//! something by it, asks first whether the person may open the Version.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use laravel::db::{self, Transaction};
use laravel::str::Ulid;
use laravel::time::ToSpan;
use laravel::validation::invalid;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;

use crate::access::{self, Level};
use crate::activity::{self, Event};
use crate::jobs::ReadVersion;
use crate::pdfa::Piece;
use crate::storage::{Storage, s3_error};
use crate::tools::{self, Ending, Task, Tools};
use crate::{fact_proposals, findings, formats, tenancy, versions};

/// A page with fewer letters and digits of its own than this is read as a
/// picture too: a scan often has only the name of the scanner's app.
const HARDLY_ANY: usize = 100;

/// How many pages are read, and kept, at a time.
const AT_A_TIME: u32 = 10;

/// How many of them are read as pictures in one container, which may take 2
/// minutes: a page takes about 4 seconds, a full one longer.
const PICTURES: usize = 5;

/// The most letters kept of one page; the database refuses more.
const LONGEST: usize = 200_000;

/// How much of a note or a list is read.
const MOST_WORDS: u64 = 20 * 1024 * 1024;

/// How wide and high a photo is at most when it is read.
const PHOTO: u32 = 4000;

/// How the words of a kind of file are found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    Pdf,
    /// As the PDF that LibreOffice makes of it, so that a page is the page
    /// people see. The ending is the one it needs.
    Office(&'static str),
    Photo,
    /// The file is its words.
    Words,
    Email,
    Diagram,
}

/// How a file of this kind is read; `None` when it is only kept, or is a
/// drawing whose words we don't look for.
#[must_use]
pub fn how(media_type: &str) -> Option<How> {
    Some(match media_type {
        "application/pdf" => How::Pdf,
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document" => {
            How::Office("docx")
        }
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet" => How::Office("xlsx"),
        "application/vnd.openxmlformats-officedocument.presentationml.presentation" => {
            How::Office("pptx")
        }
        "application/msword" => How::Office("doc"),
        "application/vnd.ms-excel" => How::Office("xls"),
        "application/vnd.ms-powerpoint" => How::Office("ppt"),
        "application/vnd.visio" => How::Office("vsd"),
        "application/rtf" => How::Office("rtf"),
        "image/jpeg" | "image/png" | "image/tiff" | "image/webp" | "image/heif" => How::Photo,
        "text/plain" | "text/csv" => How::Words,
        "message/rfc822" => How::Email,
        "application/vnd.ms-visio.drawing" | "application/vnd.jgraph.mxfile" => How::Diagram,
        _ => return None,
    })
}

/// Where the words of a page come from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum From {
    File,
    /// How sure the reader was, in hundredths.
    Picture(i16),
    Nothing,
}

/// Words, and where they stand on their page, as `read.py` says: x, y, the
/// angle, the length and the height ([`Piece`]).
type Place = (String, f64, f64, f64, f64, f64);

#[derive(Debug, PartialEq)]
struct Page {
    body: String,
    from: From,
    /// Where the words stand, of a page read from a picture (W9.5).
    places: Vec<Place>,
    /// Whether a picture of it was looked at, which is what the page meter
    /// counts (D-097).
    looked: bool,
}

/// How a turn ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Turn {
    /// Nothing is left to read of the Version, or nothing may be.
    Over,
    /// More pages wait, for a turn behind whatever else does.
    More,
}

#[derive(db::FromRow)]
struct Work {
    storage_key: String,
    sha256: String,
    media_type: String,
    unlocked: bool,
    pages: Option<i32>,
    pages_done: i32,
}

impl Work {
    fn file(&self) -> (&str, &str, bool) {
        (&self.storage_key, &self.sha256, self.unlocked)
    }
}

/// Read pages of `version` until `turn` is over. A page that cannot be read
/// is kept as such; a file that cannot be opened is not tried again.
///
/// # Errors
///
/// Returns the storage or database error, or that no container can be
/// started here: the job tries again.
pub async fn read(
    storage: &Storage,
    tools: &Tools,
    (company, version): (Ulid, Ulid),
    turn: Duration,
) -> laravel::Result<Turn> {
    let began = Instant::now();
    let work = tenancy::within_for_worker(company, async |tx| begin(tx, company, version).await);
    let Some(work) = work.await? else {
        return Ok(Turn::Over);
    };
    let Some(how) = how(&work.media_type) else {
        return Ok(Turn::Over);
    };
    let folder = tempfile::tempdir()?;
    let file = folder.path().join("file");
    if !fetch_readable(storage, work.file(), &file).await? {
        // The regular checks tell whoever must know (W5.3).
        tracing::warn!(%company, %version, "A file is not read: it is not the one that was stored");
        return Ok(Turn::Over);
    }

    let opened = open(tools, how, folder.path(), &file).await?;
    let (source, pages) = match opened {
        Ok(opened) => opened,
        Err(ending) => {
            fail(company, version, ending).await?;
            return Ok(Turn::Over);
        }
    };
    let mut done = u32::try_from(work.pages_done).unwrap_or(0);
    if work.pages.is_none() && !know(company, version, pages).await? {
        return Ok(Turn::Over);
    }
    // What is longer than we read is searchable in part (D-098, D-203).
    let until = pages.min(tools.reading_pages).min(source.there());
    while done < until {
        let last = until.min(done + AT_A_TIME);
        let read = source.pages(tools, folder.path(), done + 1, last).await?;
        if !keep((company, version), done, &read, last == until).await? {
            // Another run of the job is at it, or the Version is gone.
            return Ok(Turn::Over);
        }
        done = last;
        if done < until && began.elapsed() >= turn {
            return Ok(Turn::More);
        }
    }
    Ok(Turn::Over)
}

/// What there is to do for `version`, if anything: not when it was read, when
/// nobody could check its file (D-193), or when its file is damaged (D-196).
/// Of a file with a password, its unlocked copy is read (D-219).
async fn begin(
    tx: &mut Transaction<'_>,
    company: Ulid,
    version: Ulid,
) -> laravel::Result<Option<Work>> {
    db::query!(
        tx,
        "INSERT INTO version_texts (company_id, version_id)
         SELECT company_id, version_id FROM readable_files
         WHERE version_id = {version} AND file_is_sound({company}, {version})
         ON CONFLICT DO NOTHING"
    )
    .insert()
    .await?;
    // Asked for again: from the first page.
    db::query!(
        tx,
        "UPDATE version_texts
         SET state = 'reading', pages = NULL, pages_done = 0, reason = NULL, asked_at = NULL, updated_at = now()
         WHERE version_id = {version} AND asked_at IS NOT NULL"
    )
    .update()
    .await?;
    db::query!(
        tx,
        "SELECT o.storage_key, o.sha256, o.media_type, o.unlocked, t.pages, t.pages_done
         FROM version_texts t
         JOIN readable_files o ON o.company_id = t.company_id AND o.version_id = t.version_id
         WHERE t.version_id = {version} AND t.state = 'reading' AND file_is_sound({company}, {version})"
    )
    .select_one_as::<Work>()
    .await
}

/// Forget what was read of `version`, and what was found on its pages: its
/// file is locked again (W14.7).
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn forget(tx: &mut Transaction<'_>, version: Ulid) -> laravel::Result<()> {
    db::query!(
        tx,
        "DELETE FROM version_findings WHERE version_id = {version}"
    )
    .delete()
    .await?;
    fact_proposals::forget(tx, version).await?;
    // Its pages go with it.
    db::query!(tx, "DELETE FROM version_texts WHERE version_id = {version}")
        .delete()
        .await?;
    Ok(())
}

/// Copy the Original file `key` to `to`. Returns whether it is the one that
/// was stored, by its hash.
pub(crate) async fn fetch(
    storage: &Storage,
    (key, sha256): (&str, &str),
    to: &Path,
) -> laravel::Result<bool> {
    fetch_readable(storage, (key, sha256, false), to).await
}

/// The same of a row of `readable_files`: the last says whether it is the
/// unlocked copy of a file.
pub(crate) async fn fetch_readable(
    storage: &Storage,
    (key, sha256, unlocked): (&str, &str, bool),
    to: &Path,
) -> laravel::Result<bool> {
    let body = if unlocked {
        storage.derived_file(key).await?
    } else {
        storage.original(key).await?
    };
    let Some(mut body) = body else {
        return Ok(false);
    };
    let mut file = tokio::fs::File::create(to).await?;
    let mut hash = Sha256::new();
    while let Some(bytes) = body.next().await {
        let bytes = bytes.map_err(s3_error)?;
        hash.update(&bytes);
        file.write_all(&bytes).await?;
    }
    file.flush().await?;
    Ok(hex::encode(hash.finalize()) == sha256)
}

/// A file that was opened, with the number of its pages.
enum Source {
    /// A PDF, the file's own or the one made of it.
    Pdf(PathBuf),
    Photos(PathBuf),
    /// Its pages came all at once.
    Ready(Vec<Page>),
}

/// Open `file`. The inner error is the file's own: nothing can be read of it.
async fn open(
    tools: &Tools,
    how: How,
    folder: &Path,
    file: &Path,
) -> laravel::Result<Result<(Source, u32), Ending>> {
    let run = async |task: Task, file: &Path| run(tools, task, file, folder).await;
    Ok(match how {
        How::Pdf => run(Task::CountPages, file)
            .await?
            .map(|parts| (Source::Pdf(file.to_owned()), parts.number())),
        How::Office(ending) => match run(Task::OfficeToPdf { ending }, file).await? {
            Ok(made) => {
                let pdf = made.path(1);
                run(Task::CountPages, &pdf)
                    .await?
                    .map(|parts| (Source::Pdf(pdf), parts.number()))
            }
            Err(ending) => Err(ending),
        },
        How::Photo => run(Task::CountPhotos, file)
            .await?
            .map(|parts| (Source::Photos(file.to_owned()), parts.number())),
        How::Words => {
            let (pages, more) = words(file).await?;
            let count = u32::try_from(pages.len()).unwrap_or(u32::MAX);
            Ok((Source::Ready(pages), count.saturating_add(u32::from(more))))
        }
        How::Email | How::Diagram => {
            let task = if how == How::Email {
                Task::ReadEmail
            } else {
                Task::ReadDiagram
            };
            run(task, file).await?.map(|parts| {
                let pages: Vec<_> = (1..=parts.count)
                    .map(|part| {
                        let body = parts.said(part).map_or_else(String::new, |said| said.text);
                        Page::of_the_file(body)
                    })
                    .collect();
                let count = u32::try_from(pages.len()).unwrap_or(u32::MAX);
                (Source::Ready(pages), count)
            })
        }
    })
}

impl Source {
    /// How many of its pages can be read: a long note is not taken whole.
    fn there(&self) -> u32 {
        match self {
            Self::Ready(pages) => u32::try_from(pages.len()).unwrap_or(u32::MAX),
            Self::Pdf(_) | Self::Photos(_) => u32::MAX,
        }
    }

    /// The pages from `first` to `last`, counted from 1.
    async fn pages(
        &self,
        tools: &Tools,
        folder: &Path,
        first: u32,
        last: u32,
    ) -> laravel::Result<Vec<Page>> {
        let mut pages = Vec::new();
        match self {
            Self::Pdf(pdf) => {
                let own = Task::PdfText { first, last };
                let own = run(tools, own, pdf, folder).await?.ok();
                let own: Vec<_> = (0..=last - first)
                    .map(|page| {
                        let text = own.as_ref().and_then(|own| own.text(page as usize + 1));
                        text.unwrap_or_default()
                    })
                    .collect();
                let mut seen = pictures(tools, folder, pdf, first, &own).await?;
                for (own, seen) in own.into_iter().zip(seen.drain(..)) {
                    let looked = letters(&own) < HARDLY_ANY;
                    pages.push(better(own, seen, looked));
                }
            }
            Self::Photos(photos) => {
                for page in first - 1..last {
                    let task = Task::Photo { page, size: PHOTO };
                    let seen = match run(tools, task, photos, folder).await? {
                        Ok(jpeg) => {
                            let read = run(tools, Task::ReadPhoto, &jpeg.path(1), folder).await?;
                            read.ok().and_then(|parts| parts.said(1))
                        }
                        Err(_) => None,
                    };
                    pages.push(better(String::new(), seen, true));
                }
            }
            Self::Ready(ready) => {
                for page in &ready[first as usize - 1..last as usize] {
                    pages.push(Page {
                        body: page.body.clone(),
                        places: Vec::new(),
                        ..*page
                    });
                }
            }
        }
        Ok(pages)
    }
}

/// What a picture of each page says, for those with hardly any words of
/// their `own`. Pages side by side are read together, because the reader
/// takes a while to start; when that fails each is tried alone, so that one
/// bad page does not take the others along.
async fn pictures(
    tools: &Tools,
    folder: &Path,
    pdf: &Path,
    first: u32,
    own: &[String],
) -> laravel::Result<Vec<Option<Said>>> {
    let mut seen: Vec<Option<Said>> = own.iter().map(|_| None).collect();
    let mut at = 0;
    while at < own.len() {
        let together = own[at..]
            .iter()
            .take(PICTURES)
            .take_while(|own| letters(own) < HARDLY_ANY)
            .count();
        if together == 0 {
            at += 1;
            continue;
        }
        let page = |index: usize| first + u32::try_from(index).unwrap_or(0);
        let task = Task::ReadPdf {
            first: page(at),
            last: page(at + together - 1),
        };
        match run(tools, task, pdf, folder).await? {
            Ok(parts) if parts.count == together => {
                for part in 0..together {
                    seen[at + part] = parts.said(part + 1);
                }
            }
            _ if together > 1 => {
                for (index, seen) in seen.iter_mut().enumerate().skip(at).take(together) {
                    let (first, last) = (page(index), page(index));
                    let alone = Task::ReadPdf { first, last };
                    let read = run(tools, alone, pdf, folder).await?;
                    *seen = read.ok().and_then(|parts| parts.said(1));
                }
            }
            _ => {}
        }
        at += together;
    }
    Ok(seen)
}

/// The page as it says most: its own words, or those on a picture of it.
fn better(own: String, seen: Option<Said>, looked: bool) -> Page {
    match seen {
        Some(seen) if letters(&seen.text) > letters(&own) => Page {
            #[expect(clippy::cast_possible_truncation, reason = "from 0 to 100")]
            from: From::Picture((seen.sure.unwrap_or(0.0).clamp(0.0, 1.0) * 100.0).round() as i16),
            body: seen.text,
            places: seen.places,
            looked,
        },
        _ => Page {
            looked,
            ..Page::of_the_file(own)
        },
    }
}

impl Page {
    fn of_the_file(body: String) -> Self {
        let from = if body.trim().is_empty() {
            From::Nothing
        } else {
            From::File
        };
        Self {
            body,
            from,
            places: Vec::new(),
            looked: false,
        }
    }
}

fn letters(text: &str) -> usize {
    text.chars().filter(|c| c.is_alphanumeric()).count()
}

/// A note or a list, in parts no longer than a page may be. One without a
/// word has no pages. Also whether it goes on after what was read of it.
async fn words(file: &Path) -> laravel::Result<(Vec<Page>, bool)> {
    use tokio::io::AsyncReadExt;
    let mut content = Vec::new();
    let file = tokio::fs::File::open(file).await?;
    let more = file.metadata().await?.len() > MOST_WORDS;
    file.take(MOST_WORDS).read_to_end(&mut content).await?;
    let text = formats::words(&content);
    let mut pages = Vec::new();
    let mut part = String::new();
    let mut length = 0;
    for letter in text.chars() {
        // Cut between lines where there are some.
        if length == LONGEST || (letter == '\n' && length > LONGEST / 2) {
            pages.push(Page::of_the_file(std::mem::take(&mut part)));
            length = 0;
        }
        part.push(letter);
        length += 1;
    }
    if !part.trim().is_empty() {
        pages.push(Page::of_the_file(part));
    }
    Ok((pages, more))
}

/// What a container handed back.
struct Parts {
    folder: PathBuf,
    count: usize,
}

/// What the reader says of a page. It read an untrusted file, so nothing of
/// this is trusted.
#[derive(Deserialize)]
struct Said {
    text: String,
    sure: Option<f64>,
    #[serde(default)]
    places: Vec<Place>,
}

/// More than this is no page: a letter takes at most 12 bytes as JSON, and
/// is there once more with its place.
const LONGEST_PART: u64 = LONGEST as u64 * 48;

impl Parts {
    fn path(&self, part: usize) -> PathBuf {
        self.folder.join(part.to_string())
    }

    fn text(&self, part: usize) -> Option<String> {
        let path = self.path(part);
        let size = std::fs::metadata(&path).ok()?.len();
        if size > LONGEST_PART {
            return None;
        }
        Some(String::from_utf8_lossy(&std::fs::read(path).ok()?).into_owned())
    }

    fn said(&self, part: usize) -> Option<Said> {
        serde_json::from_str(&self.text(part)?).ok()
    }

    /// The number in the only part; 0 when it is none.
    fn number(&self) -> u32 {
        let said = self.text(1).unwrap_or_default();
        said.trim().parse().unwrap_or(0)
    }
}

/// A Version whose words can be put on a copy of it (W9.5).
#[derive(db::FromRow)]
pub(crate) struct Placed {
    pub version_id: Ulid,
    pub pages: i32,
    /// When it was read, in microseconds since 1970.
    pub read_at: i64,
}

/// Those of `versions` that were read to the end, with a page at least that
/// was read from a picture, and where the words stand on every such page.
/// Ask only for ones the person may open.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn placed(
    tx: &mut Transaction<'_>,
    versions: &[Ulid],
) -> laravel::Result<Vec<Placed>> {
    let versions = json!(versions);
    db::query!(
        tx,
        "SELECT t.version_id, t.pages, (extract(epoch FROM t.updated_at) * 1000000)::bigint AS read_at
         FROM version_texts t
         JOIN page_texts p ON p.company_id = t.company_id AND p.version_id = t.version_id AND p.read_from = 'picture'
         LEFT JOIN page_places w ON w.company_id = p.company_id AND w.version_id = p.version_id AND w.page = p.page
         WHERE t.version_id = ANY (ARRAY(SELECT jsonb_array_elements_text({versions}::jsonb)))
           AND t.state = 'read' AND t.pages_done = t.pages
         GROUP BY t.company_id, t.version_id
         HAVING count(w.page) = count(*)"
    )
    .select_as::<Placed>()
    .await
}

/// Pages of `file` as they look, for a searchable copy (W9.5): each a JPEG,
/// how wide it is in points if the file says so, and the words it has with
/// their places. The words are the page's own, or those that were read from
/// a picture of it. The inner error says why it cannot be done.
///
/// # Errors
///
/// Returns the database's error, or that no container can be started here.
pub(crate) async fn sheets(
    tools: &Tools,
    (company, version): (Ulid, Ulid),
    how: How,
    file: &Path,
    folder: &Path,
    (first, last): (u32, u32),
) -> laravel::Result<Result<Vec<Sheet>, Ending>> {
    let mut read = read_places(company, version, (first, last)).await?;
    let mut sheets = Vec::new();
    if how == How::Photo {
        for page in first..=last {
            // The very picture that was read, so that the words fit on it.
            let task = Task::Photo {
                page: page - 1,
                size: PHOTO,
            };
            let jpeg = match run(tools, task, file, folder).await? {
                Ok(parts) => parts.path(1),
                Err(ending) => return Ok(Err(ending)),
            };
            let words = read.remove(&page).unwrap_or_default();
            sheets.push(Sheet {
                jpeg,
                wide: None,
                words: pieces(words),
            });
        }
        return Ok(Ok(sheets));
    }
    let parts = match run(tools, Task::Sheets { first, last }, file, folder).await? {
        Ok(parts) => parts,
        Err(ending) => return Ok(Err(ending)),
    };
    let many = (last - first + 1) as usize;
    if parts.count != many * 2 {
        return Ok(Err(Ending::Unreadable));
    }
    for (page, part) in (first..=last).zip((1..).step_by(2)) {
        let own: Option<OfTheFile> = parts
            .text(part + 1)
            .and_then(|said| serde_json::from_str(&said).ok());
        let Some(own) = own else {
            return Ok(Err(Ending::Unreadable));
        };
        sheets.push(Sheet {
            jpeg: parts.path(part),
            wide: Some(own.wide),
            words: pieces(read.remove(&page).unwrap_or(own.places)),
        });
    }
    Ok(Ok(sheets))
}

/// A page as it looks.
pub(crate) struct Sheet {
    pub jpeg: PathBuf,
    pub wide: Option<f64>,
    pub words: Vec<Piece>,
}

/// What `read.py sheets` says of a page, besides its picture.
#[derive(Deserialize)]
struct OfTheFile {
    wide: f64,
    places: Vec<Place>,
}

fn pieces(places: Vec<Place>) -> Vec<Piece> {
    places
        .into_iter()
        .map(|(text, x, y, angle, length, height)| Piece {
            text,
            x,
            y,
            angle,
            length,
            height,
        })
        .collect()
}

/// A file whose text was read, which nobody looked at since for codes and
/// line items (W14.5).
#[derive(db::FromRow)]
pub(crate) struct ToLookAt {
    pub version_id: Ulid,
    storage_key: String,
    sha256: String,
    media_type: String,
    unlocked: bool,
    pub pages: i32,
    pub pages_done: i32,
    /// When its text was read, in microseconds since 1970.
    pub read_at: i64,
}

impl ToLookAt {
    pub fn file(&self) -> (&str, &str, bool) {
        (&self.storage_key, &self.sha256, self.unlocked)
    }

    /// How it is looked at.
    pub fn how(&self) -> How {
        how(&self.media_type).unwrap_or(How::Pdf)
    }
}

/// `version`, or every Version of the company, when it is still to be looked
/// at: not one nobody could check (D-193) or that is damaged (D-196).
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn to_look_at(
    tx: &mut Transaction<'_>,
    version: Option<Ulid>,
) -> laravel::Result<Vec<ToLookAt>> {
    let mut found = db::query!(
        tx,
        "SELECT t.version_id, o.storage_key, o.sha256, o.media_type, o.unlocked, t.pages, t.pages_done,
                (extract(epoch FROM t.updated_at) * 1000000)::bigint AS read_at
         FROM version_texts t
         JOIN readable_files o ON o.company_id = t.company_id AND o.version_id = t.version_id
         LEFT JOIN version_findings f ON f.company_id = t.company_id AND f.version_id = t.version_id
         WHERE ({version}::varchar IS NULL OR t.version_id = {version})
           AND t.state = 'read' AND t.asked_at IS NULL AND t.pages_done > 0
           AND file_is_sound(o.company_id, o.version_id)
           AND f.text_of IS DISTINCT FROM t.updated_at
         ORDER BY t.version_id DESC"
    )
    .select_as::<ToLookAt>()
    .await?;
    found.retain(|one| findings::looked_at(&one.media_type).is_some());
    Ok(found)
}

/// What is on a page besides its text.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct OnPage {
    /// The kind of each code and what it holds, as `read.py codes` says.
    pub codes: Vec<(String, String)>,
    /// Where the words stand.
    pub places: Vec<Place>,
}

/// What is on the first `many` pages of `file` (W14.5). A page that cannot
/// be looked at has what was read of it before, or nothing.
///
/// # Errors
///
/// Returns the database's error, or that no container can be started here.
pub(crate) async fn on_pages(
    tools: &Tools,
    (company, version): (Ulid, Ulid),
    how: How,
    file: &Path,
    folder: &Path,
    many: u32,
) -> laravel::Result<Vec<OnPage>> {
    let mut read = read_places(company, version, (1, many)).await?;
    let mut pages: Vec<OnPage> = Vec::new();
    let said = |parts: &Parts, part| serde_json::from_str(&parts.text(part)?).ok();
    let together = Task::PdfCodes {
        first: 1,
        last: many,
    };
    let together = match how {
        How::Photo => None,
        _ => run(tools, together, file, folder).await?.ok(),
    };
    for page in 1..=many {
        let part = usize::try_from(page)?;
        let on = if how == How::Photo {
            // The very picture that was read.
            let task = Task::Photo {
                page: page - 1,
                size: PHOTO,
            };
            match run(tools, task, file, folder).await? {
                Ok(jpeg) => run(tools, Task::PhotoCodes, &jpeg.path(1), folder).await?,
                Err(ending) => Err(ending),
            }
            .ok()
            .and_then(|parts| said(&parts, 1))
        } else if let Some(together) = &together {
            said(together, part)
        } else {
            // One bad page does not take the others along.
            let alone = Task::PdfCodes {
                first: page,
                last: page,
            };
            let alone = run(tools, alone, file, folder).await?;
            alone.ok().and_then(|parts| said(&parts, 1))
        };
        let mut on: OnPage = on.unwrap_or_default();
        if let Some(places) = read.remove(&page) {
            on.places = places;
        }
        pages.push(on);
    }
    Ok(pages)
}

#[derive(db::FromRow)]
struct OnAPage {
    page: i32,
    places: String,
}

/// Where the words stand on those of the pages that were read from pictures.
async fn read_places(
    company: Ulid,
    version: Ulid,
    (first, last): (u32, u32),
) -> laravel::Result<HashMap<u32, Vec<Place>>> {
    let (first, last) = (i32::try_from(first)?, i32::try_from(last)?);
    let rows = tenancy::within_for_worker(company, async |tx| {
        db::query!(
            tx,
            "SELECT page, places::text AS places FROM page_places
             WHERE version_id = {version} AND page BETWEEN {first} AND {last}"
        )
        .select_as::<OnAPage>()
        .await
    })
    .await?;
    rows.into_iter()
        .map(|row| Ok((u32::try_from(row.page)?, serde_json::from_str(&row.places)?)))
        .collect()
}

/// Run `task` in a folder of its own inside `folder`. The inner error says
/// why nothing came of it.
async fn run(
    tools: &Tools,
    task: Task,
    file: &Path,
    folder: &Path,
) -> laravel::Result<Result<Parts, Ending>> {
    let folder = tempfile::tempdir_in(folder)?.keep();
    Ok(match tools::run(tools, task, file, &folder).await? {
        Ending::Made(count) => Ok(Parts { folder, count }),
        ending => Err(ending),
    })
}

/// Note how many pages there are. Returns whether the Version is still there
/// to be read.
async fn know(company: Ulid, version: Ulid, pages: u32) -> laravel::Result<bool> {
    let pages = i32::try_from(pages).unwrap_or(i32::MAX);
    let known = tenancy::within_for_worker(company, async |tx| {
        db::query!(
            tx,
            "UPDATE version_texts
             SET pages = {pages}, state = CASE WHEN {pages} = 0 THEN 'read' ELSE state END, updated_at = now()
             WHERE version_id = {version} AND state = 'reading' AND pages IS NULL"
        )
        .update()
        .await
    });
    Ok(known.await? == 1)
}

/// Keep the pages after the first `done`, the last of them when `whole`.
/// Returns false when that is not how far the Version is any more.
async fn keep(
    (company, version): (Ulid, Ulid),
    done: u32,
    pages: &[Page],
    whole: bool,
) -> laravel::Result<bool> {
    let looked = i64::try_from(pages.iter().filter(|page| page.looked).count()).unwrap_or(0);
    let month = month(0)?;
    let before = i32::try_from(done).unwrap_or(i32::MAX);
    let now = before.saturating_add(i32::try_from(pages.len()).unwrap_or(i32::MAX));
    tenancy::within_for_worker(company, async |tx| {
        let moved = db::query!(
            tx,
            "UPDATE version_texts
             SET pages_done = {now}, state = CASE WHEN {whole} THEN 'read' ELSE state END, updated_at = now()
             WHERE version_id = {version} AND state = 'reading' AND pages_done = {before}"
        )
        .update()
        .await?;
        if moved == 0 {
            return Ok(false);
        }
        for (page, content) in (before + 1..).zip(pages) {
            // Letters with their marks in one way (D-066), so that a search
            // finds what looks the same.
            let body = content.body.trim().chars().filter(|c| *c != '\0');
            let body: String = body.take(LONGEST).collect();
            // Not `ON CONFLICT`, for which the worker would need to read text.
            let longest = i32::try_from(LONGEST).unwrap_or(i32::MAX);
            let (from, sure) = match content.from {
                From::File => ("file", None),
                From::Picture(sure) => ("picture", Some(sure)),
                From::Nothing => ("nothing", None),
            };
            db::query!(
                tx,
                "WITH words AS (SELECT left(normalize({body}, NFC), {longest}) AS body),
                 changed AS (
                     UPDATE page_texts p SET body = words.body, read_from = {from}, sure = {sure} FROM words
                     WHERE p.version_id = {version} AND p.page = {page} RETURNING p.page
                 )
                 INSERT INTO page_texts (company_id, version_id, page, body, read_from, sure)
                 SELECT {company}, {version}, {page}, body, {from}, {sure} FROM words
                 WHERE NOT EXISTS (SELECT 1 FROM changed)"
            )
            .insert()
            .await?;
            db::query!(
                tx,
                "DELETE FROM page_places WHERE version_id = {version} AND page = {page}"
            )
            .delete()
            .await?;
            if from == "picture" {
                let places = serde_json::to_string(&content.places)?.replace("\\u0000", "");
                db::query!(
                    tx,
                    "INSERT INTO page_places (company_id, version_id, page, places)
                     VALUES ({company}, {version}, {page}, {places}::text::jsonb)"
                )
                .insert()
                .await?;
            }
        }
        if looked > 0 {
            db::query!(
                tx,
                "INSERT INTO pages_read (company_id, month, pages) VALUES ({company}, {month}::text::date, {looked})
                 ON CONFLICT (company_id, month) DO UPDATE SET pages = pages_read.pages + excluded.pages"
            )
            .insert()
            .await?;
        }
        Ok(true)
    })
    .await
}

/// Nothing can be read of the file, for what `ending` says.
async fn fail(company: Ulid, version: Ulid, ending: Ending) -> laravel::Result<()> {
    let reason = match ending {
        Ending::Made(_) | Ending::Unreadable => "unreadable",
        Ending::NeedsPassword => "needs_password",
        Ending::TookTooLong => "took_too_long",
        Ending::TooLarge => "too_large",
    };
    tracing::warn!(%company, %version, reason, "The text of a file could not be read");
    tenancy::within_for_worker(company, async |tx| {
        db::query!(
            tx,
            "UPDATE version_texts SET state = 'failed', reason = {reason}, updated_at = now()
             WHERE version_id = {version} AND state = 'reading'"
        )
        .update()
        .await
    })
    .await?;
    Ok(())
}

/// The first day of this month, or of one `back` from it, in Manila.
pub(crate) fn month(back: i32) -> laravel::Result<String> {
    let today = crate::details::today()?;
    let day = today.first_of_month().checked_sub(back.months())?;
    Ok(day.to_string())
}

/// Note, in the transaction that adds `version`, that its file waits to be
/// read, if it is one we read. Whoever adds it sends [`ReadVersion`] after.
///
/// [`ReadVersion`]: crate::jobs::ReadVersion
///
/// # Errors
///
/// Returns the database's error.
pub async fn wait(
    tx: &mut Transaction<'_>,
    company: Ulid,
    version: Ulid,
    media_type: &str,
) -> laravel::Result<()> {
    if how(media_type).is_some() {
        db::query!(
            tx,
            "INSERT INTO version_texts (company_id, version_id)
             SELECT company_id, version_id FROM readable_files
             WHERE company_id = {company} AND version_id = {version}
             ON CONFLICT DO NOTHING"
        )
        .insert()
        .await?;
    }
    Ok(())
}

/// What an admin is told when `version` cannot be read again now.
pub const BEING_READ: &str = "This Version is being read already.";

/// Have the text of `version` read again, for a company admin who manages
/// its Folder: after the reader became better, or when its words are not
/// found. What is there stays until the new text takes its place. Returns
/// the Document.
///
/// # Errors
///
/// 404 when the person cannot open the Document, 403 without Manage on its
/// Folder, a validation error on `version` when it is being read, or was
/// never to be, or the database's error.
pub async fn read_again(company: Ulid, actor: i64, version: Ulid) -> laravel::Result<Ulid> {
    let document = access::within(company, actor, async |tx, gate| {
        let document = versions::document_of(tx, version, false).await?;
        gate.document(tx, document, Level::Manage).await?;
        let asked = db::query!(
            tx,
            "UPDATE version_texts SET asked_at = now()
             WHERE version_id = {version} AND state <> 'reading' AND asked_at IS NULL"
        )
        .update()
        .await?;
        if asked == 0 {
            invalid!(version => BEING_READ);
        }
        let number: Option<i32> =
            db::query!(tx, "SELECT number FROM versions WHERE id = {version}")
                .scalar()
                .await?;
        let event = Event::VersionReadAgain {
            version,
            number: number.unwrap_or_default(),
        };
        activity::record(tx, company, Some(actor), &event).await?;
        Ok(document)
    })
    .await?;
    ReadVersion {
        company_id: company,
        version_id: version,
        later: false,
    }
    .send()
    .await?;
    Ok(document)
}

/// Which of the Versions of `document` can be read again: all but those that
/// wait, or whose files are not read.
///
/// # Errors
///
/// Returns the database's error.
pub async fn finished(tx: &mut Transaction<'_>, document: Ulid) -> laravel::Result<HashSet<Ulid>> {
    let rows = db::query!(
        tx,
        "SELECT t.version_id FROM version_texts t
         JOIN versions v ON v.company_id = t.company_id AND v.id = t.version_id
         WHERE v.document_id = {document} AND t.state <> 'reading' AND t.asked_at IS NULL"
    )
    .select()
    .await?;
    rows.iter().map(|row| row.try_get("version_id")).collect()
}

/// Whether the text of `version` is still on its way.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn is_coming(tx: &mut Transaction<'_>, version: Ulid) -> laravel::Result<bool> {
    let coming: Option<bool> = db::query!(
        tx,
        "SELECT state = 'reading' FROM version_texts WHERE version_id = {version}"
    )
    .scalar()
    .await?;
    Ok(coming.unwrap_or(false))
}

/// How many pages the file of `version` has; none while nobody has counted
/// them. Check first that the person may open it.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn page_count(
    tx: &mut Transaction<'_>,
    version: Ulid,
) -> laravel::Result<Option<i32>> {
    let pages: Option<Option<i32>> = db::query!(
        tx,
        "SELECT pages FROM version_texts WHERE version_id = {version}"
    )
    .scalar()
    .await?;
    Ok(pages.flatten())
}

/// Below this, in hundredths, the reader was so unsure of a page that many
/// of its words are wrong or missing. Measured in D-211: it is 98 or more of
/// a good scan, and at 92 two words in five are lost.
const HARD_TO_READ: i16 = 95;

/// What the people who see a Version are told of how it was read.
#[derive(Clone, Debug, Default, PartialEq, Eq, db::FromRow)]
pub struct HowRead {
    version_id: Ulid,
    /// How many of its pages were read, when it is longer than we read: only
    /// those can be searched (D-065).
    pub first_pages: Option<i32>,
    /// The pages where many words are wrong or missing (W9.4, D-211).
    #[db(json)]
    pub hard_pages: Vec<i32>,
    /// No word was found on any page. One page without words is the back of
    /// a paper, and is not told.
    pub no_words: bool,
}

/// How each of `versions` was read, of those that were. Ask only for ones
/// the person can see.
///
/// # Errors
///
/// Returns the database's error.
pub async fn how_read(
    tx: &mut Transaction<'_>,
    versions: &[Ulid],
) -> laravel::Result<HashMap<Ulid, HowRead>> {
    let versions = json!(versions);
    let rows = db::query!(
        tx,
        "SELECT t.version_id, CASE WHEN t.pages_done < t.pages THEN t.pages_done END AS first_pages,
                coalesce(jsonb_agg(p.page ORDER BY p.page) FILTER (WHERE p.sure < {HARD_TO_READ}), '[]') AS hard_pages,
                coalesce(bool_and(p.read_from = 'nothing'), false) AS no_words
         FROM version_texts t
         LEFT JOIN page_texts p ON p.company_id = t.company_id AND p.version_id = t.version_id
         WHERE t.version_id = ANY (ARRAY(SELECT jsonb_array_elements_text({versions}::jsonb))) AND t.state = 'read'
         GROUP BY t.company_id, t.version_id"
    )
    .select_as::<HowRead>()
    .await?;
    Ok(rows.into_iter().map(|row| (row.version_id, row)).collect())
}

/// The places to fill, such as `{{contact.name}}`, in the text of each
/// Version that has one, or of `document`'s alone (W14.10, D-217). The
/// database gives these and nothing else of the text. It is for
/// `src/templates.rs`, which asks who may open the Version before it says
/// anything of it.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn with_places(
    tx: &mut Transaction<'_>,
    document: Option<Ulid>,
) -> laravel::Result<HashMap<Ulid, String>> {
    let rows = db::query!(
        tx,
        "SELECT w.version_id, w.places
         FROM places_written() w
         WHERE {document}::varchar IS NULL
            OR w.version_id IN (SELECT v.id FROM versions v WHERE v.document_id = {document})"
    )
    .select()
    .await?;
    rows.iter()
        .map(|row| Ok((row.try_get("version_id")?, row.try_get("places")?)))
        .collect()
}

/// The pages of one month that were read from pictures of them (D-097).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, db::FromRow)]
pub struct Month {
    /// Its first day, in Manila.
    pub month: String,
    pub pages: i64,
}

/// How many files of the company wait to be read. One that is damaged does
/// not (W5.3).
///
/// # Errors
///
/// Returns the database's error.
pub async fn waiting(tx: &mut Transaction<'_>) -> laravel::Result<i64> {
    let waiting: Option<i64> = db::query!(
        tx,
        "SELECT count(*) FROM version_texts t
         WHERE (t.state = 'reading' OR t.asked_at IS NOT NULL) AND file_is_sound(t.company_id, t.version_id)"
    )
    .scalar()
    .await?;
    Ok(waiting.unwrap_or(0))
}

/// The last `many` months, the newest first, from the first in which a page
/// was read. This month is always there.
///
/// # Errors
///
/// Returns the database's error.
pub async fn months(tx: &mut Transaction<'_>, many: i32) -> laravel::Result<Vec<Month>> {
    let (this, first) = (month(0)?, month(many - 1)?);
    db::query!(
        tx,
        "SELECT to_char(m, 'YYYY-MM-DD') AS month, coalesce(p.pages, 0) AS pages
         FROM generate_series(
                  greatest({first}::text::date, coalesce((SELECT min(month) FROM pages_read), {this}::text::date)),
                  {this}::text::date, interval '1 month') m
         LEFT JOIN pages_read p ON p.month = m::date
         ORDER BY m DESC"
    )
    .select_as()
    .await
}

/// Have every file of the company that was read, read again: for us, after
/// the reader became better. [`unread`] then finds them all.
///
/// # Errors
///
/// Returns the database's error.
pub async fn read_all_again(company: Ulid) -> laravel::Result<()> {
    tenancy::within_for_worker(company, async |tx| {
        db::query!(
            tx,
            "UPDATE version_texts SET asked_at = now() WHERE state <> 'reading' AND asked_at IS NULL"
        )
        .update()
        .await
    })
    .await?;
    Ok(())
}

/// Versions of the company nobody read yet, the newest first: from before
/// this, asked for again, or whose job was lost. One that a job may still be
/// at is left out.
///
/// # Errors
///
/// Returns the database error when the query fails.
pub async fn unread(company: Ulid) -> laravel::Result<Vec<Ulid>> {
    let rows = tenancy::within_for_worker(company, async |tx| {
        db::query!(
            tx,
            "SELECT o.version_id, o.media_type FROM readable_files o
             LEFT JOIN version_texts t ON t.company_id = o.company_id AND t.version_id = o.version_id
             WHERE file_is_sound(o.company_id, o.version_id)
               AND (t.version_id IS NULL OR t.asked_at IS NOT NULL OR (t.state = 'reading' AND t.updated_at < now() - interval '1 day'))
             ORDER BY o.version_id DESC"
        )
        .select()
        .await
    })
    .await?;
    let mut found = Vec::new();
    for row in rows {
        if how(&row.try_get::<String>("media_type")?).is_some() {
            found.push(row.try_get("version_id")?);
        }
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::Parts;

    /// A container that was taken over could hand back anything (D-201).
    #[test]
    fn a_part_longer_than_a_page_can_be_is_not_read() {
        let folder = tempfile::tempdir().expect("a folder");
        let parts = Parts {
            folder: folder.path().to_owned(),
            count: 1,
        };
        // The 200,000 letters of the longest page, 48 bytes each.
        for (size, read) in [(9_600_000, true), (9_600_001, false)] {
            let part = std::fs::File::create(parts.path(1)).expect("a part");
            part.set_len(size).expect("its length");
            assert_eq!(parts.text(1).is_some(), read, "{size}");
        }
    }
}
