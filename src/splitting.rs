//! Splitting one scan that holds several papers (W14.4, D-249).
//!
//! The worker says of each page of a scan in the Inbox whether it is our
//! separator sheet, the empty side of a paper, or a page ([`look`]). From that
//! comes a proposal ([`proposed`]), and whoever sees the scan in the Inbox
//! checks it, changes it and splits ([`split`]).
//!
//! Each paper is then an upload of its own: the worker makes its file of the
//! scan's pages ([`cut`]), copied as they are, and checks it as any other
//! (`src/jobs/scan_upload.rs`). The scan itself leaves the Inbox and is kept.
//! It has the pages of every paper, so when one of them is deleted for good
//! the scan goes with it (`src/trash.rs`).

use std::path::{Path, PathBuf};

use laravel::db::{self, Transaction};
use laravel::str::{self, Ulid};
use laravel::validation::invalid;

use crate::activity::{self, Event};
use crate::jobs::ScanUpload;
use crate::put_aside::{PutAsideFor, put_aside};
use crate::storage::{Folder, Storage};
use crate::tools::{self, Ending, Task, Tools};
use crate::{access, previews, reading, requests, tenancy};

/// The most pages of a scan that are looked at, shown and split.
pub const MOST_PAGES: u32 = previews::MOST_PAGES;
/// The most papers one scan is split into.
pub const MOST_PARTS: usize = 100;

/// The sheet people print to put between two papers. `papers` in
/// containers/reader/read.py knows it by its code.
pub static SEPARATOR_SHEET: &[u8] = include_bytes!("splitting/separator-sheet.pdf");

/// What someone is told when the papers they asked for are none.
pub const NOT_PAPERS: &str =
    "Each page can be in one Document only, and each Document needs a page.";
/// And of a single one.
pub const ONLY_ONE: &str = "Start a second Document on one of the pages.";
/// And of a file that is not split.
pub const NOT_FOR_THIS: &str = "This file can't be split.";
/// Why a paper was not made.
pub const GONE: &str = "The scan it is part of is not there any more.";
const NOT_CUT: &str = "Its pages could not be taken out of the scan.";

/// Some pages of a scan, in their order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pages(Vec<u32>);

impl Pages {
    /// `1-4,6` as it is sent and stored: each page once, in their order, and
    /// none after [`MOST_PAGES`].
    #[must_use]
    pub fn read(written: &str) -> Option<Self> {
        let number = |text: &str| -> Option<u32> {
            let plain = !text.starts_with('0') && text.bytes().all(|b| b.is_ascii_digit());
            let number = text.parse().ok().filter(|_| plain)?;
            (number <= MOST_PAGES).then_some(number)
        };
        let mut pages: Vec<u32> = Vec::new();
        for piece in written.split(',') {
            let (first, last) = match piece.split_once('-') {
                Some((first, last)) => (number(first)?, number(last)?),
                None => (number(piece)?, number(piece)?),
            };
            if first > last || pages.last().is_some_and(|before| *before >= first) {
                return None;
            }
            pages.extend(first..=last);
        }
        Some(Self(pages))
    }

    /// `1-4,6`.
    #[must_use]
    pub fn written(&self) -> String {
        self.runs()
            .iter()
            .map(|(first, last)| {
                if first == last {
                    first.to_string()
                } else {
                    format!("{first}-{last}")
                }
            })
            .collect::<Vec<_>>()
            .join(",")
    }

    /// In words, as resources/js/lib/splitting.ts says it on the screens:
    /// "pages 1 to 4 and 6".
    #[must_use]
    pub fn said(&self) -> String {
        let word = if self.0.len() == 1 { "page" } else { "pages" };
        let mut runs: Vec<String> = self
            .runs()
            .iter()
            .map(|(first, last)| match last - first {
                0 => first.to_string(),
                1 => format!("{first} and {last}"),
                _ => format!("{first} to {last}"),
            })
            .collect();
        let last = runs.pop().unwrap_or_default();
        if runs.is_empty() {
            format!("{word} {last}")
        } else {
            format!("{word} {} and {last}", runs.join(", "))
        }
    }

    fn runs(&self) -> Vec<(u32, u32)> {
        let mut runs: Vec<(u32, u32)> = Vec::new();
        for page in &self.0 {
            match runs.last_mut() {
                Some((_, last)) if *last + 1 == *page => *last = *page,
                _ => runs.push((*page, *page)),
            }
        }
        runs
    }
}

/// The papers in a scan whose pages say `papers`, a letter for each: `s` for a
/// separator sheet, `b` for an empty side and `p` for any other. None when it
/// looks like one paper.
///
/// Where there are sheets they alone say where a paper ends: someone who put
/// them there scanned the backs too, and an empty one may be in the middle of
/// a paper. The back of a sheet is no page of what follows.
#[must_use]
pub fn proposed(papers: &str) -> Vec<Pages> {
    let sheets = papers.contains('s');
    let mut found: Vec<Vec<u32>> = vec![Vec::new()];
    let mut behind_a_sheet = false;
    for (page, letter) in (1..).zip(papers.chars()) {
        let ends = match letter {
            's' => true,
            'b' => !sheets || behind_a_sheet,
            _ => false,
        };
        behind_a_sheet = letter == 's';
        if !ends {
            found.last_mut().expect("one at least").push(page);
        } else if found.last().is_some_and(|pages| !pages.is_empty()) {
            found.push(Vec::new());
        }
    }
    found.retain(|pages| !pages.is_empty());
    if (2..=MOST_PARTS).contains(&found.len()) {
        found.into_iter().map(Pages).collect()
    } else {
        Vec::new()
    }
}

/// What each page of the PDF at `file` says of where a paper begins, for
/// [`proposed`]; none when it cannot be told.
///
/// # Errors
///
/// Returns that no container can be started here.
pub(crate) async fn look(
    tools: &Tools,
    file: &Path,
    folder: &Path,
    pages: u32,
) -> laravel::Result<Option<String>> {
    let mut papers = String::new();
    for (first, last) in stretches(pages) {
        let into = folder.join(format!("papers-{first}"));
        tokio::fs::create_dir(&into).await?;
        let many = usize::try_from(last - first + 1)?;
        match tools::run(tools, Task::Papers { first, last }, file, &into).await? {
            Ending::Made(parts) if parts == many => {}
            _ => return Ok(None),
        }
        for part in 1..=many {
            // What a container hands back is not trusted: anything else it
            // says is a page.
            let said = tokio::fs::read(into.join(part.to_string())).await?;
            papers.push(match said.as_slice() {
                b"sheet" => 's',
                b"blank" => 'b',
                _ => 'p',
            });
        }
    }
    Ok(Some(papers))
}

/// The first and last page of each stretch of `pages`: so many at a time
/// that one container can look at them in time.
fn stretches(pages: u32) -> impl Iterator<Item = (u32, u32)> {
    const TOGETHER: u32 = 50;
    (0..pages.div_ceil(TOGETHER)).map(move |before| {
        let done = before * TOGETHER;
        (done + 1, pages.min(done + TOGETHER))
    })
}

/// Split `item`, which waits in the Inbox, into `parts`, each some of its
/// pages. Someone reads the Inbox as `reviewer` or their own items alone. The
/// papers are whose the scan is, and wait there once each is made and checked.
///
/// # Errors
///
/// 404 for an item that is not in their Inbox; a validation error on `parts`
/// for a file that is not split or papers that are none; or the database's
/// error.
pub async fn split(
    company: Ulid,
    actor: i64,
    reviewer: bool,
    item: Ulid,
    parts: &[String],
) -> laravel::Result<()> {
    tenancy::within(company, async |tx| {
        access::lock_document(tx, item).await?;
        let Some(scan) = access::scan_to_split(tx, item, (actor, reviewer)).await? else {
            laravel::abort!(404)
        };
        let pages = scan.pages.filter(|_| scan.fits);
        let Some(pages) = pages
            .and_then(|pages| u32::try_from(pages).ok())
            .filter(|pages| *pages <= MOST_PAGES)
        else {
            invalid!(parts => NOT_FOR_THIS)
        };
        let Some(parts) = papers(parts, pages) else {
            invalid!(parts => NOT_PAPERS)
        };
        if parts.len() < 2 {
            invalid!(parts => ONLY_ONE)
        }
        let folder = Folder::of(tx, company).await?;
        // Of the longest name there is, enough stays to know it by.
        let stem = scan.title.strip_suffix(".pdf").unwrap_or(&scan.title);
        let stem: String = stem.chars().take(200).collect();
        for (number, pages) in (1_i32..).zip(&parts) {
            let (id, upload) = (str::ulid(), str::ulid());
            let key = folder.new_upload();
            let filename = format!("{stem}, part {number}.pdf");
            let written = pages.written();
            // In the order of the scan, which the Inbox keeps. Its size is
            // known once it is made, and until then nothing is stored for it.
            db::query!(
                tx,
                "INSERT INTO uploads (company_id, id, user_id, filename, mime_type, size_bytes, storage_key, s3_upload_id,
                                      status, channel, sent_from, created_at)
                 VALUES ({company}, {upload}, {scan.created_by}, {filename}, 'application/pdf', 0, {key}, '',
                         'quarantined', {scan.channel}, {scan.sent_from}, now() + {number} * interval '1 microsecond')"
            )
            .insert()
            .await?;
            db::query!(
                tx,
                "INSERT INTO scan_parts (company_id, id, scan_id, upload_id, scan_sha256, pages, split_by)
                 VALUES ({company}, {id}, {item}, {upload}, {scan.sha256}, {written}, {actor})"
            )
            .insert()
            .await?;
            requests::keep_with_part(tx, item, upload).await?;
            // Sent once this is committed.
            ScanUpload {
                company_id: company,
                upload_id: upload,
            }
            .dispatch()
            .await?;
        }
        let written: Vec<String> = parts.iter().map(Pages::written).collect();
        let event = Event::ScanSplit {
            document: item,
            parts: &written,
        };
        activity::record(tx, company, Some(actor), &event).await?;
        put_aside(tx, company, actor, item, PutAsideFor::Split).await
    })
    .await
}

/// What was sent, each some of the first `pages` pages and none in two of
/// them.
fn papers(sent: &[String], pages: u32) -> Option<Vec<Pages>> {
    let mut parts: Vec<Pages> = Vec::new();
    for one in sent {
        let part = Pages::read(one)?;
        let after = parts.last().and_then(|part| part.0.last().copied());
        let (first, last) = (part.0.first()?, part.0.last()?);
        if *last > pages || after.is_some_and(|after| *first <= after) {
            return None;
        }
        parts.push(part);
    }
    (parts.len() <= MOST_PARTS).then_some(parts)
}

/// What the worker needs to make the file of a paper.
#[derive(db::FromRow)]
pub(crate) struct Cutting {
    pub split_by: i64,
    /// None once the scan was put back or is gone.
    pub scan_id: Option<Ulid>,
    pages: String,
    storage_key: Option<String>,
    scan_sha256: String,
}

impl Cutting {
    /// Which pages of the scan it is, as they are stored.
    pub(crate) fn pages(&self) -> &str {
        &self.pages
    }
}

/// How to make the file of `upload`; none when someone sent it.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn cutting(
    tx: &mut Transaction<'_>,
    upload: Ulid,
) -> laravel::Result<Option<Cutting>> {
    db::query!(
        tx,
        "SELECT p.split_by, p.scan_id, p.pages, p.scan_sha256, o.storage_key
         FROM scan_parts p
         LEFT JOIN versions v ON v.company_id = p.company_id AND v.document_id = p.scan_id AND v.number = 1
         LEFT JOIN original_files o ON o.company_id = v.company_id AND o.version_id = v.id
             AND o.sha256 = p.scan_sha256 AND file_is_sound(o.company_id, o.version_id)
             AND virus_in_file(o.company_id, o.version_id) IS NULL
         WHERE p.upload_id = {upload}"
    )
    .select_one_as::<Cutting>()
    .await
}

/// What came of [`cut`].
pub(crate) enum Cut {
    Made(PathBuf),
    /// For this reason, which its sender reads.
    Refused(&'static str),
    /// The file tools gave no answer: it waits.
    Wait(laravel::Error),
}

/// Make the file of a paper in `folder`, on the worker.
///
/// # Errors
///
/// Returns storage's error.
pub(crate) async fn cut(
    storage: &Storage,
    tools: &Tools,
    cutting: &Cutting,
    folder: &Path,
) -> laravel::Result<Cut> {
    let (Some(key), Some(pages)) = (&cutting.storage_key, Pages::read(&cutting.pages)) else {
        return Ok(Cut::Refused(GONE));
    };
    let scan = folder.join("scan");
    if !reading::fetch(storage, (key, &cutting.scan_sha256), &scan).await? {
        // The regular checks tell whoever must know (W5.3).
        return Ok(Cut::Refused(GONE));
    }
    let into = folder.join("cut");
    tokio::fs::create_dir(&into).await?;
    Ok(match tools::cut(tools, &pages, &scan, &into).await {
        Ok(Ending::Made(1)) => Cut::Made(into.join("1")),
        Ok(_) => Cut::Refused(NOT_CUT),
        Err(error) => Cut::Wait(error),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(papers: &str) -> Vec<String> {
        proposed(papers).iter().map(Pages::written).collect()
    }

    #[laravel::test]
    fn a_long_scan_is_looked_at_in_stretches_of_fifty_pages() {
        for (pages, expected) in [
            (0, &[][..]),
            (1, &[(1, 1)]),
            (50, &[(1, 50)]),
            (51, &[(1, 50), (51, 51)]),
            (120, &[(1, 50), (51, 100), (101, 120)]),
        ] {
            assert_eq!(stretches(pages).collect::<Vec<_>>(), expected, "{pages}");
        }
    }

    /// A container that speaks of fewer pages than were asked about has told
    /// us nothing: which page each word is for could be wrong.
    #[laravel::test]
    async fn pages_a_container_leaves_out_leave_the_scan_untold() -> laravel::Result<()> {
        use std::os::unix::fs::PermissionsExt;

        let folder = tempfile::tempdir()?;
        let engine = folder.path().join("engine");
        std::fs::write(&engine, "#!/bin/sh\nprintf '5\\nsheet5\\nblank'\n")?;
        std::fs::set_permissions(&engine, std::fs::Permissions::from_mode(0o755))?;
        let scan = folder.path().join("scan.pdf");
        std::fs::write(&scan, "any")?;
        let tools = Tools {
            engine: engine.display().to_string(),
            image: "any".to_owned(),
            reader_image: "any".to_owned(),
            seconds: 10,
            reading_seconds: 10,
            reading_pages: 10,
            memory_mib: 64,
        };
        for (pages, expected) in [(2, Some("sb")), (3, None), (1, None)] {
            let into = tempfile::tempdir()?;
            let papers = look(&tools, &scan, into.path(), pages).await?;
            assert_eq!(papers.as_deref(), expected, "{pages} pages");
        }
        Ok(())
    }

    #[laravel::test]
    fn a_scan_is_split_at_its_sheets_or_at_its_empty_sides() {
        for (papers, parts) in [
            (
                "ppppspppsppppsppsppp",
                &["1-4", "6-8", "10-13", "15-16", "18-20"][..],
            ),
            // Two in a row, and at both ends.
            ("sppsspsbps", &["2-3", "6", "9"]),
            // With sheets, an empty side parts nothing, but the back of one.
            ("pbpbsbpb", &["1-4", "7-8"]),
            ("pbpp", &["1", "3-4"]),
            ("bbpbbpb", &["3", "6"]),
            // One paper, or none.
            ("pppp", &[]),
            ("spppb", &[]),
            ("bppb", &[]),
            ("bbb", &[]),
            ("", &[]),
        ] {
            assert_eq!(found(papers), parts, "{papers}");
        }
        assert_eq!(found(&"pb".repeat(MOST_PARTS)).len(), MOST_PARTS);
        assert!(found(&"pb".repeat(MOST_PARTS + 1)).is_empty());
    }

    #[laravel::test]
    fn pages_are_written_one_way_and_read_strictly() {
        for (written, said) in [
            ("1", "page 1"),
            ("2-3", "pages 2 and 3"),
            ("1-4", "pages 1 to 4"),
            ("1-4,6", "pages 1 to 4 and 6"),
            ("1,3,5-6,9-200", "pages 1, 3, 5 and 6 and 9 to 200"),
        ] {
            let pages = Pages::read(written).expect("pages");
            assert_eq!(pages.written(), written);
            assert_eq!(pages.said(), said);
        }
        for wrong in [
            "",
            "0",
            "01",
            "-",
            "1-",
            "-1",
            "1,",
            ",1",
            "4-1",
            "1,1",
            "2,1",
            "1-3,3",
            "1 ",
            "+1",
            "201",
            "1-201",
            "z",
            "1-z",
            "r1",
            "1-2-3",
            "99999999999",
            "1; rm",
        ] {
            assert_eq!(Pages::read(wrong), None, "{wrong}");
        }
    }

    #[laravel::test]
    fn a_page_is_in_one_paper_only() {
        let sent = |parts: &[&str], pages| {
            let parts: Vec<String> = parts.iter().map(|&part| part.to_owned()).collect();
            papers(&parts, pages).map(|parts| parts.len())
        };
        assert_eq!(sent(&["1-4", "6"], 6), Some(2));
        assert_eq!(sent(&["1-4", "6"], 5), None);
        assert_eq!(sent(&["1-4", "4-6"], 6), None);
        assert_eq!(sent(&["5-6", "1-4"], 6), None);
        assert_eq!(sent(&["1", "x"], 6), None);
        assert_eq!(sent(&[], 6), Some(0));
        let many: Vec<String> = (1..=101).map(|page: u32| page.to_string()).collect();
        assert!(papers(&many[..100], 200).is_some());
        assert!(papers(&many, 200).is_none());
    }
}
